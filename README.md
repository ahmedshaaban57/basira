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
| `docs`, `bench`, `samples/benign` | Guides, benchmarks, harmless test files |

## Commands

Run these in PowerShell from this folder.

Run every test (offline):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\test.ps1
```

Run the command-line tool:

```powershell
cargo run -p basira-cli -- --help
```

Take a first look at a file, and ask the installed tools too (add `--deep` for
the slow ones):

```powershell
cargo run --release -p basira-core --example look -- C:\Windows\System32\notepad.exe --tools
```

Open the desktop app in development mode:

```powershell
npm.cmd run tauri -w app -- dev
```

## Settings

Basira finds most tools by itself. To name tools or rule folders, copy
`basira.example.toml` to `%APPDATA%\Basira\basira.toml` and edit it.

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
