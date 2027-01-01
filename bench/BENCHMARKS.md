# How fast is Basira?

Measured on 2026-12-22 on a laptop (AMD Ryzen 9 8940HX, 16 GB memory, Windows 11), on mains power. The raw numbers are in `results.json`.

## In short

- **The first look is about 2 times faster than the current way, and 2.8 times on a very large file.** It takes 2 to 5 seconds instead of 5 to 13. It also gives more: hashes, structure, sorted text and a score with reasons.
- **Most of those seconds go to loading 3,154 YARA rules.** Without rules, Basira's own work took 0.06 to 0.5 seconds on files up to 36 MB in most runs, and 2.1 seconds on a 227 MB file. Basira Studio keeps the rules in memory, so there only the first file after a start pays for them.
- **A full scan is only 1.1 to 1.6 times faster.** It waits for capa, which Basira calls but doesn't speed up. The small gain comes from running the tools at the same time.
- **capa is the slow part.** It was stopped after 5 minutes on shell32.dll and on Obsidian.exe, where it also took 7.6 GB of memory.

## First look

Basira's `scan --json --fast` against `diec -j` plus Python with `yara_x`. Both ways used the same 3,154 rules. Times are the middle one of 3 runs.

| File | Size | Current way | Basira | Times faster | Basira without rules |
|---|---|---|---|---|---|
| python.exe | 0.1 MB | 4.7 s | 2.3 s | 2.0 | 0.06 s |
| cmd.exe | 0.3 MB | 7.1 s | 3.4 s | 2.1 | 0.07 s |
| notepad.exe | 0.3 MB | 6.2 s | 2.9 s | 2.1 | 1.07 s (0.07 to 1.29) |
| shell32.dll | 7.9 MB | 6.6 s | 3.4 s | 1.9 | 0.41 s |
| vmfirmwarehcl.dll (largest system DLL) | 34.5 MB | 6.1 s | 2.8 s | 2.2 | 0.49 s |
| Obsidian.exe | 227.3 MB | 13.3 s | 4.7 s | 2.8 | 2.12 s |

The two ways don't do exactly the same work. Detect It Easy knows many more compilers and packers than Basira's own first look, and the current way gives no hashes, structure or score.

## Full scan

Basira's `scan --json` against the four tools one after another: `diec`, Python with `yara_x`, `capa` and `rea inspect-artifact`.

| File | Current way | Basira | Times faster | capa alone |
|---|---|---|---|---|
| python.exe | 14.8 s | 9.0 s | 1.6 | 5.8 s |
| notepad.exe | 38.8 s | 27.0 s | 1.4 | 27.5 s |
| cmd.exe | 50.3 s | 45.3 s | 1.1 | 39.2 s |
| vmfirmwarehcl.dll | 69.3 s | 64.5 s | 1.1 | 59.0 s |
| shell32.dll | capa stopped after 300 s | capa stopped after 300 s | no answer | over 300 s |
| Obsidian.exe | capa stopped after 300 s | capa stopped after 300 s | no answer | over 300 s |

In normal use Basira stops a tool after 2 minutes, unless the settings say otherwise, and shows the other answers.

## Most memory used

| File | diec | Python YARA | REA | capa | Basira first look | Basira full scan |
|---|---|---|---|---|---|---|
| python.exe | 30 MB | 59 MB | 205 MB | 219 MB | 76 MB | 461 MB |
| notepad.exe | 31 MB | 59 MB | 206 MB | 292 MB | 80 MB | 437 MB |
| cmd.exe | 31 MB | 59 MB | 206 MB | 347 MB | 81 MB | 448 MB |
| shell32.dll | 47 MB | 59 MB | 236 MB | 1,427 MB | 117 MB | 1,636 MB |
| vmfirmwarehcl.dll | 30 MB | 77 MB | 244 MB | 847 MB | 137 MB | 915 MB |
| Obsidian.exe | 35 MB | 273 MB | 242 MB | 7,586 MB | 409 MB | 7,668 MB |

This is the memory that a program and its helpers had reserved together at the worst moment. Basira's first look uses more than `diec` or Python alone. A full scan needs the most, because the tools run side by side.

## App Blueprints of whole apps

Measured on 2027-01-01 with `basira blueprint --fast`: the version before the files of an app were checked side by side, and the one after. Each time is the second run, when Windows had already checked and loaded the files. The memory is the most that Basira used.

| App | Before | Now | Memory now |
|---|---|---|---|
| QuickLook (folder) | 10.1 s | 7.4 s | 235 MB |
| PDF Arranger (MSI) | 21.0 s | 14.0 s | 144 MB |
| Android Studio (folder) | 31.2 s | 29.8 s | 684 MB |
| Audacity (folder) | 2.5 s | 2.1 s | 187 MB |
| KeePassXC (folder) | 1.6 s | 1.4 s | 187 MB |
| mkcert (one file) | 0.3 s | 0.3 s | 95 MB |

The very first look at an app takes longer, because Microsoft Defender reads every new file first: Audacity took 9.2 seconds then.

Setup files wait mostly for Microsoft Defender, which reads each new file before anyone else may: 5.6 seconds for the 80 MB library in HandBrake, where unpacking it takes 2.

## Which Rust parts gave a real gain

- **Hashes, structure, text and score:** a clear gain. They take well under a second for most files.
- **YARA:** a small gain. Python's `yara_x` already uses the same Rust engine. Basira's whole first look, rules included, took less time than the Python YARA step alone.
- **Calling the tools:** a gain only from running them at the same time, and only when capa isn't the one to wait for.

## What to do next

1. **Try capa-rs, a Rust version of capa.** Only this could make full scans much faster. It is a download, so Ahmed decides. Its answers must first be compared with capa's own.
2. **Don't let capa read very large programs in a normal scan.** On Obsidian.exe it took half of this laptop's memory and gave no answer.
3. **Nothing else is worth moving to Rust now.** Detect It Easy takes 0.5 to 8 seconds and REA 4 to 6, and capa hides both.

Loading compiled rules from a file would cut about 2 seconds from each `basira scan`. It was built in phase 1, but Microsoft Defender took the file for a threat, so Basira no longer has it.

## How it was measured

`bench/run-bench.ps1` made read-only copies and only read them. Each tool got one warm-up start that didn't count, then 3 runs. A run over 300 seconds was stopped and not repeated. The same arguments and rules were used on both sides.

**Not measured**
- An `.apk` file: none was found on this laptop.
- The EICAR test file: Microsoft Defender blocked it at once, as it should.
- capa-rs and Kuna: not installed.

**Limits:** this is one laptop with an antivirus that also reads every file, so times jump around a little. The notepad.exe row shows that: two of three runs without rules took over a second, and one took 0.07. Small differences mean nothing.

To repeat it (it can take an hour):

```powershell
powershell -ExecutionPolicy Bypass -File bench\run-bench.ps1
```
