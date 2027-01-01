# How to use Basira Studio

This guide starts from zero. You don't need to write code.

**Basira** (Arabic for "insight") tells you how an app is built, in plain words. You give it an app, a file, a folder, a setup file or a link. It reads the files and explains them. It also writes messages that help an AI build your own app of the same kind.

Three promises:

- Basira **never runs** what you give it. It only reads.
- It works **without the internet**. It downloads only when you press Download.
- It is **not an antivirus**. A low score is not proof that a file is safe.

## 1. Open it

**If somebody gave you the setup file:**

1. Open `Basira Studio_0.1.0_x64-setup.exe` with two clicks.
2. Windows may say "Windows protected your PC", because the file has no paid digital signature. If you got it from someone you trust, press **More info**, then **Run anyway**.
3. Press **Next** until **Finish**. You don't need to be an administrator.
4. Open **Basira Studio** from the Start menu.

**If you have the project's folder:** open the folder `target`, then `release`, then open `basira-studio.exe` with two clicks. If that file isn't there, build it first. The main `README.md` shows how.

To take the app away again: Windows **Settings**, **Apps**, **Installed apps**, find Basira Studio, press the three dots, then **Uninstall**.

## 2. The first screen

![The first screen of Basira Studio](pictures/01-start.png)

- **On the left** is the list of what you studied. Basira calls each one a case. The number is its score.
- **At the top** is the box where you add something.
- **In the middle** are three examples to try. They need no internet.
- **Study something new** brings you back to this screen at any time.

**Start with an example.** Press **Try with Notepad**. Basira studies the Notepad that is part of Windows. The first time can take up to a minute.

## 3. Add your own

| Button | What it does |
|---|---|
| Drop box | Drag a file or a folder with the mouse and drop it there |
| Browse files | Pick one or more files |
| Browse folders | Pick an app's folder or a project's folder |
| Installed apps | Shows the apps on this computer. The easiest way |
| Paste a link | A link to a file, or to a public GitHub project |
| Type a name | Looks in winget, npm, PyPI, crates.io, NuGet or GitHub |

![Picking an installed app](pictures/02-installed.png)

With a link or a name, Basira first shows the size. Nothing is downloaded until you press **Download**.

![Paste a link](pictures/03-link.png)

**A shortcut is not the app.** If an app isn't in the list, give Basira the app's folder, for example from `C:\Program Files`.

What you can add: Windows programs and apps, source code, ZIP and other archives, setup files (NSIS, Inno Setup, MSI), browser extensions, Android, iPhone, Mac and Linux packages, and code packages. The full list is in `docs/STUDIO_GUIDE.md`.

## 4. Read the result

At the top you see the name, the size, and the **score** from 0 to 100.

| Score | Name | What it means |
|---|---|---|
| 0 to 24 | Low risk | Basira found little that looks dangerous. That is not proof that it is safe |
| 25 to 59 | Medium risk | Some things deserve a closer look before you trust it |
| 60 to 100 | High risk | Several things are typical of dangerous files. Don't run it |

**Scan again** repeats the scan. **Deep scan** also asks the slow tools, if you have them. It can take many minutes.

### Overview

![The Overview tab](pictures/04-overview.png)

Read this first. Every point of the score has a reason in words. You also see who signed the file, and its fingerprints. A fingerprint (SHA-256) is a long number that changes when even one letter in the file changes.

### Made with

![The Made with tab](pictures/05-made-with.png)

The language, the compiler, and what the file says about itself. **Packed** means that the file is squeezed or locked, so Basira can't see much inside. Basira opens some kinds by itself: UPX, Petite, PyInstaller, Nuitka, Costura and .NET's one-file format. Some locks, such as Themida, open only while the program runs. Basira never runs it, so it tells you the name of the lock and shows what is outside it.

### Structure

![The Structure tab](pictures/06-structure.png)

The parts of the program, and the Windows functions it borrows, in groups such as Network and Files. A group says what a program **could** do, not what it does.

### Strings

![The Strings tab](pictures/07-strings.png)

Readable text inside the file: links, commands, paths. Type a word to search.

### Rules & capabilities

What the tool capa and the YARA rules recognised. Without them this tab says so, and the rest still works.

### Code

The full answers of the outside tools. It is meant for experts and AI helpers.

### For a folder: Folder map and Programs

![The Folder map of a project](pictures/08-folder.png)

A folder has other tabs. **Folder map** shows what the app is built on and where its own logic is. **Programs** lists every program inside, highest score first.

## 5. Find features

![The Feature finder](pictures/09-features.png)

The **Feature finder** says which features an app has, such as a tray icon or auto-update.

- **Seen**: there is a direct clue.
- **Guessed**: only some text points to it. Check it before you believe it.
- **No clue** doesn't prove that the feature is missing.

Open a feature to see the clue, ways to build it yourself, and how to check yours. **Search for anything** looks for your own word inside the app. **Ask REA** works only if you have the tool REA and the app is made of web code.

## 6. Compare two apps

![Two versions side by side](pictures/10-compare.png)

Open the **Compare** tab and pick a second case. You see both side by side: size, features, libraries. Try it with **Try a comparison** on the first screen.

## 7. Build your own app with an AI

This is what Basira is best at.

![The Report tab](pictures/11-report.png)

1. Open the **Report** tab.
2. Write one sentence about what the app is for, in the box **What is this app for?** This helps the AI more than anything else.
3. Go down to **Build it step by step**.
4. Press **Copy** beside step 1. Paste it into your AI, such as Claude or ChatGPT.
5. Try what it gives you. Only when it works, copy the next step.

![The messages for each step](pictures/12-steps.png)

**One step at a time.** In our test a small AI worked in small steps. With Basira's prompt it built about three times as many working features as with one sentence. Everything at once made it worse.

**Save report and blueprint** saves all of it as files: `report.md`, `blueprint.md` and `build-steps.md` for you, and the `.json` files for other programs.

Passwords and keys that Basira recognises are hidden in these texts. It can't know every kind, so look through a text before you send it to an AI on the internet.

## 8. Settings

![The Settings page](pictures/13-settings.png)

| Part | What it is for |
|---|---|
| Look | Light, dark, or like Windows |
| Scans | Always scan deep, and how long to wait for a tool |
| YARA rule folders | Your own folders with rules |
| Internet | The size that needs a second yes, and keys for VirusTotal and MalwareBazaar. They get a file's fingerprint only, never the file |
| Ask your own AI | Off at first. Uses Ollama on your computer, or the address of your own helper |
| Outside tools | Which tools Basira found. All of them are optional |

## 9. When something goes wrong

![A message about a problem](pictures/14-problem.png)

| You see | Do this |
|---|---|
| "your antivirus blocked it" | Leave it. Basira doesn't work around your antivirus |
| "This folder is no longer there" | The app was moved or removed. Add its new folder |
| "Not installed" beside a tool | That's fine. Basira works without it |
| "Too slow" beside a tool | In Settings, raise the time limit, then press Scan again |
| "Left out" beside capa | The file is very large. Press Deep scan if you need capa |
| "Basira was closed before this scan finished" | Press Scan again |
| "Is it running?" after asking your own AI | Start Ollama, then ask again |
| The report knows little about an app | It may be packed, or only a window for a website. Basira says so when it can tell |
| The app doesn't open | Windows needs the WebView2 part, which Windows 11 already has. On Windows 10, install "WebView2 Runtime" from Microsoft |

## 10. Without the window

Basira also has a command, for example:

```powershell
.\target\release\basira.exe scan C:\Windows\System32\notepad.exe --fast
```

The main `README.md` shows all commands, and `docs/CONNECT.md` shows how other apps and AI helpers can use Basira.
