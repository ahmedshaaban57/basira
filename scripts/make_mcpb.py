"""Packs basira.exe as `dist/basira.mcpb`, a file that adds Basira to the Claude app.

Build the command first: cargo build --release --offline -p basira-cli
Then run: py scripts/make_mcpb.py
"""

import json
import re
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

TOOLS = {
    "list_apps": "Lists the installed apps and their folders",
    "study_app": "Explains what an app does and how it is built",
    "build_steps": "Gives small messages for an AI to build a similar app",
    "scan_file": "Gives the facts about one file",
    "compare_apps": "Puts two apps or versions side by side",
    "find_in_app": "Finds a text inside an app",
}


def main():
    version = re.search(r'^version = "(.+?)"', (ROOT / "Cargo.toml").read_text("utf-8"), re.M)[1]
    manifest = {
        "manifest_version": "0.3",
        "name": "basira",
        "display_name": "Basira",
        "version": version,
        "description": "Studies apps and files on this computer, without running them.",
        "author": {"name": "Ahmed Shaaban"},
        "icon": "icon.png",
        "license": "MIT",
        "server": {
            "type": "binary",
            "entry_point": "server/basira.exe",
            "mcp_config": {"command": "${__dirname}/server/basira.exe", "args": ["mcp"], "env": {}},
        },
        "tools": [{"name": n, "description": d} for n, d in TOOLS.items()],
        "compatibility": {"platforms": ["win32"]},
    }
    out = ROOT / "dist" / "basira.mcpb"
    out.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as bundle:
        bundle.writestr("manifest.json", json.dumps(manifest, indent=2))
        bundle.write(ROOT / "app/src-tauri/icons/128x128.png", "icon.png")
        bundle.write(ROOT / "LICENSE", "LICENSE")
        bundle.write(ROOT / "target/release/basira.exe", "server/basira.exe")
    print(f"Saved {out} ({out.stat().st_size / 1e6:.1f} MB)")


if __name__ == "__main__":
    main()
