"""Asks Basira how an app is built. It uses only basira.exe, not the Python
package, so the same steps work in every language: start it, read JSON."""

import json
import subprocess
import sys
from pathlib import Path

BASIRA = Path(__file__).parents[2] / "target" / "release" / "basira.exe"


def ask(*arguments):
    done = subprocess.run([BASIRA, *arguments, "--json"], capture_output=True)
    if done.returncode == 2:
        raise RuntimeError(done.stderr.decode("utf-8", "replace"))
    answer = json.loads(done.stdout)
    if done.returncode != 0:
        raise RuntimeError(answer.get("error", "Basira failed"))
    return answer


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    try:
        app = ask("blueprint", sys.argv[1], "--fast")
    except RuntimeError as problem:
        sys.exit(f"Basira could not do it: {problem}")
    print("Name:     ", app["facts"]["name"])
    print("Built on: ", ", ".join(part["name"] for part in app["stack"]))
    print("Features: ", ", ".join(f["name"] for f in app["features"] if f["certainty"] == "seen"))
    print("Libraries:", len(app["libraries"]))
    print("Prompt for an AI:", len(app["prompt"]), "characters")


if __name__ == "__main__":
    main()
