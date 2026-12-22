"""The current way to run YARA rules: Python with the yara_x package.

usage: python yara_scan.py <rules folder> <file>

It loads the rules the way Basira does: every .yar and .yara file on its own, so
that one broken file doesn't stop the others. It only reads the file.
"""

import json
import sys
from pathlib import Path

import yara_x

folder, target = Path(sys.argv[1]), Path(sys.argv[2])
compiler = yara_x.Compiler()
skipped = 0
for rule_file in sorted(folder.rglob("*")):
    if rule_file.suffix.lower() not in (".yar", ".yara"):
        continue
    compiler.new_namespace(str(rule_file.relative_to(folder)))
    try:
        compiler.add_source(rule_file.read_text(encoding="utf-8", errors="replace"))
    except yara_x.CompileError:
        skipped += 1
rules = compiler.build()
found = rules.scan(target.read_bytes())
matches = [rule.identifier for rule in found.matching_rules]
print(json.dumps({"rules": sum(1 for _ in rules), "skipped": skipped, "matches": matches}))
