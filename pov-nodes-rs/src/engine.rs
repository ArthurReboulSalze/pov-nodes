//! Pont vers le serveur Python (`pov_nodes.server`, JSON-lines sur stdio).
//!
//! Un processus `python -m pov_nodes.server` est lancé au démarrage ; un
//! thread lecteur pousse chaque ligne de sortie dans un canal mpsc que l'UI
//! consomme. L'envoi se fait depuis le thread UI (lignes courtes).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

/// Dépendances Python du moteur (vérifiées / installables via pip).
pub const PYTHON_DEPS: &[&str] = &["pillow", "numpy", "scipy", "rembg", "onnxruntime"];

/// Chemin du journal du moteur (stderr de pov_nodes.server) : sans lui, un
/// crash natif partirait sans trace.
fn log_path() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        let data = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty());
        data.map(PathBuf::from).or_else(|| home().map(|h| h.join(".local/share")))
    };
    let base = base.unwrap_or_else(std::env::temp_dir);
    let dir = base.join("PovNodes");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("moteur.log")
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Tue les serveurs orphelins d'une session précédente : un python
/// `pov_nodes.server` dont le parent est mort ne sert plus à rien et peut
/// garder des fichiers ouverts. Asynchrone, sans fenêtre. Inutile hors de
/// Windows : le serveur s'y arrête dès que son entrée se ferme.
#[cfg(not(windows))]
pub fn cleanup_orphans() {}

#[cfg(windows)]
pub fn cleanup_orphans() {
    std::thread::spawn(|| {
        let script = concat!(
            "$srv = Get-CimInstance Win32_Process -Filter \"Name='python.exe'\" | ",
            "Where-Object { $_.CommandLine -like '*pov_nodes.server*' };
",
            "foreach ($p in $srv) {
",
            "  $par = Get-CimInstance Win32_Process -Filter \"ProcessId=$($p.ParentProcessId)\" ",
            "-ErrorAction SilentlyContinue;
",
            "  if (-not $par) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
",
            "}"
        );
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        hide_console(&mut cmd);
        let _ = cmd.output();
    });
}

/// CREATE_NO_WINDOW : Python est une application console ; sans ce drapeau,
/// Windows ouvre une fenêtre noire pour chaque processus lancé derrière
/// l'interface (vérification au démarrage, serveur, pip).
#[cfg(windows)]
fn hide_console(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000)
}

#[cfg(not(windows))]
fn hide_console(cmd: &mut Command) -> &mut Command {
    cmd
}

/// Résultat d'une vérification ou installation asynchrone.
#[derive(Debug, Clone)]
pub enum PyMsg {
    /// Err("PYTHON:…") si Python est introuvable, Err("import: …") sinon.
    Checked(Result<(), String>),
    Installed(Result<(), String>),
}

pub struct Engine {
    child: Child,
    stdin: Mutex<ChildStdin>,
    pub rx: Receiver<String>,
}

impl Engine {
    /// Lance le serveur Python. Le dossier contenant `pov_nodes/server.py` est
    /// recherché autour de l'exécutable (3 niveaux vers le haut).
    pub fn spawn() -> Result<Engine, String> {
        let package_root = find_package_root()
            .ok_or("dossier pov_nodes introuvable autour de l'exécutable")?;
        let python = python_bin();
        use std::io::Write as _;
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path())
            .ok();
        if let Some(f) = log.as_mut() {
            let _ = writeln!(
                f,
                "--- lancement du moteur {} ---",
                chrono_like_now()
            );
        }
        let mut cmd = Command::new(python);
        cmd.args(["-m", "pov_nodes.server"])
            .current_dir(&package_root)
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        cmd.stderr(match log {
            Some(f) => Stdio::from(f),
            None => Stdio::null(),
        });
        hide_console(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("impossible de lancer Python ({e})"))?;

        let stdout = child.stdout.take().expect("stdout piping");
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            // Lecture par octets + décodage lossy : une ligne au mauvais
            // encodage ne doit jamais tuer le lecteur (un tuyau mort coûte
            // le serveur entier).
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) => break, // EOF
                    Ok(_) => {
                        let line =
                            String::from_utf8_lossy(&buf).trim_end().to_string();
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let stdin = child.stdin.take().expect("stdin piping");
        Ok(Engine { child, stdin: Mutex::new(stdin), rx })
    }

    /// Envoie une requête JSON (une ligne).
    pub fn send(&self, value: &serde_json::Value) {
        let mut line = serde_json::to_string(value).expect("sérialisable");
        line.push('\n');
        if let Ok(mut stdin) = self.stdin.lock() {
            let _ = stdin.write_all(line.as_bytes());
            let _ = stdin.flush();
        }
    }

    /// Le serveur tourne-t-il encore ?
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn chrono_like_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // UTC, format compact : suffisant pour dater un crash
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (hh, mm, ss) = (rem / 3600, rem % 3600 / 60, rem % 60);
    let (y, mo, d) = civil_from_days(days as i64);
    format!("{y:04}-{mo:02}-{d:02} {hh:02}:{mm:02}:{ss:02} UTC")
}

// Howard Hinnant days_to_civil
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Python à utiliser : celui de POV_NODES_PYTHON ; hors de Windows,
/// l'environnement que l'application s'est installé, sinon `python3` (la
/// commande `python` n'existe pas sur Ubuntu ni Debian).
fn python_bin() -> PathBuf {
    if let Some(p) = std::env::var_os("POV_NODES_PYTHON").filter(|v| !v.is_empty()) {
        return p.into();
    }
    if cfg!(windows) {
        return "python".into();
    }
    own_env()
        .map(|e| e.join("bin/python"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| "python3".into())
}

/// Environnement Python propre à l'application (Linux) : les distributions
/// récentes refusent `pip install` dans le Python du système.
fn own_env() -> Option<PathBuf> {
    home().map(|h| h.join(".pov-nodes").join("venv"))
}

/// Crée cet environnement s'il manque ; rend le Python où installer.
fn prepare_env() -> Result<PathBuf, String> {
    let chosen = std::env::var_os("POV_NODES_PYTHON").is_some();
    let Some(env) = own_env().filter(|_| !cfg!(windows) && !chosen) else {
        return Ok(python_bin());
    };
    let python = env.join("bin/python");
    let out = Command::new("python3")
        .args(["-m", "venv"])
        .arg(&env)
        .output()
        .map_err(|e| format!("python3 : {e}"))?;
    if out.status.success() && python.is_file() {
        return Ok(python);
    }
    let _ = std::fs::remove_dir_all(&env); // jamais d'environnement à moitié fait
    Err("venv : le module « venv » manque (sudo apt install python3-venv)".into())
}

/// Vérifie (bloquant, ~2-4 s : importer rembg charge onnxruntime) que Python
/// et toutes les dépendances du moteur sont présents.
/// Err("PYTHON: …") si Python est introuvable ; Err("import: …") si un
/// module manque.
pub fn check_python() -> Result<(), String> {
    let mut cmd = Command::new(python_bin());
    cmd.args(["-c", "import PIL, numpy, scipy, rembg, onnxruntime"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    hide_console(&mut cmd);
    match cmd.output() {
        Err(e) => Err(format!("PYTHON:Python introuvable ({e}). Installe Python puis relance.")),
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).to_string();
            let missing = err
                .lines()
                .find(|l| l.contains("No module named"))
                .map(|l| l.trim().trim_end_matches('.').to_string())
                .unwrap_or_else(|| {
                    err.lines()
                        .rev()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("")
                        .to_string()
                });
            Err(format!("import:{missing}"))
        }
    }
}

/// Vérification asynchrone (le résultat arrive via le canal).
pub fn spawn_check(tx: std::sync::mpsc::Sender<PyMsg>) {
    std::thread::spawn(move || {
        tx.send(PyMsg::Checked(check_python())).ok();
    });
}

/// Installe les dépendances via pip (thread), puis renvoie le résultat.
pub fn spawn_install(tx: std::sync::mpsc::Sender<PyMsg>) {
    std::thread::spawn(move || {
        let python = match prepare_env() {
            Ok(p) => p,
            Err(e) => {
                tx.send(PyMsg::Installed(Err(e))).ok();
                return;
            }
        };
        let mut cmd = Command::new(python);
        cmd.args(["-m", "pip", "install", "--quiet"])
            .args(PYTHON_DEPS.iter().copied())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        hide_console(&mut cmd);
        let result = match cmd.output() {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).to_string();
                let last = err
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("erreur pip")
                    .to_string();
                Err(format!("pip : {last}"))
            }
            Err(e) => Err(format!("pip : {e}")),
        };
        tx.send(PyMsg::Installed(result)).ok();
    });
}

/// Remonte depuis l'exécutable (target/release/…) jusqu'au dossier qui
/// contient pov_nodes/server.py.
fn find_package_root() -> Option<PathBuf> {
    let mut dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    for _ in 0..5 {
        if dir.join("pov_nodes").join("server.py").is_file() {
            return Some(dir);
        }
        dir = dir.parent()?.to_path_buf();
    }
    None
}
