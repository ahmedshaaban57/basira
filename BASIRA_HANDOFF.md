# Basira handoff

**State:** finished (2027-01-01). The work is on `main` in the public repository `ahmedshaaban57/basira`. Merging, publishing on npm or PyPI, and installing need Ahmed's yes.

**Where to look:** `BASIRA_LOG.md` (last chapter: what was done, found and tested), `docs/COMPETITORS.md`, `docs/BUILD-TEST-2026-12-28.md`, the guides in `how-to-use`, the two books in `how-we-make`. `build-from-zero-ar.md` says what every code file does.

**After a change**
1. Run all tests: `powershell -ExecutionPolicy Bypass -File scripts\test.ps1` (offline). It empties `dist`, so run `scripts/make_mcpb.py` after it.
2. When a golden test fails on purpose, save the answers again (the command is at the top of `golden.rs`) and read the difference.
3. `scripts/make_docs.py` turns the guides into Word files. Look at every page. To make a PDF with Word from a script, use `SaveAs2`: `ExportAsFixedFormat` hangs.
4. `scripts/mutate.py` puts bugs in on purpose. `crates/core/tests/broken_files.rs` tries damaged files for as long as `BASIRA_FUZZ_SECONDS` says.

**On Ahmed's computer:** Claude Code runs `target\release\basira.exe`. Move the running file to `target\in-use` before a build, and never run `cargo clean`. Paths of tools are in `basira.local.toml` (not in git); set `BASIRA_CONFIG` to it. capa's job is done by capa-x in `local-tools` (not in git); FLOSS 3.2.0 and Kuna 1.1025 are there too, for deep scans. With a local AI loaded, build with `CARGO_BUILD_JOBS=2`.

**Working inside the Claude app:** `%LOCALAPPDATA%` and `%APPDATA%` are redirected to a private folder with dots in its name. Set `rea_temp` to a folder without dots before running REA's deep analysis there.

**How Studio fits together:** `app/src-tauri/src/cases.rs` stores cases, `jobs.rs` runs one scan at a time and keeps the YARA rules in memory, `studies.rs` answers the Feature finder, Compare and Report tabs, `lib.rs` has the commands the screen calls. Each step sends a `case` event; the screen reads the report again when `revision` goes up. To try the app without touching real data, set `LOCALAPPDATA` and `BASIRA_CONFIG` to test locations first.

**How the engine fits together:** `lib.rs` has `analyze_file` (first look). `scan.rs` adds the settings file and the outside tools, and is what the command, Node and Python call. `study/` turns a finished report into an App Blueprint, finds features, compares, and writes the texts and prompts. `study/whole.rs` is the one call behind all doors.

**Open problems**
- Packed programs: UPX, Petite, PyInstaller, Nuitka, .NET's one-file format and Costura are opened. Themida, VMProtect, ConfuserEx and the like stay closed: every public tool that opens them runs the program. Basira names the lock. Of Python apps, Basira reads names and texts, not the logic.
- With hidden names, Autoruns and Visual Studio Installer are described wrongly. ContextMenuManager comes out half right, freac wrong (its setup file has a format of its own). The last fair test: 14 of 20, or 15 with the right features list (2027-01-01, afternoon); the one before, with other apps, 17. After the fixes the same 20 give 19. The next fair one needs apps Basira has never seen, so a download. Keep no `features.toml` beside the test settings file: it replaces the built-in list.
- capa-x needs minutes and several GB of memory on very large programs. A normal scan skips it above 10 MB, a deep scan above 25 MB.
- Never tried with the real thing: capa-rs (capa-x does its job), and VirusTotal with a real key. `dist/basira.mcpb` was started the way the Claude app does it and all 6 tools answered, but it was not installed there. Dragging a file into Studio with a real mouse was not tried either.
- The setup file has no digital signature (costs money).
- Opening a big setup file waits for Defender, which checks every new file: 5.6 s for one 80 MB library.
- Saving compiled YARA rules is off, because Defender quarantined them.
- Two test runs froze once for an unknown reason (see the log).
