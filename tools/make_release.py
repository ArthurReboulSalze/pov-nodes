"""Build the release archives.

    python tools/make_release.py --windows pov-nodes.exe --linux pov-nodes -o dist

Files come from git, so nothing local (tests, caches) can slip in.
"""

import argparse
import io
import os
import subprocess
import tarfile
import time
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NAME = "pov-nodes"
KEEP = ("pov_nodes/", "docs/", "tools/convert_upscaler.py", "README.md",
        "AGENTS.md", "ROADMAP.md", "LICENSE", "requirements.txt",
        "Pov-nodes.ico", "assets/icon.png", "assets/screenshot-workflow.png")


def files(launcher):
    listed = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True,
                            capture_output=True).stdout.decode("utf-8")
    wanted = [f for f in listed.split("\0")
              if f and (f.startswith(KEEP) or f == launcher)]
    if launcher not in wanted:
        raise SystemExit(f"{launcher}: not tracked by git")
    return wanted


def read(path, crlf=None):
    with open(path, "rb") as f:
        data = f.read()
    if crlf is not None:
        data = data.replace(b"\r\n", b"\n")
        if crlf:
            data = data.replace(b"\n", b"\r\n")
    return data


def main():
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--windows", help="pov-nodes.exe")
    ap.add_argument("--linux", help="Linux binary")
    ap.add_argument("-o", "--out", default="dist")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    if args.windows:
        launcher = "Lancer PovNodes.bat"
        path = os.path.join(args.out, f"{NAME}-windows.zip")
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
            z.write(args.windows, f"{NAME}/{NAME}.exe")
            for f in files(launcher):
                z.writestr(f"{NAME}/{f}", read(os.path.join(ROOT, f),
                                               True if f == launcher else None))
        print(path, os.path.getsize(path))
    if args.linux:
        launcher = "lancer-pov-nodes.sh"
        path = os.path.join(args.out, f"{NAME}-linux.tar.gz")
        with tarfile.open(path, "w:gz") as t:
            def add(name, data, mode):
                info = tarfile.TarInfo(f"{NAME}/{name}")
                info.size, info.mode, info.mtime = len(data), mode, int(time.time())
                t.addfile(info, io.BytesIO(data))
            add(NAME, read(args.linux), 0o755)
            text = (".py", ".md", ".txt", ".json", ".sh", "LICENSE")
            for f in files(launcher):
                data = read(os.path.join(ROOT, f), False if f.endswith(text) else None)
                add(f, data, 0o755 if f == launcher else 0o644)
        print(path, os.path.getsize(path))


if __name__ == "__main__":
    main()
