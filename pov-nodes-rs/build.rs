//! Ressources Windows : embarque l'icône du projet dans l'exécutable
//! (visible dans l'Explorateur, la barre des tâches, etc.).

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../Pov-nodes.ico");
    if let Err(e) = res.compile() {
        // Ne pas casser le build si rc.exe manque : l'exécutable restera
        // sans icône intégrée, l'icône de fenêtre (runtime) suffit.
        eprintln!("avertissement : icône de ressource non intégrée ({e})");
    }
}
