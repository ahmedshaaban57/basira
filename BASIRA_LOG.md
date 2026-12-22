# Basira log

## Phase 0, setup (2026-12-22)

**Built:** Rust workspace (core, cli, node, python, app/src-tauri), React app, one small test per part, `scripts/test.ps1`, offline builds through `vendor/`.

**Tests:** `scripts/test.ps1` passed every step, 6 tests passed, 0 failed (core 1, cli 1, studio Rust 1, studio screen 1, Node 1, Python 1). The first run took about 20 minutes because everything compiled from scratch.

**Downloads:** 123.7 MB Rust packages, 54.4 MB npm packages, about 39 MB Rust package index. Ahmed approved up to 350 MB.

**Choices made**
- One npm install at the root covers `app` and `crates/node` (npm workspaces).
- `reqwest` uses `ring` for HTTPS, not `aws-lc`, so no extra build tools are needed.
- The Python wheel is a package `basira` with a native part `basira._native`, so its files don't clash with `basira.exe`.
- Shell and opener plugins are included, but the app window has no permission to use them.
- `upstream-pr/` (REA pull request notes that were already here) is untouched and excluded through `.git/info/exclude`.
- `lief` is off by default. Its build fetches a prebuilt library, so turning it on needs a download yes.

**Known points**
- Cargo prints "unused dependency" warnings. Those packages are for later phases.
- Tauri brings in five MPL-2.0 Rust packages, and Vite uses `lightningcss` (MPL-2.0) as a build tool. All are used unchanged.
- `diec.exe --version` printed nothing (file version 4.0.0.0). Look at this in phase 2.
- The desktop window has not been opened yet; only its build and tests ran.

## Phase 1, the first-look engine (2026-12-22)

**Built:** `basira_core::analyze_file` with file type, hashes, structure, strings, YARA-X, APK peek and a 0 to 100 score with reasons. Every field is described in `docs/report-schema.md`. `cargo run --release -p basira-core --example look -- FILE [RULES]` prints a short summary until the real command arrives in phase 3.

**Tests:** 33 engine tests pass, plus the starter tests of the other parts (full run of `scripts/test.ps1` before the commit).

**Tried on real files (read only):** notepad.exe, cmd.exe, shell32.dll, vmfirmwarehcl.dll (36 MB), python.exe, node.exe (87 MB), PsExec64, procdump64, hayabusa, arke setup, volatility. All scored 0 to 13 without rules. SHA-256 agreed with Windows on all 11. Without rules, times were 16 to 672 ms. These are single runs, not the phase 8 benchmark.

**YARA-X check:** with 3,154 rules from Elastic's public collection, the first load took about 10 seconds and later scans of notepad.exe took 0.4 seconds from the cache. Matches agreed with the official `yr.exe` in all 15 comparisons where `yr.exe` could load the rule file. It stops on `DiE_EnhancedHeuristics_by_DosX.yar` because of a broken rule; Basira lists the broken rule and runs the others.

**Choices made**
- MD5, SHA-1 and SHA-256 always cover the whole file, even past the 512 MB limit, because a hash of part of a file would be wrong. The limit applies to everything else, including TLSH.
- A YARA rule that says nothing about danger adds 5 points in total, however many such rules match. Rules that name a severity or malware add more.
- "Authenticode yes/no" means a signature is inside the file. Validity is not checked.
- `object` was dropped: `goblin` reads the headers and `pelite` reads resources and version text. `lief` is still an off-by-default switch with no code using it yet.
- The EICAR text is stored in pieces and only tested in memory, so antivirus programs don't react to Basira.
- YARA `include` lines are not followed, because every rule file in the folder is loaded anyway.

**Not done:** real APK, ELF and Mach-O files were not tried, because only small made-up ones were at hand. No real MSI was tried either.
