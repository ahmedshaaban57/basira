"""Makes crates/core/src/study/words.txt: how common a word is in the texts of
ordinary Windows files. Words that are rare here say what an app is about.

Run it from Basira's folder:  py scripts\\make_words.py
It only reads files in C:\\Windows\\System32 and keeps single words, no texts.
"""
import collections
import math
import pathlib
import re

PHRASE = re.compile(rb"[A-Za-z][A-Za-z'-]*(?: [A-Za-z][A-Za-z'-]*[,:;]?){2,}")
WIDE = re.compile(rb"(?:[\x20-\x7e]\x00){8,}")
MOST = 900


def stem(word):
    return word[:-1] if len(word) > 4 and word.endswith("s") and not word.endswith("ss") else word


def words(data):
    found = set()
    texts = [data] + [w.group().replace(b"\0", b"") for w in WIDE.finditer(data)]
    for text in texts:
        for phrase in PHRASE.finditer(text):
            for word in re.findall(r"[a-z]{3,20}", phrase.group().decode("ascii").lower()):
                found.add(stem(word))
    return found


root = pathlib.Path(r"C:\Windows\System32")
files = sorted(f for f in root.iterdir() if f.suffix.lower() in (".dll", ".exe"))
files = files[:: max(1, len(files) // MOST)]
seen, total = collections.Counter(), 0
for file in files:
    try:
        if file.stat().st_size > 40_000_000:
            continue
        seen.update(words(file.read_bytes()))
        total += 1
    except OSError:
        continue
# 0 is a word that nearly every file has. A word that isn't listed counts as 9.
lines = []
for word, count in sorted(seen.items()):
    if count >= 4:
        lines.append(f"{word} {min(8, round(9 * math.log(total / count) / math.log(total)))}")
out = pathlib.Path("crates/core/src/study/words.txt")
out.write_text("\n".join(lines) + "\n", encoding="ascii", newline="\n")
print(total, "files,", len(lines), "words,", out.stat().st_size, "bytes")
