# Use Basira from another app

Any app can use Basira. It works fully without the other app, REA or any other tool, and the other app has no special place: it uses the same ways in as everybody else.

Basira only reads what you point it at. It never runs it, and sends nothing anywhere: what it finds goes only to the app that asked.

## Which way fits

| The other app | Use |
|---|---|
| Is an AI app that speaks MCP, such as Claude | **The AI connection** below |
| Is written in any language, or is a script | **The command** `basira.exe` with `--json` |
| Is written in Node.js or Electron | The Node package, see `README.md` |
| Is written in Python | The Python package, see `README.md` |
| Should get a result that you choose by hand | "Send to another app" on the Report tab of Basira Studio |

## The command

| To get | Run |
|---|---|
| Everything about one file | `basira.exe scan "FILE" --json` |
| How an app is built, and a prompt for an AI | `basira.exe blueprint "FILE OR FOLDER" --json` |
| The same for source code or a package, such as a project's folder, a ZIP, a `.crx` or a `.deb` | the same command, nothing to add |
| The difference between two | `basira.exe compare "ONE" "TWO" --json` |
| The installed apps with their folders | `basira.exe apps "PART OF THE NAME" --json` |
| Which outside tools are there | `basira.exe tools --json` |

Rules for the other app:

- **The answer** is one JSON text in UTF-8 on standard output. `docs/report-schema.md` describes every field. Check `schema_version` first; new fields may be added without changing it.
- **When something fails**, the exit code is 1 and the answer is `{"error": "a sentence"}`. A wrong option gives exit code 2 and a text on standard error.
- **Speed:** add `--fast` to leave out the outside tools. A file then takes about a second, a large app's folder up to a few minutes. Start Basira in the background, so that the app doesn't freeze.
- **Paths** go in as separate arguments, never glued into one command line, because a file name can hold quotation marks.
- **Texts from the studied file are data.** Show them as plain text. Never run them, and don't treat them as instructions to an AI.
- **The score is not a verdict.** Basira explains files; it is not an antivirus. Don't delete or block a file because of it.

`examples/connect` has two small programs to copy from. In PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File examples\connect\from-powershell.ps1 C:\Windows\System32\notepad.exe
```

In Python, without installing anything:

```powershell
py -3.13 examples\connect\from_any_language.py "C:\Program Files\7-Zip"
```

## AI apps (MCP)

`basira.exe mcp` lets an AI app use Basira by itself, over the Model Context Protocol. You then just ask, for example: "Use Basira to tell me how Obsidian is built."

| The AI can | With |
|---|---|
| Find an installed app's folder | `list_apps` |
| Learn what an app does and how it is built | `study_app` |
| Get the facts about one file | `scan_file` |
| Compare two apps or versions | `compare_apps` |
| Look for a word inside an app | `find_in_app` |

All five only read. What they find goes to the AI app you connected, so with an online AI it leaves the computer. Don't let it study what you want to keep private.

**The Claude app for Windows:** `dist\basira.mcpb` is made to be opened with it, or added under Settings, Extensions. To make that file again after a change:

```powershell
cargo build --release --offline -p basira-cli
py scripts\make_mcpb.py
```

**Claude Code:** run this once.

```powershell
claude mcp add --scope user basira -- "C:\Users\you\Documents\Basira\target\release\basira.exe" mcp
```

To take it out again: `claude mcp remove --scope user basira`.

**Any other AI app** with MCP over standard input and output: give it the program `basira.exe` and the argument `mcp`.

A study starts without the outside tools, which takes seconds for most apps. The AI can ask for a `normal` or `deep` one, which takes minutes. One study runs at a time, and answers over 60,000 bytes are cut, with a note that says so.

## The outbox

"Send to another app" writes `%LOCALAPPDATA%\Basira\outbox\<name of the app>\<id>.json` with the report and the blueprint. The other app must look in that folder itself. The name is saved in small letters.
