# Basira next to other tools (December 2026)

**How this was made:** the pages of each project were read on 28 to 30 December 2026. Only Detect It Easy, capa, REA and YARA-X were really run here, because Basira uses them as helpers or was measured against them (`bench/BENCHMARKS.md`). Everything about the others comes from what their makers write. pestudio's page did not load, and RE Pro's project is no longer on GitHub, so both are left out.

**Basira's main job:** say in plain words how an app is built and what it can do, and write messages that help an AI build your own app of that kind. All without running it and without the internet.

## Closest tools

| Tool | What it is | Where it is ahead of Basira | Where Basira is ahead |
|---|---|---|---|
| [REA](https://github.com/morluto/rea) 7.2.0, free, MIT | Reverse engineering tools for AI agents | Real code of a program, tracing, comparing while it runs, far more formats and users | Plain-words report without an AI, ready messages for building, a desktop app, a score with reasons. Basira can call REA for the depth |
| [Malcat](https://malcat.fr) 0.9.15, free Lite, paid from 49 EUR | Binary analysis for experts | Hex view, code view, over 50 formats, many more details about each file | Studies whole apps, source projects and packages. Free, open source, and made for beginners |
| Reconstruct 2.29.43, free | Turns a source project into documents for rebuilding it | Writes longer specifications, with an AI doing the work | Also works on finished programs without source, needs no AI, same answer every time |
| [Repomix](https://github.com/yamadashy/repomix) 1.20.0, free, MIT | Packs source code into one text for an AI | Gives the AI the complete code, counts tokens exactly | Explains instead of copying, and also works without source |
| [Blueprompt](https://www.npmjs.com/package/blueprompt) 1.1.6 | An AI studies a GitHub project or a website and writes a prompt for building it | Opens live websites and lets an AI follow the code by itself | Also works on finished programs, needs no AI account, works offline, same answer every time |
| [Gitingest](https://github.com/coderamp-labs/gitingest) 0.3.1, free, MIT | The same from a GitHub link | Simplest to use, in the browser | The same as for Repomix |

## Experts' tools

| Tool | Compared with Basira |
|---|---|
| Ghidra 12.2, IDA, Binary Ninja 6.0, Cutter 2.5 | They turn machine code back into readable code. Basira doesn't and won't: it calls REA, which uses Ghidra |
| Detect It Easy | Knows many more compilers and packers. Basira calls it |
| capa 10.0 | Knows more abilities of a program, with rules by experts. Basira calls it and explains the answers |
| YARA-X 1.25 | Equal: Basira has the same engine inside |
| FLOSS 3.2 | Finds hidden texts. Basira calls it in deep mode, tried with the real program on 2026-12-31 |
| binwalk 3.1 | Finds files inside firmware. Another product |
| jadx 1.5, ILSpy 11.3 | Give back the source of Android and .NET apps. Behind them on purpose |
| MobSF 4.7 | Deep checks of phone apps, also while they run. Behind it on purpose |
| ImHex 1.38 | Shows and edits single bytes. Another product |
| Spec Kit 1.5 | Helps an AI build from your own idea. It fits after Basira: Basira tells what such an app needs |

## Better, equal, behind

- **Better:** plain words for beginners; one tool for programs, source code, setup files, extensions, phone apps and packages; messages for building your own; says "seen", "guessed" or "unknown"; works offline and free.
- **Equal:** YARA rules, hashes and the facts about Windows programs (300 programs agree with the library pefile, see `scripts/compare_pefile.py`).
- **Behind:** number of compilers and packers known, details of single files, number of users, no version for Mac or Linux, no digital signature on its setup file.
- **Not competing on purpose:** turning machine code into source, running programs, hex editing, catching viruses.

## What this comparison led to

| Idea | Seen at | In Basira now |
|---|---|---|
| Look inside setup files made with Inno Setup | Malcat | Yes, by itself, without running them |
| Hide passwords and keys in what is written for an AI | Repomix | Yes, in every text Basira writes |
| Show how much an AI has to read | Repomix | Yes, about how many tokens |
| Messages for one step at a time | Reconstruct, Spec Kit, and Basira's own build test | Yes, `build-steps.md` and the Report tab |
| Functions that a program borrows only when needed | pefile | Yes |
| Open programs made smaller with UPX (Basira also opens Petite) | Detect It Easy names them, UPX itself undoes them | Yes, by itself and without running them. On 43 of 48 Windows programs the result was the same as with UPX, one differed only in the text of a certificate, and UPX refused the other 4 |
| Open Python and .NET apps that are packed into one file | Special tools for each kind, such as pyinstxtractor | Yes: PyInstaller, .NET's one-file format and Costura. It reads names and texts, not the logic |

Left out: a view of machine code and a hex view (Ghidra and ImHex do that well), a web version (your files would leave your computer), and running programs in a closed box (Basira's promise is that it never runs anything).
