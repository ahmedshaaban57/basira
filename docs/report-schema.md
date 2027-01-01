# Basira report, layout `basira.report/1`

One JSON object per file. A field that does not apply is `null`. Lists may be
empty. Sizes and offsets are in bytes. New fields may be added under the same
version; a changed or removed field gets a new version number.

## Top level

| Field | Type | Meaning |
|---|---|---|
| `schema_version` | text | Always `basira.report/1` for this layout |
| `basira_version` | text | The Basira version that made the report |
| `file` | object | Name and size, see below |
| `identity` | object | What kind of file it is |
| `hashes` | object | Fingerprints of the file |
| `structure` | object or null | Insides of a Windows, Linux or macOS program |
| `strings` | object | Readable text found in the file |
| `yara` | object | YARA-X rule results |
| `apk` | object or null | Android app details |
| `tools` | list | Answers from outside tools, see below. Empty when none were asked |
| `score` | object | Risk score with reasons |
| `signature` | object or null | Who signed the file and whether Windows accepts it, see below. Null when signing doesn't apply or wasn't checked |
| `notes` | list of text | Useful facts that add no points, for example that a program looks damaged |
| `elapsed_ms` | number | How long the analysis took, in milliseconds |

## `file`

| Field | Type | Meaning |
|---|---|---|
| `name` | text | File name |
| `path` | text or null | Full path. Null when the bytes came from memory |
| `size` | number | Real size of the file |
| `analyzed_bytes` | number | How much was studied (limit: `max_bytes`, 512 MB by default) |
| `truncated` | true/false | True when the file is bigger than that limit |
| `entropy` | number | 0 to 8. Near 8 means compressed or encrypted data |

## `identity`

| Field | Type | Meaning |
|---|---|---|
| `format` | text | `pe32`, `pe32_plus`, `elf`, `mach_o`, `dex`, `apk`, `zip`, `msi`, `script`, `text` or `other` |
| `description` | text | The same in plain English |
| `magic` | text | The first 16 bytes, in hex |
| `mime` | text or null | Media type, when known |
| `arch` | text or null | Processor: `x86`, `x64`, `arm64` and so on |
| `is_dotnet` | true/false | A .NET program |
| `is_electron` | true/false | Built with Electron |
| `is_pyinstaller` | true/false | A Python program packed with PyInstaller |
| `installer` | text or null | `NSIS`, `Inno Setup`, `MSI`, or `ZIP archive inside` for a setup program that holds the app as a ZIP archive |
| `opened` | text, or missing | `UPX` when the program was made smaller with it and Basira could undo that. Texts, libraries and imports are then the real ones. `Petite` in the same way. `Nuitka` for a Python app in one file, and `Costura` when a .NET program keeps its libraries inside itself, when Basira could open them |
| `locked` | text, or missing | The tool that locked the code when Basira can't undo it by reading, such as `Themida`, `VMProtect` or `ConfuserEx`. Only what is outside the lock is in the report then |
| `built_with` | list of text | Languages and frameworks whose marks are inside, such as `Go`, `Rust`, `Tauri` or `Qt` |

## `signature`

Windows answers this itself, from the file and from its own catalogs. Basira
asks it to stay offline, so a certificate that was withdrawn very recently can
still look valid.

| Field | Type | Meaning |
|---|---|---|
| `trust` | text | `valid`, `changed` (the file was changed after signing), `withdrawn`, `untrusted` (Windows doesn't know who vouches for it) or `missing` |
| `signer` | text or null | The name in the certificate |
| `from_catalog` | true/false | True when the signature is in a Windows catalog and not in the file |

## `hashes`

| Field | Type | Meaning |
|---|---|---|
| `md5`, `sha1`, `sha256` | text | Exact fingerprints, always of the whole file |
| `tlsh` | text or null | "Similar file" fingerprint of the studied part. Null for very small or very uniform files |

## `structure`

| Field | Type | Meaning |
|---|---|---|
| `kind` | text | `pe32`, `pe32+`, `elf` or `mach-o` |
| `arch` | text or null | Processor |
| `is_library` | true/false | A DLL or shared library, not a program |
| `entry_point` | number | Address where the program starts |
| `image_base` | number or null | Preferred load address (Windows files) |
| `timestamp` | number or null | Raw build-time field (Windows files), in seconds since 1970 |
| `timestamp_utc` | text or null | The same as a date. Many modern build tools store a random value here |
| `sections` | list | See below |
| `libraries` | list of text | Libraries the program loads, also the ones it loads only when it needs them (delay-loaded) |
| `imports.total` | number | Exact number of imported functions |
| `imports.groups` | object | Functions by purpose: `network`, `file`, `registry`, `process_injection`, `crypto`, `anti_debug`, `other`. At most 1,000 names per group |
| `exports.total` | number | Exact number of exported functions |
| `interface` | text or null | `window` or `terminal`: how a Windows program starts |
| `exports.names` | list of text | At most 1,000 names |
| `resources.total` | number | Number of built-in resources (Windows files) |
| `resources.by_type` | object | Count per type, such as `icon` or `manifest` |
| `version_info` | object | Product name, company and similar text the file gives about itself. Not proof of who made it |
| `overlay` | object or null | Extra data after the program: `offset`, `size`, `entropy`. A signature is not counted |
| `authenticode` | true/false/null | Whether a Windows signature is inside the file. `signature` says whether it is valid. Windows's own files are often signed in a separate catalog and show `false` |
| `is_dotnet` | true/false | A .NET program |
| `warnings` | list of text | Parts that could not be read |

The `process_injection` group holds every function that starts or controls other
programs. Being listed there is normal for many programs.

Each entry in `sections` has `name`, `virtual_address`, `virtual_size`,
`file_offset`, `file_size`, `entropy` (0 to 8) and `permissions` (such as `r-x`:
read, write, execute, with `-` for "no").

## `strings`

| Field | Type | Meaning |
|---|---|---|
| `found` | number | All readable strings, repeats included |
| `capped` | true/false | True when some were left out (limit: 20,000 by default) |
| `counts` | object | Kept strings per kind |
| `items` | list | The strings, most interesting first, without repeats |

Each entry in `items` has:

| Field | Type | Meaning |
|---|---|---|
| `offset` | number | Where it is in the file |
| `encoding` | text | `ascii` or `utf16le` |
| `kind` | text | `command`, `url`, `ip`, `email`, `registry_key`, `domain`, `crypto_word`, `file_path` or `other` |
| `length` | number | Full length in characters |
| `text` | text | The string, cut to 1,024 characters |

## `yara`

| Field | Type | Meaning |
|---|---|---|
| `status` | text | `ok`, `no_rules`, `timeout` or `failed` |
| `error` | text or null | What went wrong |
| `rules_loaded` | number | Rules that compiled |
| `skipped` | list | Rules that did not compile: `file` and `error`. Other rules in the same file still run |
| `matches` | list | See below |

Each entry in `matches` has `rule`, `file` (the rule file, relative to its
folder), `tags`, `meta` (the rule author's notes) and `hits`. Each hit has
`pattern`, `offset` and `length`, with at most 10 hits per pattern.

Rule files that use `include` are listed under `skipped`, because Basira already
loads every rule file in the folder by itself.

## `apk`

| Field | Type | Meaning |
|---|---|---|
| `package` | text or null | The app's id, such as `com.example.app` |
| `version_name`, `version_code` | text or null | Version shown to people, and the internal number. `@0x...` means the text is kept elsewhere in the app |
| `min_sdk`, `target_sdk` | text or null | Android versions it supports and aims for |
| `permissions` | list of text | What it asks to do |
| `activities`, `services`, `receivers`, `providers` | list of text | Its screens and background parts |
| `dex_count` | number | Number of `classes*.dex` code files |
| `native_libs` | list of text | Files under `lib/` |
| `warnings` | list of text | Parts that could not be read |

## `tools`

One entry for each outside tool that suits the file. A tool that doesn't read
this kind of file is left out. Slow tools only appear in deep mode. Only capa's
answer can change the risk score, by at most 25 points.

| Field | Type | Meaning |
|---|---|---|
| `tool` | text | `die`, `capa`, `rea`, `7zip` (setup files only), and in deep mode `rea_analyze`, `rea_managed` (.NET only), `floss`, `kuna` |
| `status` | text | `ok`, `not_installed`, `timeout`, `failed` or `skipped` (capa in a normal scan of a file over 10 MB, and always over 25 MB) |
| `program` | text or null | The program that ran |
| `version` | text or null | Its version, when known |
| `message` | text | One plain sentence: a short summary, or what went wrong |
| `data` | object or null | The answer, see below |
| `stderr_tail` | text | The last 4 KB of the tool's own error output |
| `elapsed_ms` | number | How long it took |

What `data` holds:

- `die`: `items`, each with `kind`, `name`, `version`, `info`, `text`, `file_type` and `guess` (true when Detect It Easy itself marks it as a guess).
- `capa`: `engine` (`capa`, `capa-x` or `capa-rs`), `library_signatures` (false when it ran without them) and `capabilities` with `name`, `namespace`, `attack`, `mbc` and `places`. capa-rs doesn't link techniques to single capabilities, so its `attack` and `mbc` lists sit next to `capabilities`.
- `rea`, `rea_analyze`: REA's own JSON, unchanged. When REA refuses a file, its explanation is kept here too.
- `7zip`: `total` and `files`, the names inside a setup file made with NSIS or MSI. Basira opens setup files made with Inno Setup and most made with NSIS itself, and only in `blueprint`. `scan` unpacks nothing; `blueprint` does, into a temporary folder.
- `rea_managed`: `framework`, `references`, `resources`, `screens` and `types` of a .NET program.
- `floss`: `stack_strings`, `tight_strings` and `decoded_strings`, as FLOSS wrote them.
- `kuna`: `mode`, `file_size`, `functions` (`name`, `address`, `size`) and `entry_point` with the decompiled `code`.

## `score`

| Field | Type | Meaning |
|---|---|---|
| `value` | number | 0 to 100: the points below added up, at most 100 |
| `level` | text | `low` (0 to 24), `medium` (25 to 59) or `high` (60 and up) |
| `reasons` | list | Each has `id`, `points` and `text` (one plain-English sentence), highest points first |

The score says how much a file deserves a closer look. It is not a verdict: a
low score does not prove a file is safe, and a high one does not prove it is bad.

Three rules keep ordinary programs low:

- When Windows confirms the signature, reasons about what a program *can* do
  count for a third. YARA matches and tricks such as a false file type still
  count in full.
- Dangerous commands in the text add at most 45 points without another sign,
  because security tools contain the same words.
- A search pattern that looks for a dangerous command is not counted.

| Reason `id` | Points |
|---|---|
| `eicar` | 100 |
| `yara_match` | 5 when the rules only describe the file. Otherwise up to 50, based on what the rule says about itself, plus 5 for each further serious match, up to 15 |
| `capa_abilities` | Up to 25, for dangerous groups that capa found |
| `deletes_backups`, `disguised_type`, `withdrawn_signature` | 35 |
| `changed_after_signing`, `weakens_security` | 30 |
| `code_injection` | 25, or 10 for Electron and Chromium |
| `double_extension`, `encoded_powershell` | 25 |
| `packed_code` | 20 |
| `download_command`, `sms_access` | 15 |
| `autostart_command`, `bare_ip_link`, `few_imports`, `installs_apps`, `packer_name`, `writable_code` | 10 |
| `draws_over_apps`, `keyboard_watching`, `untrusted_signature` | 8 |
| `anti_debug`, `contacts_access`, `watches_user` | 5 |
| `no_signature` | 3 |

# Folder report

Basira Studio makes this for a folder. `schema_version` is `basira.folder/1`. Paths are relative to the folder and use `/`.

| Field | Meaning |
|---|---|
| `path`, `name` | The folder |
| `files`, `bytes` | How many files Basira listed (20,000 at most) and their total size |
| `runtimes` | What the app runs on, each with `name` and `why` |
| `kinds` | Files by kind, each with `name`, `files` and `bytes`, largest first |
| `programs` | Every program that was studied, highest score first |
| `logic` | Up to 3 files that probably hold the app's own logic, each with `points` and `reasons` |
| `project` | What the source code says, or `null` when the folder is no project. See below |
| `card` | How the app introduces itself to the system: `name`, `about` and `place`, or `null` |
| `tools` | REA's answers about the whole app and its main .NET program, only in deep mode. Same layout as in a file report |
| `notes` | Sentences about what was skipped, such as links, online-only files or limits |
| `elapsed_ms` | How long it took |

Each entry in `programs` has `path`, `size`, `description`, `sha256`, `score`, `level`, `reason` (the sentence behind most of the score), `packed`, `signed` (`null` when signing doesn't apply), `company`, `product`, `version`, `is_dotnet`, `is_pyinstaller`, `about` (what its maker wrote about it), `built_with`, `interface` and `trusted` (whether Windows accepts its signature).

`project` has these fields:

| Field | Meaning |
|---|---|
| `name`, `about`, `license` | What its makers call it, say about it, and allow. `null` when they don't say. `about` is a pair: the sentence and the file |
| `languages` | Each with `name`, `files` and `lines` (without empty ones), the most used first |
| `manifests` | Files that say how it is built, such as `Cargo.toml` |
| `starts` | Where it starts, each with `path` and `why` |
| `commands` | How its makers build, start and test it, each with `text` and `place` |
| `test_files` | How many files hold tests |
| `outline` | Its main files, the most important first, each with `path`, `lines`, `about` (its first comment) and `names` (what it defines) |

# App Blueprint

`blueprint.json`, with `schema_version` `basira.blueprint/2`. `blueprint.md` says the same in words and ends with a prompt for an AI.

| Field | Meaning |
|---|---|
| `basira_version` | The Basira version that made it |
| `facts` | `name`, `description`, `size`, `files`, `signing`, `score`, `level`, `reasons`, `sha256`, `interface` and `names` (left out of the prompt) |
| `about` | Where the app says in its own words what it is |
| `website` | The website that the app's window shows, when it is little more than that. Otherwise empty |
| `topics` | Words it uses far more often than ordinary programs do, each with `word` and `count` |
| `texts` | Some of its own texts, chosen because they hold those words |
| `orders` | What its buttons, menus or options say, found where many such texts stand together |
| `stack` | What the app is built on, each with `name` and `why` |
| `libraries` | Each with `name`, `version`, `license`, `kind` and `place`. Kind "Part of Windows" marks Windows's own DLLs |
| `project` | As in a folder report, for source code |
| `parts` | `screens`, `services`, `tasks`, `files`, `registry`, `endpoints`, `formats`, `programs`, `routes` (web addresses it answers), `tables` (in its database), `variables` (settings from the environment), `options` (for its command line, with their meaning when it is known), `commands` (what can be typed after its name), `functions` (of a small language that it understands, such as `map(f)`), `names` (telling file and folder names), `modules` (what its makers call the parts of its own code, for Go, Rust and Flutter programs), `windows` and `menus` (what is on them). Each entry has `name`, `place` and `certainty` |
| `features` | Each with `id`, `name`, `about`, `build` (open tools to make your own), `check` (how to see that yours works), `certainty` and `evidence` (`kind`, `what`, `place`, `strong`) |
| `unknowns` | Sentences about what Basira could not see, such as packed parts or missing tools |

`basira.exe mcp` and Basira Studio also give the prompt as small messages, the same as `build-steps.md`. Each has a `title` and a `text`.

`certainty` is `seen` (a direct clue) or `guessed` (only some text points to it).

# Comparison

`compare.json`, with `schema_version` `basira.compare/1`.

| Field | Meaning |
|---|---|
| `a`, `b` | The `facts` of both, as in a blueprint |
| `stack` | Names in `both`, `only_a` and `only_b` |
| `libraries` | The same three lists. Each entry has `name` and the versions `a` and `b` |
| `features` | Each with `id`, `name`, and in `a` and `b` its certainty, or `null` without a clue |

# Answers for other apps

`basira blueprint --json` and the Node and Python `blueprint` give the blueprint above with one more field, `prompt`: the text for an AI. When a command with `--json` fails, the answer is `{"error": "a sentence"}` and the exit code is 1. See `CONNECT.md`.

# Outbox

"Send to another app" writes `%LOCALAPPDATA%\Basira\outbox\<name>\<id>.json`, with `schema_version` `basira.outbox/1`, `created` (seconds since 1970), `source` (where the file or folder came from), `report` (the full `basira.report/1`, or the folder's report) and `blueprint`. The id of a file is its SHA-256.
