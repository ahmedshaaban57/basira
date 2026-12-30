# Basira (بصيرة, "insight")

A fast, read-only first look at any file, with plain-English findings. Basira
only reads files. It never runs, opens or loads a sample.

Basira works on its own. When [REA (Reverse Engineer Anything)](https://github.com/morluto/rea)
is installed, Basira also calls its command line for deeper results.
**Basira uses REA by morluto, MIT.** It is not a fork and contains no REA code.

## What is in this folder

| Folder | What it holds |
|---|---|
| `crates/core` | The analysis engine (`basira_core`) |
| `crates/cli` | The `basira` command |
| `crates/node` | The Node.js add-on |
| `crates/python` | The Python module `basira` |
| `app` | Basira Studio, the desktop app |
| `rules` | Notes on YARA rule folders (rules are pointed to, not copied) |
| `how-to-use` | **Start here:** a guide with pictures, in English and in Egyptian Arabic, also as Word files |
| `how-we-make` | Two books in Egyptian Arabic, also as Word files: how Basira works and why, and how to build it again from zero, with every code file explained. `mini-basira` is the whole idea in one small file |
| `docs` | Details: Studio, connecting other apps, the report's layout, tests, competitors |
| `scripts` | Getting a fresh copy ready, all tests, bugs put in on purpose, the comparison with pefile, making the Word files |
| `bench`, `samples/benign` | Benchmarks, harmless test files |

## Commands

Run these in PowerShell from this folder.

**A fresh copy from GitHub needs this once.** Install [Rust](https://rustup.rs) (it
asks for Microsoft's C++ build tools; say yes) and [Node.js](https://nodejs.org) 22
or newer. The Python part also needs Python 3.13 and `py -3.13 -m pip install maturin`.
Then let this script get the building blocks, about 200 MB, into this folder:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup.ps1
```

After that everything here works without the internet.

Build Basira (once, and again after the code changes):

```powershell
cargo build --release
```

Study a file. It shows Basira's first look right away, then what the installed
tools say:

```powershell
.\target\release\basira.exe scan C:\Windows\System32\notepad.exe
```

| Add | To |
|---|---|
| `--fast` | get only Basira's own first look, without other tools |
| `--deep` | run the slow tools too (FLOSS, REA with Ghidra, Kuna) |
| `--rules DIR` | use the YARA rules in that folder |
| `--json` | get the full report, described in `docs/report-schema.md` |

Find an installed app's folder by its name (without a name it lists them all):

```powershell
.\target\release\basira.exe apps obsidian
```

See which tools are installed:

```powershell
.\target\release\basira.exe tools
```

Study how an app is built. This saves `report` and `blueprint` as `.md` (for
people and AI helpers) and `.json` (for programs) in the folder after `--out`, and
`build-steps.md`: small messages that help an AI build an app of the same kind.
Give it the app's folder, a project's source code, or a package such as a ZIP,
setup file, `.crx`, `.apk`, `.deb` or `.whl` (the full list is in
`docs/STUDIO_GUIDE.md`). Without `--out` it prints the blueprint:

```powershell
.\target\release\basira.exe blueprint "C:\path\to\an app" --fast --out C:\path\to\results
```

Add `--about "It keeps my notes"` to say what the app is for. The prompt for an AI
at the end of `blueprint.md` gets much better with it.

Compare two files or two app folders:

```powershell
.\target\release\basira.exe compare "C:\path\to\app one" "C:\path\to\app two" --fast --out C:\path\to\results
```

Both also take `--deep`, like `scan`.

Check a folder of YARA rules for mistakes:

```powershell
.\target\release\basira.exe rules check C:\path\to\rules
```

Run every test (offline):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\test.ps1
```

Add `--json` to `scan`, `blueprint`, `compare`, `apps` or `tools` to get the answer as data for
another app. **`docs/CONNECT.md` explains how any app can use Basira**, with two
small programs to copy from. It also shows how to connect Claude or another AI app,
which can then use Basira by itself (`basira.exe mcp`).

### From Node.js

Build it:

```powershell
npm.cmd run build -w crates/node
```

Try it:

```powershell
node -e "require('basira-core').analyzeFile('C:/Windows/System32/notepad.exe', { tools: false }).then(r => console.log(r.score))"
```

It has `analyzeFile(path, options)`, `blueprint(path, options)`,
`compare(a, b, options)`, `toolStatus(options)` and `version()`. All but the last
return promises. The options are `deep`, `tools`, `rules` and `config`, and for a
blueprint also `about`: what the app is for.

### From Python

Build the wheel into `dist`:

```powershell
py -3.13 -m maturin build --release --manifest-path crates\python\Cargo.toml --out dist
```

Make a private Python environment and install it there (no download):

```powershell
py -3.13 -m venv .venv
```

```powershell
.\.venv\Scripts\python.exe -m pip install --no-index --find-links dist basira
```

Try it:

```powershell
.\.venv\Scripts\python.exe -c "import basira; print(basira.analyze_file('C:/Windows/System32/notepad.exe', {'tools': False})['score'])"
```

It has `analyze_file(path, options=None)`, `blueprint(path, options=None)`,
`compare(a, b, options=None)`, `tool_status(options=None)` and `version()`, with
the same options as Node.

### Desktop app

Build Basira Studio (5 to 15 minutes the first time):

```powershell
npm.cmd run tauri -w app -- build --no-bundle
```

Open it:

```powershell
.\target\release\basira-studio.exe
```

To make a setup file (about 12 MB, in `target\release\bundle\nsis`), leave out
`--no-bundle`. The first time, this downloads about 2.5 MB of installer tools into
`target\.tauri`.

Drop a file or a folder on it, or use the Browse buttons. A file is copied to
`%LOCALAPPDATA%\Basira\cases` as a read-only `sample.bin`; a folder is only read
where it is. Nothing you add is ever opened or run. Removing a case deletes
Basira's copy and reports, never your original.

`docs/STUDIO_GUIDE.md` explains every tab: the feature finder, comparing two
apps, saving reports and the App Blueprint, "Ask your own AI" (off until you switch it
on) and "Send to another app" (which only writes to Basira's own outbox folder).

"Paste a link" and "Type a name" (winget, npm, PyPI, crates.io, NuGet, GitHub
releases) show the size first and download only when you press Download. The
most is 500 MB. When the site gives a checksum, Basira checks the file and
warns if it is different. VirusTotal and MalwareBazaar are off until you add
your own key in Settings, and they get a file's SHA-256 only, never the file.

## Other tests

`scripts\test.ps1` runs all normal tests. Four more take longer:

| Command | What it does |
|---|---|
| `py -3.13 scripts\mutate.py 40` | Puts 40 small bugs into a copy of the engine, one at a time, and shows which ones no test notices |
| `py -3.13 scripts\compare_pefile.py` | Compares Basira's facts about Windows programs with the well-known pefile library (needs `pip install pefile`) |
| `py -3.13 scripts\compare_upx.py path\to\upx.exe` | Packs Windows programs with the real UPX and checks that Basira gets the same back |
| `cargo test --release -p basira-core --test broken_files` | Changes good files at random. Set `BASIRA_FUZZ_SECONDS` to let it run longer |

## Settings

Basira finds most tools by itself. To name tools or rule folders, copy
`basira.example.toml` to `%APPDATA%\Basira\basira.toml` and edit it. The Settings
page in Basira Studio changes the same file.

The features Basira looks for are in `features.toml`. To change them, press "Make
my own copy" on the Feature finder tab, or copy that file beside `basira.toml`.

## Working offline

Rust packages are copied into `vendor/`, and `.cargo/config.toml` points Cargo
there with the network off. `vendor/` is not in git. On a fresh copy of the
project, recreate it by switching the offline setting off for a moment (this
downloads about 130 MB):

```powershell
Rename-Item .cargo\config.toml config.off
```

```powershell
cargo vendor --locked vendor
```

```powershell
Rename-Item .cargo\config.off config.toml
```

## Licence

MIT, see `LICENSE`. Third-party packages keep their own licences. Tauri brings in
five small MPL-2.0 packages (`cssparser`, `cssparser-macros`, `dtoa-short`,
`option-ext`, `selectors`). Basira uses them unchanged, which MPL-2.0 allows
alongside MIT code.
