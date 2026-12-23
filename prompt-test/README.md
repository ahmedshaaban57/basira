# Rozma: an app built from a Basira prompt

This folder answers one question: is Basira's prompt good enough to build something from it?

Basira studied 7-Zip. From its prompt alone, Rozma was written: a small Windows app that packs files into a ZIP, shows what is in a ZIP, tests it and unpacks it. Nothing of 7-Zip was copied: no code, texts, pictures or names. All libraries are open: Tauri (MIT or Apache-2.0), zip (MIT), walkdir (MIT or Unlicense), tempfile and serde (MIT or Apache-2.0).

Start it:

```powershell
.\target\rozma\release\rozma.exe
```

Build and test it again (no internet needed), from the folder `prompt-test\rozma`:

```powershell
cargo test --offline --target-dir ..\..\target\rozma
```

```powershell
cargo build --release --offline --target-dir ..\..\target\rozma
```

## What the prompt gave

- What the app is for, which features belong to it, and open libraries for them.
- What a window for packing and one for unpacking need: where to, what to do with a file that is already there, progress, stop.
- The hard cases: Arabic names and emoji, damaged and very large files, a full disk, a file in use, stopping half-way.

## What it lacked, and has now

| Missing | Now |
|---|---|
| What is on the windows and in the menus | Read from the programs and listed |
| Only English texts | Translations are skipped |
| Harmful ZIP files: names that leave the folder, device names, links, false sizes | In the check for compressed files |
| The note that a file came from the internet | In the same check |
| One bad file among many | In the cases that every part must handle |
| A file that is already there, and half-written files | In the same cases |

The last four were added from what I know about such programs, not found in 7-Zip by Basira.

## What Rozma can't do

It knows ZIP only, no passwords, 7z or RAR, and it has no settings or entries in the right-click menu. It is a first version, about 1,050 lines with its tests. An AI that knows archives well wrote it, so another AI may need more help with the same prompt.
