# Basira Studio guide

What each part of the app does and how to use it. No coding needed.

Basira only reads files. It never runs, opens or loads what you study.

## Start

Open the app from the Basira folder:

```powershell
.\target\release\basira-studio.exe
```

The first screen has three examples to try: Notepad, a small Python project, and two
versions of that project to compare. They need no internet. **Study something new**
brings you back to it.

Add something to study in one of these ways:

- **Drop** a file or a folder on the box at the top.
- **Browse files** or **Browse folders**.
- **Installed apps**: type a part of an app's name and press it. This is the easiest way for an app on this computer.
- **Paste a link**, to a file or to a public GitHub project such as `https://github.com/owner/repo`. A project's link gets its source code. Basira first asks the site for the size. Nothing is downloaded until you press Download.
- **Type a name**: looks in winget, npm, PyPI, crates.io, NuGet or GitHub. For a GitHub project you can pick its source code or a finished version. Again, you see the size first. GitHub can't tell the size of source code beforehand, so Basira shows how large the project is with its whole history, and asks for a second yes.

If an app isn't in that list, add its **folder**, not its shortcut. Many apps are in
`C:\Program Files` or `C:\Users\<you>\AppData\Local\Programs`.

## What Basira can study

| Kind | What to add | What you get |
|---|---|---|
| Installed Windows app | Pick it under Installed apps, or add its folder | The most: programs, libraries, features and texts |
| Source code, yours or open source | The project's folder, its ZIP, or its GitHub link | Languages, licence, libraries, where it starts, what each main file does, web addresses, database tables and options |
| Browser extension | Its folder, `.crx` or `.xpi` | Its name, permissions, code and features |
| Android app | `.apk`, `.apks`, `.xapk` or `.aab` | Permissions, screens, services and libraries |
| Setup file | `.exe` made with Inno Setup or NSIS, a setup program with a ZIP archive inside, or `.msi` | The app inside. A folder that holds only a setup file works too. `.msi` and a few NSIS files need 7-Zip. For an `.msi`, files get the names and folders they have after the setup. For other setup files, install the app and add its folder |
| Windows package | `.msix` or `.appx` | The app inside |
| Linux app | `.deb`, `.rpm` or `.AppImage` | The app inside. The last two need 7-Zip |
| Mac or iPhone app | `.dmg`, `.pkg` or `.ipa` | The app inside: its name, language, bundled libraries and features, with fewer details than for Windows. The first two need 7-Zip |
| Code package | `.whl`, `.crate`, `.gem`, `.tgz`, `.nupkg` or `.vsix` | Its code and libraries |
| Archive | `.zip`, `.tar.gz`, `.7z`, `.rar` and others | Whatever is inside |

Basira unpacks into a temporary folder, reads it there and deletes it. It never
runs anything. The Folder map is for folders, so for a ZIP or package look at the
Blueprint tab.

In a project, Basira leaves out what tools made or downloaded, such as
`node_modules`, `target` and `dist`, and says so. It reads the code as text and
doesn't build it.

Each thing you add is a **case** in the list on the left. The colour and the
number show how much it deserves a closer look. Click × to remove a case. Your
original stays where it is.

**Scan again** repeats the scan. **Deep scan** also runs the slow tools (REA with
Ghidra, FLOSS, Kuna) and can take many minutes.

## Tabs for a file

| Tab | What it shows | How to use it |
|---|---|---|
| Overview | The score, the reason for every point, whether Windows accepts the signature, and the fingerprints | Read this first. A low score is not proof that a file is safe |
| Made with | The compiler, packer or installer, and what the file says about itself | Look for "packed": it hides what a file does. Basira opens UPX, Petite, PyInstaller, Nuitka, Costura and .NET's one-file format by itself. Locks such as Themida and VMProtect open only while the program runs, and Basira never runs it, so it names the lock and shows what is outside it |
| Structure | The parts of the program and the Windows functions it borrows | Open "Network" or "Other programs" to see what it could do |
| Strings | Readable text inside the file | Choose "Links" or "Commands", or search |
| Rules & capabilities | YARA matches and what capa recognised, grouped by ATT&CK | Look up a technique number such as T1012 on attack.mitre.org |
| Code | The full answers of REA, Kuna and FLOSS | For experts and AI helpers |

## Tabs for a folder

| Tab | What it shows | How to use it |
|---|---|---|
| Folder map | What the app runs on, where its own logic probably is, and for source code its languages, licence and main files | Start with the files listed under "own logic" |
| Programs | Every program in the folder, highest score first | Drop a single one into Basira to study it in full |
| Code | REA's overview of the app, after a deep scan | For experts and AI helpers |

## Feature finder

Shows which features an app has, such as auto-update, a tray icon or login with
Google. Open a feature to see the clues, the file they are in, open tools to build
the same thing yourself, and how to check that yours works.

- **Seen** means there is a direct clue, such as a library or a function call.
- **Guessed** means only some text points to it. Check before you believe it.
- "No clue" doesn't prove that a feature is missing. Packed code hides it.

**Search for anything** looks for your own words in names, libraries, functions
and text. Short words such as `sync` or `tray` work best.

**Ask REA** finds where a feature is in the code. It only works for apps made of
web code, such as Electron apps, and only when REA is installed. Its first look
at an app can take several minutes. After that, each question needs seconds. You
can use the other tabs meanwhile. REA only finds parts that still have a readable
name, so "nothing" doesn't prove much.

**Make my own copy** saves the list of features as `features.toml` beside your
settings. Edit it in Notepad to add features; its first lines explain how. To go
back to Basira's own list, delete that file.

## Compare

Pick a second case. Basira shows both side by side: size, signing, score, what
they are built on, features, and which libraries they share. It suits two similar
apps, or two versions of one app.

**Save the comparison** writes `compare.md` and `compare.json`. **Ask REA to
compare** adds REA's own view.

## Report

**Save report and blueprint** asks for a folder and makes a new folder in it:

| File | What it is |
|---|---|
| `report.md` | The findings, for people |
| `report.json` | The same in full, for programs |
| `blueprint.md` | The App Blueprint: how the app is built, its libraries and licences, its parts and features, what is still unknown, and a prompt for an AI |
| `blueprint.json` | The same for programs |
| `build-steps.md` | The prompt as small messages, one for each step |

Saving the same case in the same place again replaces these files.

**Prompt for an AI** is text for an AI helper. First write in one sentence what
the app is for, in the box above it. That helps the AI more than anything Basira
finds. The app's own name is left out. It asks for a plan for your own
new app with open libraries, and tells the AI not to copy the studied app and not
to invent what is unknown. Licences marked "usually" are only the normal licence
of that library, so check them before you use it.

**Build it step by step** holds the same prompt as small messages. Copy the first one
into your AI, try what you get, and copy the next one only when it works. In
[our test](BUILD-TEST-2026-12-28.md) a small AI that worked in small steps built about
three times as many working features with Basira's prompt as with one sentence.

Passwords, keys and tokens that Basira recognises are replaced in these texts. It can't
know every kind, so look through a text before you send it to an AI on the internet.

**Ask your own AI** is off until you switch it on in Settings. It sends the text in the
box, which you can change, and never a file. Without an address for a helper of your own, the
model in Ollama on this computer answers. An AI can be wrong, so check its answer
against the other tabs.

**Send to another app** asks for the app's name and puts the report and the
blueprint in `%LOCALAPPDATA%\Basira\outbox`, in a folder with that name. The other
app must be made to look there. `docs/CONNECT.md` explains it and other ways.

## Settings

- **YARA rule folders**: more rules recognise more files. The first scan after a start is slower with many rules.
- **Internet**: the size that needs a second yes, and the keys for VirusTotal and MalwareBazaar. They get a file's SHA-256 only.
- **Ask your own AI**: the switch, the addresses and the model.
- **Outside tools**: which tools Basira found. All of them are optional.

## When something goes wrong

| You see | Do this |
|---|---|
| "your antivirus blocked it" | Leave it. Basira doesn't work around your antivirus |
| "Left out" beside capa | The file is over 10 MB. Press Deep scan if you need capa's answer. Over 25 MB it is always left out, because it needs too much time and memory |
| "Too slow" beside a tool | Raise the time limit in Settings, then scan again |
| "This folder is no longer there" | The app was moved or removed. Add its new folder |
| "Is it running?" after asking your own AI | Start Ollama or your AI helper, then ask again |
| "Basira was closed before this scan finished" | Press Scan again |
