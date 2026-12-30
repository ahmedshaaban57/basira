"""Puts small bugs into the engine, one at a time, and checks that the tests notice.

    python scripts/mutate.py 40          # 40 bugs, chosen at random
    python scripts/mutate.py 40 SEED     # another choice

It works on a copy in target/mutants, so the project itself is never changed.
A bug that no test notices is printed with its place. Look at each one: either a
test is missing, or the change makes no difference.
"""
import json
import os
import random
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
COPY = ROOT / "target/mutants"
FILES = """score resources structure strings unpack identify msi folder project hashes yara
study/secrets study/steps study/features study/compare study/sources study/windows""".split()
CHANGES = [
    (r" < ", " <= "), (r" <= ", " < "), (r" > ", " >= "), (r" >= ", " > "),
    (r" == ", " != "), (r" != ", " == "), (r" && ", " || "), (r" \|\| ", " && "),
    (r" \+ ", " - "), (r" - ", " + "), (r"\btrue\b", "false"), (r"\bfalse\b", "true"),
    (r"\.min\(", ".max("), (r"\.max\(", ".min("), (r"\.any\(", ".all("), (r"\.all\(", ".any("),
    (r"\bif !", "if "), (r"\bbreak;", "continue;"), (r"\.is_some\(\)", ".is_none()"),
]


def places(name):
    text = (ROOT / f"crates/core/src/{name}.rs").read_bytes().decode()
    end = text.find("#[cfg(test)]")
    for line in re.finditer(r"[^\n]+", text[: end if end > 0 else len(text)]):
        if line[0].lstrip().startswith(("//", "#", "use ")) or '"' in line[0]:
            continue
        for old, new in CHANGES:
            for hit in re.finditer(old, line[0]):
                yield name, text, line.start() + hit.start(), line.start() + hit.end(), new


def prepare():
    for part in ("crates", "app/src-tauri", ".cargo"):
        skip = shutil.ignore_patterns("target", "gen", "*.node")
        shutil.copytree(ROOT / part, COPY / part, dirs_exist_ok=True, ignore=skip)
    for part in ("Cargo.toml", "Cargo.lock", "LICENSE", "features.toml", "basira.example.toml"):
        shutil.copy2(ROOT / part, COPY / part)
    if not (COPY / "vendor").exists():
        subprocess.run(["cmd", "/c", "mklink", "/J", COPY / "vendor", ROOT / "vendor"], check=True)


def test(seconds=240):
    run = "cargo test --offline --locked -p basira-core --lib".split()
    environment = {**os.environ, "CARGO_TARGET_DIR": str(COPY / "build")}
    # Without the data for a debugger each round is much faster.
    environment |= {"CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0"}
    pipes = {"stdout": subprocess.PIPE, "stderr": subprocess.STDOUT}
    running = subprocess.Popen(run, cwd=COPY, env=environment, **pipes)
    try:
        output, _ = running.communicate(timeout=seconds)
    except subprocess.TimeoutExpired:
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(running.pid)], capture_output=True)
        running.communicate()
        return "caught (never ended)"
    if running.returncode == 0:
        return "MISSED"
    return "caught" if b"Running unittests" in output else "did not build"


def main():
    count = int(sys.argv[1])
    chance = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
    everything = [p for name in FILES for p in places(name)]
    prepare()
    if test(3600) != "MISSED":
        sys.exit("The tests fail without any bug. Fix that first.")
    results = {}
    for name, text, start, end, new in chance.sample(everything, count):
        path = COPY / f"crates/core/src/{name}.rs"
        path.write_bytes((text[:start] + new + text[end:]).encode())
        result = test()
        path.write_bytes(text.encode())
        results[result] = results.get(result, 0) + 1
        number = text.count("\n", 0, start) + 1
        line = text.splitlines()[number - 1].strip()
        print(f"{result}: {name}.rs:{number} {text[start:end].strip()} -> {new.strip()}   {line}", flush=True)
    print(json.dumps(results), "of", len(everything), "possible places")


if __name__ == "__main__":
    main()
