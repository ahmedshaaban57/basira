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

## Phase 2, outside tools (2026-12-22)

**Built:** `crates/core/src/tools/` with adapters for Detect It Easy, capa and capa-rs, FLOSS, REA (six commands) and Kuna, plus the settings file (`basira.example.toml`). Tools run at the same time. Each has a time limit (120 s, 900 s in deep mode), and a stopped tool takes everything it started with it. `analyze_with_tools` adds the answers to the report.

**Tests:** 54 engine tests, 21 of them new. The tool tests use fake `.cmd` tools only. The full run of `scripts/test.ps1` passed every step: 59 passed, 0 failed (core 54, and 1 each for cli, studio Rust, studio screen, Node, Python).

**Tried for real (whoami.exe, notepad.exe, an Inno Setup installer; read only):** Detect It Easy, capa 10.0.0, REA 7.1.0 `inspect-artifact` and `analyze` (Ghidra found 341 functions in whoami.exe in 54 s). REA's `compare-artifacts`, `inspect-desktop-application` and `guided-workflows` answered when called directly with the same input. capa ran out of its 120 s on the 16 MB installer, and the rest of the report was still made.

**Not tried for real:** FLOSS, Kuna and capa-rs, because they aren't on this laptop. Their flags come from their online docs, not from `--help`. REA's `trace-application-feature` was only tried with a fake.

**Found on the way**
- **Microsoft Defender quarantined Basira's saved YARA rules** as "Trojan:JS/Nimda.A" (05:32 to 05:36), because rules contain malware text. It is a false alarm. Saving compiled rules is now off by default, so each new run compiles them again (about 10 s for 3,154 rules). The phase 1 note about 0.4 s only holds with saving on.
- Two runs of the time limit test froze: every thread of the test program was paused from outside. The cause is unknown. Security software is possible, but nothing proves it. That test used `ping` as a timer; it now uses a small waiting script, and three full runs in a row passed.
- `diec.exe --help` opens a window and waits for a click, so Basira never calls it. The version is read from the file instead.
- capa installed with pip has no rules and no library signatures. It needs `capa_rules`, and Basira gives it an empty signature folder and says so.
- Ghidra (through REA) fails when its temporary folder has a dot in a folder name. That happens inside the Claude app, which redirects `%LOCALAPPDATA%`. The setting `rea_temp` names another folder.
- `rea analyze` refuses `--detail` for native programs.

**Choices made**
- `rea.cmd` runs through Rust's own `.cmd` support, which calls `cmd.exe /d /c` and escapes each argument, so a sample's file name can't inject a command. A test covers this.
- REA must be the npm package `rea-agents` from `github.com/morluto/rea`, or Basira won't run it.
- capa-rs and Kuna only run when the settings file names them.
- FLOSS runs with only `-j -q`, because its other options changed names between versions 3 and 4.
- Tool answers don't change the risk score.
- `BASIRA_CONFIG` can point to another settings file. `basira.local.toml` holds this laptop's paths and is not in git.

## Phase 3, the three doors (2026-12-22)

**Built:** the `basira` command (`scan`, `tools`, `rules check`), the Node package `basira-core` (`analyzeFile`, `toolStatus`, `version`) and the Python package `basira` (`analyze_file`, `tool_status`, `version`). All three go through `crates/core/src/scan.rs`, so they take the same options and use the same settings file. The README has commands to copy.

**Tests:** the full run of `scripts/test.ps1` passed every step: 71 passed, 0 failed (core 56, cli 5, Node 4, Python 4, studio Rust 1, studio screen 1). The Python wheel was tested in a temporary environment.

**Tried for real:** the README's scan, tools, rules check, Node and Python commands on notepad.exe and whoami.exe. With 3,154 YARA rules and three outside tools, whoami.exe took 24.8 s; the first look alone, without rules, took well under a second. `rules check` found 2,438 working and 5 broken rules in Detect It Easy's own rule folder.

**Choices made**
- `scan` shows the first look right away and adds tool answers as they arrive. `--fast` (not in the brief) skips the outside tools.
- `rules check` exits with 1 when a rule is broken, so scripts can notice.
- Text from files is cleaned before printing, because it could hold codes that control the terminal.
- Node and Python get the report as JSON text from Rust and parse it, so all three doors show the same report. In Node, numbers above 2^53 (rare, some addresses) lose their last digits.
- The trial program `look` from phases 1 and 2 is gone; `basira scan` replaces it.

## Phase 4, Basira Studio (2026-12-22)

**Built:** the desktop app: case list, input panel (drop, Browse files, Browse folders), nine tabs for a file, six for a folder, Settings, light and dark colours. The Folder map is in `crates/core/src/folder.rs`; saved cases and the job queue are in `app/src-tauri/src`.

**Tests:** the full run of `scripts/test.ps1` passed every step: 92 passed, 0 failed (core 63, cli 5, studio Rust 9, studio screens 7, Node 4, Python 4).

**Tried for real**, in the release build with a separate test data folder: notepad.exe (34 s the first time, mostly loading 3,154 YARA rules, which then stay in memory), whoami.exe (6 to 15 s after that), and the installed Obsidian folder (86 files, 384 MB, about 2 s): Electron recognised, `resources/app.asar` named as the logic, REA's app overview answered. Settings were saved and read back. Closing the app in the middle of a scan stopped capa and REA, and the case then said "Not finished". Removing a case left the original file alone.

**Not tried:** dragging with a real mouse and the Browse windows. The drop event was sent to the app by a script instead. The installer is not built: it needs the NSIS tools (about 2.5 MB), and Ahmed was asked.

**Choices made**
- Scans run one at a time, so a big folder can't fill the memory.
- Files over 2 GB are refused, and so are files that are only online (OneDrive), because reading them would download them.
- A folder scan reads at most 2 GB of programs, lists at most 20,000 files and never follows links.
- A folder's score is the highest score of a program in it.
- Electron apps got 30 points (medium) because Chromium's own sandbox writes into its helper programs. That reason now gives 10 points instead of 25 in Electron apps, so Obsidian scores 15 (low).
- "Paste a link" and "Type a name" are visible but switched off until phase 5. Feature finder, Compare and Report say that they come in phase 6.
- Saving on the Settings page writes the settings file new, so comments in it are lost. The previous file stays beside it as `basira.toml.bak`.

## Phase 5, link and name inputs (2026-12-22)

**Built:** "Paste a link" and "Type a name" in Basira Studio, the "Internet" part of Settings, and optional VirusTotal and MalwareBazaar lookups. The code is in `net.rs`, `names.rs` and `lookup.rs` in `app/src-tauri/src`, and `app/src/Online.tsx`.

**Tests:** the full run of `scripts/test.ps1` passed every step: 109 passed, 0 failed (core 63, cli 5, studio Rust 22, studio screens 11, Node 4, Python 4).

**Tried for real**, in the release build with a pretend website on this laptop: checking a link sent only a HEAD request; a 60 MB file needed the second yes; Stop ended the download and left nothing behind; a 3 MB file was saved read-only with the internet mark (ZoneId=3) and scanned.

**Not tried:** any real website, to save Ahmed's data. The package sites and both lookup services were tested with made-up answers. The winget part reads winget's printed text, and that text was made up from its known layout, so it is the likeliest to need a fix on first real use.

**Not confirmed in the official pages:** npm's `dist.integrity`, crates.io's `crate_size` and `checksum`, NuGet's registration address, VirusTotal's `last_analysis_stats` names and MalwareBazaar's `ok` answer. If a size or checksum is missing, Basira says so and still works.

**Choices made**
- "Ask before any download over N MB" is a second yes: every download shows its size and waits for a press, and larger or unknown sizes also need a tick.
- A download stops when the file gets larger than the size that was shown.
- A public link that leads to an address inside the home network is refused.
- A file with a wrong checksum is kept for study, with a red warning.
- winget may refresh its own list (about 5 MB) before a search. Basira can't prevent that, so the screen says it.
- winget cuts long ids in its table. Such results are left out, because they can't be looked up.
- PyPI has no search, so only an exact name works there.
- The lookup keys are saved as plain text in `basira.toml`, and the Settings page says so.
- The encryption library `ring` stays, although rustls marks it as old for lacking post-quantum key exchange. The replacement needs extra build tools.

## Phase 6, reports and studying apps (2026-12-22)

**Built:** the App Blueprint, the feature finder with 51 features in `features.toml`, comparing two cases, saving `report`, `blueprint` and `compare` as `.md` and `.json`, "Ask your own AI", "Send to another app", `docs/STUDIO_GUIDE.md`, and two new commands: `basira blueprint` and `basira compare`. The engine part is `crates/core/src/study`; the screens are in `app/src/Study.tsx`.

**Tests:** the full run of `scripts/test.ps1` passed every step: 135 passed, 0 failed (core 75, cli 6, studio Rust 31, studio screens 15, Node 4, Python 4).

**Tried for real**, in the release build with separate test data: the installed Obsidian folder (25 features, 16 libraries, sensible blueprint), notepad.exe, and Notepad++. Obsidian against GitHub Copilot took 87 s with the command. Free-text search for "graph view" found 13 places. REA's first look at Obsidian took about 6 minutes, and after that a question took 6 s; for auto-update it named 8 places in `main.js`. REA compared notepad.exe with Notepad++. "Ask your own AI" got an answer from `qwen3.5:9b` through Ollama in 16 s. "Send to another app" wrote its file in the test outbox.

**Not tried:** the address of a real helper, the window that asks where to save (the save itself was tried by a script), "Make my own copy" in the real app, and copying the prompt with a real click. The screen tests cover them with pretend answers, except copying.

**Choices made**
- "Seen" needs a direct clue, such as a library, a borrowed function or a name in code. Plain text only counts as "guessed".
- An AI helper of your own has no fixed way of taking questions, so Basira sends POST `{"message": "..."}` and reads `reply`, `response`, `answer`, `message` or `text`.
- The text for the helper is shown first and can be edited. Plain http is only allowed to this computer, unless the setting for http links is on.
- REA also returns code that is only connected to a match, 83 parts in Obsidian's case. Those are folded away under the direct ones.
- REA's search only works for apps made of web code. Its knowledge of an app is kept with the case, so only the first question is slow.
- "Send to another app" takes single files only.
- Licences marked "usually" are the normal licence of a well-known library, not something read from the app.
- An opened tab stays alive when another is chosen, so a slow answer isn't lost.

## Phase 8, real benchmarks (2026-12-22)

**Built:** `bench/run-bench.ps1`, `bench/yara_scan.py`, `bench/results.json` and the plain-English `bench/BENCHMARKS.md`.

**Result:** the first look is about 2 times faster than `diec` plus Python `yara_x` (2.8 times on a 227 MB file). A full scan is 1.1 to 1.6 times faster, because capa decides its length. capa was stopped after 300 s on shell32.dll and Obsidian.exe, and took 7.6 GB of memory on the latter.

**Tests:** no program code changed. The full run of `scripts/test.ps1` passed again: 135 passed, 0 failed.

**Not measured:** an `.apk` (none on the laptop), the EICAR file (Defender blocked it at once), capa-rs and Kuna (not installed).

**Choices made**
- capa and REA got the same arguments as Basira gives them, so both sides do the same work.
- Runs over 300 s are stopped and not repeated.
- Memory is what the program and all its helpers had reserved together, measured with a Windows job object.

## Installer, backup and test of the results (2026-12-22)

**Installer:** Ahmed approved the NSIS tools. `Basira Studio_0.1.0_x64-setup.exe` is 9.93 MB. It installs for one user and needs no administrator. It has no digital signature, so Windows may warn about an unknown publisher. It was built and scanned, but not installed. The tools stay in `target/.tauri`.

**Backup:** Ahmed asked for a copy on GitHub. The private repository is `ahmedshaaban57/basira`, branch `basira-dev`. The history was checked for passwords and keys first; none were found.

**Test of the results:** see `docs/AUDIT-2026-12-22.md`. Facts about files are reliable; the prompt for an AI, the recognition of Go, Rust, Qt and Tauri apps, and the score of security tools are weak. Nothing was changed, because Ahmed asked to hear the findings first.

**Tests:** 135 passed, 0 failed.

## Phase 7: a link with another program (2026-12-22)

Tried in a separate copy, which is not part of this repository. **Built in Basira:** `tlsh_distance` in the Python package.

## Fixing the weak spots (2026-12-23)

Ahmed said yes to all fixes from the audit. **What changed, the numbers and the limits:** `docs/FIXES-2026-12-23.md`.

**Tests:** 154 passed, 0 failed (core 93, cli 6, studio Rust 31, studio screens 15, Node 4, Python 5). The first full run failed: two of the app's tests still used the old way to save a report. They were corrected, and now also check that the user's own sentence reaches the blueprint.

**Mistake:** a formatting check with `npx` downloaded two small programs (oxlint and prettier, 28 MB on disk) without asking first. They are only in npm's cache and Basira doesn't use them. Use `npx.cmd --no` or `npm_config_offline=true` from now on.

**Choices made**
- A normal scan leaves capa out above 10 MB. A deep scan asks it.
- Signatures are checked without internet, so a certificate withdrawn recently may still look valid.
- Of several versions of an Electron app in one folder, only the newest is described.
- The name of the app is left out of the prompt, so an AI has to work from what the app does.
- 7-Zip only lists names. Unpacking would write a stranger's files to the disk.

**Not done:** capa-x (about 20 MB) could make deep scans faster, but it is a download and its speed on Windows is unconfirmed.

## A better prompt, capa-x and a first app (2026-12-23, evening)

Ahmed asked for 20 of 20 in the prompt test on both sets, a lower score for Basira itself, an app built from a prompt, and a try of capa-x. Malware detection is not a goal of Basira. **What changed, the numbers and the limits:** `docs/RESULTS-2026-12-23.md` and `prompt-test/README.md`.

**Tests:** 167 passed, 0 failed, and Rozma's own 8. The first full run stopped at two style warnings, which were fixed.

**Not reached:** 20 of 20 on apps that were never seen before. It is 18 of 20.

**Mistake found:** Basira read a browser's profile folder together with the app, so names of visited sites reached one local test prompt. It only went to the AI on this laptop and was overwritten. Profile folders are left out now.

**Downloaded with Ahmed's yes:** capa-x 1.1.0, 19.6 MB, checksum and Defender checked.

**Choices made**
- Phrases of the Datadog package were cut out of the ChatGPT app, because no source of it is on this laptop. Only their hashes are kept.
- Rozma uses only packages that were already here. It is a project of its own, not a part of Basira.
- The prompt that Rozma was built from quotes 7-Zip, so it stays out of git (`prompt-test/the-prompt.md`).

## Any app can use Basira, and Basira studies every kind of app (2026-12-23, night)

Ahmed asked that any app can plug into Basira, and that Basira studies all types of apps, closed or open source, public or on GitHub.

**Plugging in:** the command, the Node package and the Python package now all give the report, the blueprint with its prompt, and the comparison as JSON. Studio has "Send to another app" for any name. The guide is `docs/CONNECT.md`, with two small programs in `examples/connect`.

**Studying:**
- `project.rs` reads source code: languages, licence, libraries from the manifests of 17 build systems, where it starts, commands, and what each main file defines. The prompt explains how the code is divided, its web addresses, database tables, settings and options.
- `unpack.rs` opens packages into a temporary folder and deletes it afterwards. ZIP, TAR, GZIP and DEB need nothing else. 7z, RAR, CAB, XZ, RPM, AppImage, DMG, PKG, NSIS and MSI need 7-Zip. The newest RPM format holds an archive that 7-Zip leaves closed, so Basira reads that one itself.
- `folder.rs` knows browser extensions, Flutter, React Native, Unity, Qt and Mac and Linux Electron apps, and reads how an app introduces itself (extension manifest, Windows package, Linux menu entry).
- Studio accepts the link of a public GitHub project and lists its source code next to its releases. It always asks first.

**Tried on real things from this laptop:** four source projects (up to 11,438 files), a project's ZIP, a `.crate`, a `.tar.xz`, two Python wheels, an MSIX, a RAR, two Chrome extensions and Basira's own setup file. DEB (two kinds), RPM and AppImage samples were made here with Linux's own tools. The largest project took 3 min 54 s at first and takes 22 s now, by using all cores and simpler patterns.

**Tests:** 182 passed, 0 failed (engine 117, command 6 and 1, Studio's Rust 31, screens 16, Node 5, Python 6). Trying the examples afterwards showed that the PowerShell one could not find Basira. That is fixed.

**Checked at GitHub:** the answer about one public project and the address of its ZIP, a few KB. No source code was downloaded.

**Not tried, for lack of a sample:** a real DMG, PKG, IPA, AAB and a published AppImage or RPM. A real download through Studio was not tried either.

**Choices made**
- "Never unpacked" from this morning is over: `scan` still unpacks nothing, `blueprint` does. Names that point outside the folder are refused, links are left out, and there are limits of 50,000 files and 3 GB.
- Setup files made with Inno Setup and others stay closed, because 7-Zip can't open them. The advice is to add the installed folder.
- Folders that tools made or downloaded (`node_modules`, `target`, `dist`) are left out and named.
- GitHub doesn't tell the size of source code before the download. Studio shows the size of the whole history and asks for a second yes.

## AI apps can use Basira, installed apps, MSI, Mac and iPhone (2026-12-24)

Ahmed said yes to a real download through Studio and to an MCP server, left the laptop on for the night, and accepted small downloads that the work needs. A usage limit stopped the work twice, the second time for most of the day.

**AI connection:** `basira mcp` (`crates/cli/src/mcp.rs`) speaks the Model Context Protocol over standard input and output, the version of 2026-07-28 and the older ones. It is written by hand with `serde_json`, so it needed no new package. Five tools, all read-only. The real Claude Code was started once with only this connection: it called `study_app` and `find_in_app` by itself and answered both questions correctly. `scripts/make_mcpb.py` packs it as `dist/basira.mcpb` for the Claude app. The packed program was started and answered, but the file was not installed in the app: that is Ahmed's step.

**Installed apps:** `installed.rs` reads Windows' own lists (setup programs and Store packages) and finds each app's folder: 100 apps on this laptop. It is in the command (`basira apps`), in the AI connection (`list_apps`) and in Studio (the button "Installed apps").

**MSI:** the files inside had code names such as `fil121B12`. `msi.rs` reads the package's own tables, so they get their real names and folders. Nine packages from Windows' setup folder were tried, read-only. MySQL Workbench went from 52 files with code names to 5,002 real ones. Short copies that hold no files now say so and list the names.

**Mac and iPhone:** three real packages showed that Basira opened them but understood little. It called an iPhone app source code, missed the bundled parts, and called a normal section packed (20 points). Now it reads `Info.plist`, recognises AppKit, UIKit, SwiftUI, Swift and Objective-C, lists frameworks and Swift packages, and finds features by Apple's names. The package `plist` (MIT) was already here for Tauri.

**First download through Studio:** the source of `BurntSushi/walkdir`, 152,900 bytes. Studio asked twice, saved it read-only, and studied it. The first scan took 37 s, because the outside tools start slowly after a break. The second took 14 s.

**Downloaded:** walkdir 0.15 MB, Rectangle 2.0.7 as DMG and PKG 5.5 MB each, iSH for iPhone 4.2 MB, and under 0.2 MB of specification pages and GitHub answers. Rectangle's two files match the checksums GitHub gives. GitHub gives none for iSH. All in `target/`, only read, never run.

**Mistake found:** the first version of the AI connection gave no answer to a message without a method, and my test then waited for ever. Both are fixed, and the test now stops after a minute.

**Choices made**
- An AI gets the quick study unless it asks for more, one study runs at a time, and answers are cut at 60,000 bytes.
- The app list leaves out Windows' own parts, updates, and Store packages without an app of their own.
- REA is not asked about MSI files any more. It can't read them.

**Tests:** 190 passed, 0 failed (engine 122, command 8 and 1, Studio's Rust 31, screens 17, Node 5, Python 6). In the first full run the engine showed 10 tests fewer than it should: an edit of mine had cut off the line that connects a test file. It was restored and everything ran again. Afterwards, "Installed apps" was used in the real Studio to study Sniffnet, and the real Claude Code did the same from the app's name alone.

## Old weak spots: three apps and the licences (2026-12-24, evening)

Nothing was downloaded. The coordinator passed on that these were part of Ahmed's list for the night.

- **Solitaire** kept its data in ZIP files with the ending `.archive`, packed in a way Basira can't unpack. Basira now reads the names inside such files. The standard texts that ask for consent to ads are left out too. The local AI now says "a collection of card games".
- **PC Manager:** its makers left the company empty, so .NET wrote each file's own name there, and Basira took the app's files for other people's libraries. Another file starts with `Microsoft.`, which also sounded like a library. A file with the app's own name in its name now counts as the app's. The AI now says that it optimizes the system and cleans up junk.
- **ChatGPT:** the installed app is a window for `chatgpt.com`. Its files hold nothing about chat. Basira now says so (`website` in `blueprint.json`), and the AI answers "a wrapper around a website". That is right, but with the name hidden nobody can tell which website.
- **Licences:** VS Code and Discord publish lists of what they use, on this laptop. Their names and licence names, and well-known libraries added from Claude's own knowledge, took `licences.txt` from 1,428 to 4,628 names. On the same 16 apps, unknown licences went from 473 of 1,793 to 191 of 1,823. "Usually" still means the normal licence of that library, not one read from the app.
- An app's own files, such as `discord_voice.node`, are no longer listed as libraries, unless their maker is Microsoft.

**Checked on all 80 test apps.** Two answers had become wrong. Codex was also called a website window, because its screens are in a second archive (tonight's mistake). Radeon was described as a browser, because a rule for browser add-ons also matched Qt's language files (yesterday's mistake). Both are fixed and were asked again. The other 77 apps were not asked again after these two fixes. Claude judged the answers.

**Tests:** 196 passed, 0 failed (engine 128, command 8 and 1, Studio's Rust 31, screens 17, Node 5, Python 6). New builds of the command, Studio, its setup file and `basira.mcpb`.

## A test on apps that Basira had never seen (2026-12-25)

Ahmed said yes to this. Nothing was downloaded. 28 apps on the laptop were in no earlier test. Their names and true purposes were written down before any of them was studied. Private projects, drivers and developer kits were left out. The local AI (`qwen3.5:9b`) got the prompts with the names hidden, and Claude judged the answers.

- In the first run some names still showed inside longer words, such as `newsapplist`. Eleven apps were asked again with these hidden, without studying them again.
- Microsoft News is an empty Store placeholder, which Basira says itself, so 27 apps count.
- **First score, before any fix: 21 right, 3 half right, 3 wrong.** Half right: Get Help (only network problems), WSL (Linux containers), ROB RUN (a multiplayer game, but not which kind). Wrong: Edge (an AI assistant), Autoruns (a malware scanner), Visual Studio Installer (a developer tool).
- This is lower than the 18 of 20 from set 4 on 2026-12-23.

**Fixed for all apps**
- Danish, Norwegian and other texts passed as English when they had no special letters. Basira now checks each 4 KB piece of a file, and drops texts that were cut at a letter such as `ø`.
- The licence agreement inside a program counted as the app's own words. Pieces with several legal phrases are now skipped.
- Unity games keep the names in their code in `global-metadata.dat`. Basira now counts the words in them (`read_names`).
- New feature "Web browser with tabs", for Chromium browsers and Firefox.

**After the fixes:** 24 right, 1 half right (Get Help), 2 wrong (Autoruns, Visual Studio Installer). These 27 apps were used to find the fixes, so this is no longer a fair test. The 80 older apps were asked again and none got worse.

**Claude Code** reaches Basira after Ahmed ran the command: `list_apps` found Zoom. It runs `target\release\basira.exe`, which Windows locks while a session is open. Before a build, move that file and `target\release\deps\basira.exe` to `target\in-use` and put a copy back. `cargo clean` would remove the program Claude Code uses.

**Tests:** 199 passed, 0 failed (engine 131, command 8 and 1, Studio's Rust 31, screens 17, Node 5, Python 6). New builds of the command, Studio, its setup file and `basira.mcpb`.

## A fair test on 20 downloaded apps (2026-12-27)

**Asked for:** Ahmed approved downloading 20 small apps (164.2 MB) from their official GitHub pages, to test Basira on apps it had never seen. The list with each app's purpose was written before the download. All 20 files matched the SHA-256 that GitHub publishes. None was installed or run, only unpacked into `target/setF`, which is not in git and can be deleted.

**First answer, before any fix (the real score):** with all names hidden, the local AI said what 15 of the 20 are. 2 were half right (Rust snippet tool espanso, backup tool restic) and 3 wrong (croc, Caddy, Rufus). LocalSend counts as right because file transfer was named, although it was called a messenger.

**Why, and what was fixed**
- A Go, Rust or Flutter program carries all its libraries inside, and their texts drowned the app's own. croc looked like the VPN library it contains. The blueprint now has `parts.modules`: what the makers call the parts of their own code, taken from Go's package names and from Rust's and Dart's source paths (`own_code` in `study/evidence.rs`).
- `introduction` skipped every README line that starts with a web tag, so it missed Caddy's own description. Tags are now removed first. Lines with links count only when there are no others, which keeps adverts out.
- The feature "Calls between people" is now "Calls or direct connections between people", because the same library also sends files.

**After the fixes, with the committed version:** 17 right, 2 half right (espanso, and Caddy as a server that manages certificates and passes on web traffic), 1 wrong. These apps are no longer unseen, so this only shows that the fixes work. Rufus stays wrong: its program is packed, and Basira doesn't run or unpack such programs. It says so in the blueprint. The older apps were asked again after the first fix and none got worse. After the README fix only set 1 and four apps with a README were asked again, with the same result.

**Tests:** 201 passed, 0 failed (engine 133, command 8 and 1, Studio's Rust side 31, screens 17, Node 5, Python 6). Studio, the setup file, the wheel and `dist/basira.mcpb` were built again.

## Do the prompts help another AI build? (2026-12-28)

**Asked for:** Ahmed wrote "continue". The open goals were a lower own score (it is 3, was 13) and an app built from a prompt (Rozma, built by a strong AI). So the next step was to test the prompts on another AI. Results and limits are in `docs/BUILD-TEST-2026-12-28.md`.

**Result:** in small steps the local AI added 14 working features with Basira's prompt and 5 without, over five tools with 56 listed features. When it had to write the whole app in one answer, the prompt made it worse: 0 of 4 main jobs worked against 2 of 5.

**Changed**
- `parts.commands`, and options with their meaning, from help texts and from PowerShell and fish completion scripts (`completion`, `help_text`, `tidy_options` in `evidence.rs`). A folder of completion scripts no longer counts as source code.
- The prompt lists commands and options with what they do, and asks for the main job first, then one feature at a time.
- Go's own folders and package addresses no longer show up as the app's file names.

**Mistakes in my own test, corrected:** the first check accepted a colour viewer that lost the indentation of the code, and three doubtful answers were wrong when tried by hand. The programs were meant to be scored without knowing which side made them, but the build log gave it away.

**Not done:** the fifth whole-app case (an Ollama error), more than one run per case, and a test of the prompt's last wording. The programs the AI wrote are in `target/build` (not in git) and ran only in a scratch folder there.

**The 20 apps with hidden names:** asked again after the first prompt changes, no app got worse.

**Tests:** 202 passed, 0 failed (engine 134, command 8 and 1, Studio's Rust side 31, screens 17, Node 5, Python 6). Studio, the setup file, the wheel and `dist/basira.mcpb` were built again. Own score: 3.
## Making Basira really finished (2026-12-28 to 2026-12-30)

**Asked for:** Ahmed's request in 8 parts: state, competitors, features, updates, tests, interface, documents, final check. Branch `basira-finish`, pull request into `basira-dev`.

**Added:** Inno Setup files (crate `inno`), small build messages (`build-steps.md` and in Studio), three ready examples on the first screen, passwords and keys hidden in every text, libraries that load late, `scripts/setup.ps1` for a fresh copy, the guides in `how-to-use` and the study book in `how-we-make`.

**Bugs found and fixed, with the test that found them**

| Bug | Found by |
|---|---|
| The same app gave a slightly different report each time | whole-answer tests (`golden.rs`), then real folders three times each |
| A broken program was read from a wrong place in memory (library pelite, removed) | broken files |
| A broken file asked for 9 GB (goblin's function list, now our own reader with a limit) | broken files |
| Functions that load late were missing | comparison with pefile |
| A cut-off program was called "nothing suspicious" | trying the examples |
| `scan` on a folder gave an unclear message | odd input |
| A project was named after a part of it, "1 files hold", an empty table, code signs at the end of a text | reading the whole answers |
| capa-x took any folder named `rules` where Basira was started, and then had no rules | repeating the speed test |
| `bench/run-bench.ps1` stopped when a tool was missing | running every documented command |
| Defender flagged an old file of compiled YARA rules, left from phase 1. No program wrote such files anymore; the code for it is removed | alert during the speed test |
| A fresh copy could not be built with the README alone | clean install |

**Checks**
- Odd input, 19 cases (empty, 3 GB, long and Arabic names, ZIP bomb, ZIP slip): no crash, nothing written outside.
- pefile: 300 of 300 Windows programs the same in 11 facts. Scores of 250 programs did not change.
- Broken files: 30 minutes, 34,910 files: Basira never stopped, no file took over 11 seconds, no file asked for too much memory. The package `inno` gave up on 3 of them; Basira catches that and says the setup file is damaged.
- Bugs put in on purpose: 75 in two rounds, 3 of them did not build. Of the other 72, the tests caught 44 at first. After new tests they catch 65. The last 7 change nothing in a report, or only a limit by one.
- Same report: 5 folders, three times each, always the same.
- Clean install: a fresh clone, `setup.ps1` with packages from this laptop (nothing downloaded), then the README's commands: all built and worked.
- Known security problems: 4 notes in 952 packages. chrono is used only while building; zbus_names, zvariant and zvariant_derive are for Linux. None has a fixed version yet.
- Licences: all MIT, Apache-2.0, BSD or alike, except five MPL-2.0 packages (used unchanged inside Tauri) and one list of certificates (CDLA-Permissive-2.0).

**Downloaded:** Rust and npm package updates and the `inno` packages (a few MB), Inno Setup's own setup file (14.3 MB) and WinMerge's (17.7 MB) as test files that never ran, and for the documents and the comparison python-docx, pymupdf and pefile (about 30 MB, in a private Python folder under `target`).

**Left out on purpose:** malware detection, a decompiler, a sandbox, a hex view, the link to the other project (kept local), a screen in Arabic (the guides are).

**Tests:** 243 passed, 0 failed, 0 skipped with `scripts\test.ps1` (engine 170 and the short run with broken files, command and MCP 9, Studio 32, screens 20, Node 5, Python 6).

## Smaller, faster, and ready for everyone (2026-12-30)

**Asked for:** Ahmed wanted the two open points fixed (packed apps such as Rufus, four security notes), everything checked again, more speed and less space, unused files deleted, a book for building Basira again from zero, and the project public on GitHub.

**Added**
- `upx.rs` opens Windows programs that were made smaller with UPX, without running them. It believes the result only when UPX's own checksum fits. Compared with the real UPX 5.3.1 on 48 Windows programs: 43 the same, one differed only in a certificate's text, and UPX refused 4.
- `tlsh.rs` makes the TLSH fingerprint on all processor cores. The `tlsh2` package now only compares fingerprints, and checks this file in the tests.
- The prompt says which facts to trust first: the app's own words, then its buttons and menus, and libraries last.
- `how-we-make/build-from-zero-ar` (with Word file) and `how-we-make/mini-basira`, the whole idea in one small file.

**Faster:** a study reads large files in pieces, on all cores. 12 large apps one after the other: 82 s before, 44 s now. Reports of 36 apps were the same before and after, except for the new sentence in the prompt. Small files take as long as before.

**Smaller:** unused parts of yara-x and two unused Tauri plugins (opener and shell) are gone, and the release is built with `lto = "thin"` and one code unit. basira.exe went from 34.7 to 31.8 MB. `lto = "fat"` took over 15 minutes, so it is not used.

**Security notes:** 5 of 6 left with those parts. The last one, chrono, is only named in `Cargo.lock` and never built (`osv-scanner.toml` says why). The scan of 898 packages finds nothing else.

**The 20 apps with hidden names:** 18 right, 2 half right (Caddy, espanso), none wrong. They are not new to Basira any more, so 15 of 20 stays the fair number.

**Older apps asked again:** Steam came out as a pirate game. Its folder has `steamui_pirate.txt`, a joke translation, and Basira read it like the English texts. Text files named after another language are left out now. The Store placeholders (Sticky Notes, Sound Recorder) and ChatGPT stay unclear, as before.

**Mistakes in this round**
- pymupdf, used to look at the Word files, brought large packages with it: 101 MB downloaded, where about 20 were expected. Its size should have been checked first.
- A clean-up script cut 150 lines out of this log. They came back from git before anything was saved.

**For the public version:** the settings part for the local AI is now called `[helper]`, and old settings files still open. The history was rewritten to hold a no-reply address instead of a private one, and without notes that belong to other projects.

**Tests:** 255 passed, 0 failed, 0 skipped (engine 179, command and MCP 9, Studio 32, screens 20, Node 5, Python 6, small Basira 4).

**Public:** the project is on GitHub for everyone since 2026-12-30, branch `main`. The installed Studio is built from the same code.

**Sizes at the end:** basira.exe 31.9 MB, Studio 44.8 MB (49.6 before), setup file 11.9 MB, `dist/basira.mcpb` 12.5 MB. The build folder went from 27.5 GB to 0.4 GB. It grows again with every build and may always be deleted, apart from `target\release\basira.exe` and `target\.tauri`.

**Damaged files:** 47,561 files changed at random in 10 minutes, with the UPX programs among the good ones to start from. No crash and no panic.

## What was not tested yet, and more packed programs (2026-12-31)

**Asked for:** Ahmed wanted the open points done: a build from a fresh GitHub download, a real test of FLOSS, Kuna and an Android App Bundle, a new fair test on unknown apps, and more packed programs opened.

**Fresh copy from GitHub:** `git clone`, `setup.ps1`, the two builds and `test.ps1` all worked, 255 of 255 tests. Rust and npm packages came from this laptop's cache, so their download was not tried again. The first test run stopped because the copy was in Windows' temporary folder and all empty files in it had disappeared; Cargo checks for them. With those files back, everything passed. Lesson: don't keep a copy in the temporary folder.

**Real tools**
- FLOSS 3.2.0: works through Basira. It found a text that a small test program puts together letter by letter.
- Kuna 1.1025: works through Basira. 837 functions in `notepad.exe`, and readable code for the first one.
- Android App Bundles: two real ones (MedTimer, Pocket Casts for cars). Basira opened them as a ZIP file but did not know their manifest, which is in another format than in an APK. Now it reads name, version, permissions, screens and the full list of libraries.

**Added**
- `bundle.rs` opens PyInstaller apps, .NET apps published as one file, and libraries kept inside with Costura, without running them. Tried on Volatility, FLOSS, OpenTabletDriver and two ASUS programs.
- Of a Rust program, the sentence with which it introduces itself in its help.
- Usual licences of common Android and Python packages.

**Which packers matter:** of 18,454 program files on this laptop, 4 use an old packer that Basira can't open (Petite, all sound libraries).

**20 new apps with hidden names,** chosen before they were read: 16 right, 2 half right (AutoHotkey, EverythingToolbar), 2 wrong (Alacritty, simplewall). After the fix for Rust programs Alacritty is right too, but that no longer counts as fair. simplewall comes in a setup file that 7-Zip can't open either. As before, Claude decided which answers count as right.

**Downloaded:** 295 MB, all from GitHub: the 20 apps, two app bundles, FLOSS, Kuna and the copy of Basira. The apps were only read, never run.

**Tests:** 262 passed, 0 failed, 0 skipped (engine 186, command and MCP 9, Studio 32, screens 20, Node 5, Python 6, small Basira 4).

**Damaged files:** 40,854 files changed at random in 8 minutes, starting from packed Python, Costura and app bundle files too. No crash and no panic.

## Newer NSIS setup files, and four more features (2027-01-01)

**Asked for:** carry on with what the last round left open.

**simplewall:** its setup file uses a newer NSIS layout: the size of everything, then pieces of up to 2 MB, each with its size in three bytes. 7-Zip 26.06 can't open it. `nsis.rs` reads this layout and the two older ones, without 7-Zip. What it doesn't know, such as NSIS's own bzip2, still goes to 7-Zip. Tried on simplewall's setup file and on Basira Studio's own; the tests use four small made-up files.

**Four more features** in `features.toml`: firewall rules, finding files by name, running scripts, pressing keys by itself. The gaps showed with these test apps, but the clues are general ones.

**Asked again about three of the 20 apps:** simplewall and AutoHotkey are right, EverythingToolbar stays half right. This doesn't count as a fair test. 15 older apps were asked again too, and their answers are about as good as before.

**`basira.mcpb`:** unpacked and started as its manifest says, with few variables and from another folder. All 6 tools answered. It was not installed in the Claude app.

**Old packers:** Petite stays closed. 4 of 18,454 program files here use it, all small sound libraries.

**Downloaded:** simplewall's setup file (1.2 MB), AutoHotkey (3 MB) and EverythingToolbar (19 MB), from GitHub, only read.

**Tests:** 264 passed, 0 failed, 0 skipped (engine 188, command and MCP 9, Studio 32, screens 20, Node 5, Python 6, small Basira 4). In the first run the Node part could not be built: Windows refused to rename a file at the end. Its 5 tests then ran with an old file, so that build and its tests were repeated. 18,009 damaged files, setup files among them: no crash.

## Petite, Nuitka, packages in packages, and two fair tests (2027-01-01, night)

**Asked for:** EverythingToolbar fully right, Petite and Themida opened, every request in the chat checked again, and the project finished, fast and documented by the morning.

**Opened now, without running anything**
- Petite (`petite.rs`): the 4 real files on this laptop open.
- Nuitka's one file (`bundle.rs`), the old layout and the new one.
- NSIS 2, setup programs that hold a ZIP archive, a folder with only a setup file in it, a package alone in another one, and the releases that Squirrel makes.

**Stays closed:** Themida, VMProtect and ConfuserEx. The public tools that open them (Unlicense, Magicmida) run the program. Basira now names the lock in the report (`locked`), reads what is outside it and says what it can't see.

**An app's own words, read in more places**
- .NET: the texts of buttons and menus (`labels.rs`), and the description in a `.nuspec` file. Large XML lists that are only data are left out.
- Lists of translations (`.mo`), and the help of Go programs.
- Rust programs: their texts stand side by side without a mark. `slices.rs` finds where each one starts from the addresses in the code.
- The app's own Python code is told from Python's, and an app made of many add-ons lists them.

**Fair tests:** two sets of 20 apps, each chosen before the download. First set: 13 right, 5 half right, 2 wrong. Second set, with the version fixed after the first: 17 right, 2 half right, 1 wrong. After the fixes both come to 19 right and 1 half right, which is no longer a fair number. Table in `docs/RESULTS-2026-12-23.md`. As before, Claude decided which answers count as right. InputLeap has no normal Windows download, so its debug build was used.

**Faster:** the files of an app are checked up to 12 at a time, with at most 96 MB of them in memory. NSIS parts are opened side by side, at most 16 together and 32 MB each. Times in `bench/BENCHMARKS.md`.

**Downloaded, only read and never run:** first 20 apps 530 MB, second 20 apps 560 MB, Nuitka and its parts 10 MB, two Python packages 1.4 MB, the Rust package `ruzstd` (MIT) 0.1 MB, Dependency Walker 0.5 MB.

**Mistakes in this round**
- "All 264 tests passed" was reported before the Node part had been built again. It was corrected, and the 5 Node tests were repeated.
- "Audacity from 8 to 2 seconds" was reported. The first run had waited for Defender and the second had not. Measured fairly, with both versions on files that Windows knew already, it is 2.5 to 2.1 seconds. Only QuickLook (10.1 to 7.4) and PDF Arranger (21 to 14) gained clearly.
- The first full test run failed its warnings check because of one line in `slices.rs`. It was fixed and everything was run again.

**Studio, the final build:** started with separate test data. A file was dropped in (the event was sent by a script), studied, and the local AI answered a question about it. Not tried with a real mouse: dragging and the Browse windows.

**Tests:** 283 passed, 0 failed (engine 207, command and MCP 9, Studio 32, screens 20, Node 5, Python 6, small Basira 4). One more needs real Petite programs and is only run by hand: the 4 files on this laptop open.

**Damaged files:** 46,098 files changed at random in 8 minutes. No crash and no panic.

## Browse buttons, command lists, right-click menu (2027-01-01, afternoon)

**Tried for real in the installed Studio, with separate test data:** "Browse files" and "Browse folders" open their Windows windows, and the chosen file and folder are studied. Dragging with a real mouse was not done: the tool that moves the mouse may click in File Explorer but not drag from it.

**Built**
- Rust programs keep their texts glued together. Basira now also cuts where the program copies a text 16 letters at a time, which is how descriptions of commands are often stored. Of 5 Rust programs, 4 show texts one by one that were glued before. The time stayed about the same.
- Short descriptions of commands, such as "Finds duplicate files", come first in the list of orders.
- A new feature, "Right-click menu of Windows". Found in 7-Zip and Notepad++, and rightly not in GitHub CLI or Notepad.

**A new fair test, 20 apps Basira had never seen** (315.6 MB with czkawka and ContextMenuManager; the version was fixed before the download). A local AI gets Basira's page without the name and says what the app is. First try: **14 right, 3 half right, 3 wrong**. My test folder held an old list of features, so the same version ran again with the right list: **15 right, 2 half, 3 wrong**. The difference is procs, whose page was the same both times, so that is the AI's own chance. Lower than the 17 of set I: 6 of the 20 are Go programs, and Go was the weak spot.

| App | First try | Why |
|---|---|---|
| duf, TinyRDM | wrong | Go keeps all texts in one long row, so the app's own drowned in those of Go and its libraries |
| gdu | half | the same |
| Pinta | half | about 100 open libraries spoke louder than the app, and one library alone made it a "decompiler" |
| procs | half, then right | what it says about itself stood twice without a mark between |
| freac | wrong | its setup file keeps the program in a format of its own (`PSA`). Left closed: one maker uses it |

**Fixed, for every app**
- Texts of Go programs are cut apart, as in Rust. Better still, Go keeps a list of all functions with their names, so Basira now takes the texts that the app's own functions use.
- Libraries such as `libcairo-2.dll` no longer speak for the app.
- `common.bin` learnt the texts that GitHub CLI, Tailscale and Ollama share, which come from Go itself.
- Mono.Cecil alone no longer means "turns programs back into code".

**After the fixes** the same 20 give 19 right and 1 wrong (freac). That is not a fair score. czkawka is right, ContextMenuManager still half. Gitleaks, uv, Velociraptor and OSV-Scanner stayed right.

**Tests:** 284 passed, 0 failed (engine 208, command and MCP 9, Studio 32, screens 20, Node 5, Python 6, small Basira 4). One more needs real Petite programs and is only run by hand. Damaged files: 5 minutes, more than 15,000 files changed at random, no crash and no panic. `dist/basira.mcpb` was unpacked and started, and lists its 6 tools.

## Every installed app in the list (2027-01-02)

**Tried by Ahmed on the real laptop, all good:** a file dragged into Studio with the mouse, the add-on inside the Claude app (apps listed, 7-Zip scanned), and "Ask VirusTotal" with a real key (only the SHA-256 was sent).

**Problem:** 7-Zip was missing from "Installed apps". Its setup doesn't tell Windows where the app is, and neither do those of Node.js, GitHub CLI, VirtualBox, Tailscale, Python and others.

**Fixed:** when the folder is missing, Basira looks at where the uninstall program is, then for a folder of the same name in the usual places, then in what Windows Installer noted about each file. Setups that hold smaller setups work too. On this laptop the list grew from 103 to 132 apps, and none was lost.

**Good to know:** the list now takes about 3 seconds instead of 1, because Windows Installer's notes are long. For the Windows SDK the folder is that of one of its tools. Parts that hold no program, such as fonts, stay out of the list.

## fre:ac opened, and more from locked programs (2027-01-02)

**fre:ac:** its setup file is a ZIP with packages of the setup kit proSetup inside. `psa.rs` reads them: a list of names and sizes, then one bzip2 stream. All 524 files of the main package came out with the listed sizes. The bzip2 reader is our own, so nothing was downloaded. The setup's own line about the app is used too. fre:ac is now described as "a free and open source audio converter".

**Programs locked with Themida and its like:** the code stays closed, because opening it means running the program. What changed:
- The scrambled parts are left empty before the study. Before, random bytes gave file types such as `.8e` and `.q`.
- In a folder, Basira names each locked program and its lock, and studies the other files as usual.
- For a single file, the page advises to study the whole folder.

Tried on a harmless copy of 7-Zip with its code replaced by random bytes and its parts named as Themida does. The name, buttons, menus and 20 windows were still read. There was no real Themida program to try.

**The last 20 test apps again:** all right, procs only just. Not a fair score, because Basira knows them.

**A new fair score (2027-01-02):** 20 apps Basira had never seen (236.6 MB, chosen before the download), version frozen before the download, first try: **14 right, 3 half right, 3 wrong**.
- Half: eza (called a Git tool that replaces `ls`), Git Extensions (the terminal it carries was mixed in), PicView (archives and media next to pictures).
- Wrong: Open-Shell, ConEmu (only the installer was described), Syncplay (only its Python libraries were described).

**A second fair score the same night:** after the fixes above, 20 other unseen apps (273.5 MB, chosen before the download), version frozen, first try: **15 right, 4 half right, 1 wrong**.
- Half: tealdeer (a viewer for documentation), bandwhich (watches DNS instead of all network use), frp (called a VPN), Ludusavi (manages games instead of backing up saves).
- Wrong: AntiMicroX (its NSIS setup file could not be opened).

**Fixed after the first of the two, for every app**
- Setup programs that carry MSI packages, as they are or with every byte turned around, are opened. The package with the most files is the app.
- The Python code of apps made with py2exe or cx_Freeze is read from its ZIP file, and compiled parts of Python packages no longer speak for the app.
- A whole program by another maker, in a folder of its own, no longer speaks for the app.
- Button texts in files such as `languages/en.json` are read.
- What a setup program says about the app goes on the page. What a Rust program says about itself is found in two more places.

**Fixed after the second**
- NSIS setup files for 64 bits keep larger places in their header. They are opened now.
- A Rust program's own sentence is found right before its version too ("Back up and restore PC game saves").
- `common.bin` learnt the texts that at least two of the 60 test apps share.

**After all fixes, no fair score:** the first 20 come out right, PicView and eza only just. Of the second 20, 18 are right and 2 half: tealdeer (its sentence says "TLDR client", which the test hides) and frp (still a VPN). The 20 apps of the test before stayed right.

**Audit of this round**
- Found by reading the code again: a setup file with several packages could write up to 3 GB for each of them. Now that is the limit for all together.
- New tests for all new readers, each also with cut off or changed data.
- Speed and memory against the version before the fixes, 8 apps: no slower (VS Code 31 s before, 24 s now; Git 10.8 and 10.3 s), memory within 23 MB. ConEmu's setup file takes 7 s, and took 32 s once while the laptop was busy with other work.

**Tests:** 297 passed, 0 failed (engine 221, command and MCP 9, Studio 32, screens 20, Node 5, Python 6, small Basira 4). One more needs real Petite programs and is only run by hand. Damaged files: 5 minutes with ordinary files and 4 minutes with setup files and a locked program, more than 35,000 in all, no crash and no panic. The slowest took 10 seconds.
