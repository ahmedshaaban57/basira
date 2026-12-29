"""Compares Basira's facts about Windows programs with two trusted sources: the
Python library pefile, and Python's own hashlib.

    pip install pefile
    python scripts/compare_pefile.py C:\\Windows\\System32 300

Every difference is printed. It only reads the files.
"""
import hashlib
import json
import random
import subprocess
import sys
from pathlib import Path

import pefile

ROOT = Path(__file__).resolve().parent.parent
BASIRA = ROOT / "target/release/basira.exe"


def basira(path):
    run = [BASIRA, "scan", path, "--fast", "--json"]
    done = subprocess.run(run, capture_output=True, encoding="utf-8", timeout=120)
    return json.loads(done.stdout) if done.returncode == 0 else None


def truth(path):
    data = path.read_bytes()
    pe = pefile.PE(data=data)
    imports = [
        (e.dll.decode().lower(), i.name.decode() if i.name else f"#{i.ordinal}")
        for part in ("DIRECTORY_ENTRY_IMPORT", "DIRECTORY_ENTRY_DELAY_IMPORT")
        for e in getattr(pe, part, [])
        for i in e.imports
    ]
    exports = getattr(pe, "DIRECTORY_ENTRY_EXPORT", None)
    names = sorted(e.name.decode() for e in exports.symbols if e.name) if exports else []
    return {
        "size": len(data),
        "md5": hashlib.md5(data).hexdigest(),
        "sha1": hashlib.sha1(data).hexdigest(),
        "sha256": hashlib.sha256(data).hexdigest(),
        "entry": pe.OPTIONAL_HEADER.AddressOfEntryPoint,
        "base": pe.OPTIONAL_HEADER.ImageBase,
        "library": bool(pe.FILE_HEADER.Characteristics & 0x2000),
        "sections": [
            (
                s.Name.rstrip(b"\0").decode("utf-8", "replace"),
                s.VirtualAddress,
                s.Misc_VirtualSize,
                s.PointerToRawData,
                s.SizeOfRawData,
                round(s.get_entropy(), 1),
            )
            for s in pe.sections
        ],
        "imports": len(imports),
        "libraries": sorted({dll for dll, _ in imports}),
        "export names": names[:1000],
    }


def answer(report):
    s, h = report["structure"], report["hashes"]
    return {
        "size": report["file"]["size"],
        "md5": h["md5"],
        "sha1": h["sha1"],
        "sha256": h["sha256"],
        "entry": s["entry_point"],
        "base": s["image_base"],
        "library": s["is_library"],
        "sections": [
            (
                x["name"],
                x["virtual_address"],
                x["virtual_size"],
                x["file_offset"],
                x["file_size"],
                round(x["entropy"] or 0, 1),
            )
            for x in s["sections"]
        ],
        "imports": s["imports"]["total"],
        "libraries": sorted({x.lower() for x in s["libraries"]}),
        "export names": sorted(s["exports"]["names"])[:1000],
    }


def equal(right, got):
    """Rounding may move the last digit of a section's entropy by one."""
    if not isinstance(got, list) or not right or not isinstance(right[0], tuple):
        return right == got
    pairs = list(zip(right, got))
    near = all(a[:-1] == b[:-1] and abs(a[-1] - b[-1]) < 0.11 for a, b in pairs)
    return len(right) == len(got) and near


def main():
    folder, count = Path(sys.argv[1]), int(sys.argv[2])
    files = [p for p in folder.iterdir() if p.suffix.lower() in (".exe", ".dll", ".sys")]
    random.Random(7).shuffle(files)
    same = different = skipped = 0
    for path in files[:count]:
        try:
            right = truth(path)
        except (OSError, pefile.PEFormatError) as problem:
            skipped += 1
            print(f"skipped {path.name}: {problem}")
            continue
        report = basira(path)
        got = answer(report) if report and report["structure"] else {}
        wrong = [k for k in right if not equal(right[k], got.get(k))]
        same += not wrong
        different += bool(wrong)
        for key in wrong:
            print(f"{path.name}: {key}\n  pefile {str(right[key])[:300]}\n  basira {str(got.get(key))[:300]}")
    print(f"{same} files the same in all {len(right)} facts, {different} different, {skipped} skipped")
    return bool(different)


if __name__ == "__main__":
    sys.exit(main())
