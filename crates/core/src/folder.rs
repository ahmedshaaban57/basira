//! The Folder map: what an installed app's folder is made of. Read-only.

use crate::project::{self, Project};
use crate::report::{Level, Report};
use crate::tools::ToolReport;
use crate::{Error, Options, Result, analyze_file};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

pub const SCHEMA_VERSION: &str = "basira.folder/1";

#[derive(Debug, Clone)]
pub struct Limits {
    /// Most files to list.
    pub max_files: usize,
    /// Most bytes to read from programs, all together.
    pub max_bytes: u64,
    /// Most bytes to study in one program.
    pub max_file_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_files: 20_000,
            max_bytes: 2 * 1024 * 1024 * 1024,
            max_file_bytes: 512 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FolderReport {
    pub schema_version: String,
    pub basira_version: String,
    pub path: String,
    pub name: String,
    pub files: usize,
    pub bytes: u64,
    /// What the app runs on, such as Electron or .NET, with the reason.
    pub runtimes: Vec<Runtime>,
    /// Files by kind, largest first.
    pub kinds: Vec<Kind>,
    /// Programs and libraries that were studied, highest score first.
    pub programs: Vec<Program>,
    /// The files that most likely hold the app's own logic, best first.
    pub logic: Vec<Logic>,
    /// What its source code says, when the folder holds a project.
    #[serde(default)]
    pub project: Option<Project>,
    /// What the app calls itself in the file that introduces it to the system.
    #[serde(default)]
    pub card: Option<Card>,
    #[serde(default)]
    pub tools: Vec<ToolReport>,
    pub notes: Vec<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub name: String,
    pub about: String,
    pub place: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runtime {
    pub name: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kind {
    pub name: String,
    pub files: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    /// Relative to the folder, with `/`.
    pub path: String,
    pub size: u64,
    pub description: String,
    pub sha256: String,
    pub score: u32,
    pub level: Level,
    /// The sentence behind most of the score.
    pub reason: Option<String>,
    pub packed: bool,
    /// The tool that locked its code, when Basira can't undo it.
    #[serde(default)]
    pub locked: Option<String>,
    /// `None` when signing doesn't apply to this kind of file.
    pub signed: Option<bool>,
    pub company: Option<String>,
    pub product: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    /// What its maker wrote about it, such as "A Bittorrent Client".
    #[serde(default)]
    pub about: Option<String>,
    #[serde(default)]
    pub built_with: Vec<String>,
    /// `window` or `terminal`.
    #[serde(default)]
    pub interface: Option<String>,
    /// Whether Windows accepts its signature. `None` when that wasn't checked.
    #[serde(default)]
    pub trusted: Option<bool>,
    pub is_dotnet: bool,
    pub is_pyinstaller: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Logic {
    pub path: String,
    pub points: u32,
    pub reasons: Vec<String>,
}

pub(crate) struct Entry {
    pub path: PathBuf,
    pub relative: String,
    pub size: u64,
    /// Only a placeholder; reading it would download it (OneDrive and others).
    pub online_only: bool,
}

/// Studies a folder. `on_progress` gets programs done and programs in total.
pub fn scan_folder(
    folder: &Path,
    options: &Options,
    limits: &Limits,
    on_progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<FolderReport> {
    let started = Instant::now();
    let read_error = |source| Error::Read {
        path: folder.to_owned(),
        source,
    };
    let folder = &std::path::absolute(folder).map_err(read_error)?;
    std::fs::read_dir(folder).map_err(read_error)?;
    let name = folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let mut notes = Vec::new();
    let files = walk(folder, limits, &mut notes);
    let programs = study(&files, options, limits, on_progress, &mut notes);
    let project = project::read_project(&files);
    let card = card(&files);
    let mut runtimes = runtimes(&files, &programs);
    if let Some(project) = &project {
        // Programs in a project are tools or finished copies, so its code decides.
        runtimes.retain(|r| !r.name.starts_with("Native program"));
        for (name, why) in project::stack(project, &files) {
            if !runtimes.iter().any(|r| r.name == name) {
                runtimes.push(Runtime { name, why });
            }
        }
    }
    let mut logic = logic(&name, &files, &programs, &runtimes);
    if let Some(project) = &project {
        logic = project
            .starts
            .iter()
            .take(3)
            .map(|s| Logic {
                path: s.path.clone(),
                points: 100,
                reasons: vec![s.why.clone()],
            })
            .collect();
    }
    Ok(FolderReport {
        schema_version: SCHEMA_VERSION.to_owned(),
        basira_version: crate::version().to_owned(),
        path: folder.display().to_string(),
        name,
        files: files.len(),
        bytes: files.iter().map(|f| f.size).sum(),
        kinds: kinds(&files),
        runtimes,
        programs,
        logic,
        project,
        card,
        tools: Vec::new(),
        notes,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(windows)]
fn attributes(meta: &std::fs::Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(meta)
}
#[cfg(not(windows))]
fn attributes(_: &std::fs::Metadata) -> u32 {
    0
}

/// Only a placeholder on this computer. Reading it would download it.
pub fn is_online_only(meta: &std::fs::Metadata) -> bool {
    // Offline, recall on open, recall on data access.
    attributes(meta) & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

/// What a person did with an app, such as visited websites and cookies. It says
/// nothing about how the app is made, and it must never reach a report.
fn is_private(folder: &Path) -> bool {
    // Chromium's and Firefox's profiles.
    folder.join("Local State").is_file()
        || folder.join("cookies.sqlite").is_file()
        || folder.join("places.sqlite").is_file()
        || folder
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("User Data"))
}

/// The app's own package among those of others, such as `gems/tool-1.2/`.
pub(crate) fn own_package<'a>(
    paths: impl Iterator<Item = &'a str>,
    names: &[String],
) -> Option<String> {
    let letters = |t: &str| -> String {
        let t = t.to_ascii_lowercase();
        t.chars().filter(char::is_ascii_alphanumeric).collect()
    };
    let names: Vec<String> = names
        .iter()
        .map(|n| letters(n))
        .filter(|n| n.len() > 2)
        .collect();
    for path in paths {
        let lower = path.to_ascii_lowercase();
        for shelf in ["gems/gems/", "/site-packages/"] {
            let Some(at) = lower.find(shelf) else {
                continue;
            };
            let start = at + shelf.len();
            let Some(end) = lower[start..].find('/') else {
                continue;
            };
            let package = &lower[start..start + end];
            let name = match package.rsplit_once('-') {
                Some((name, version)) if version.starts_with(|c: char| c.is_ascii_digit()) => name,
                _ => package,
            };
            if !package.ends_with(".dist-info") && names.contains(&letters(name)) {
                return Some(lower[..start + end + 1].to_owned());
            }
        }
    }
    None
}

pub(crate) fn walk(folder: &Path, limits: &Limits, notes: &mut Vec<String>) -> Vec<Entry> {
    let mut files = Vec::new();
    let (mut links, mut unreadable, mut online) = (0, 0, 0);
    let mut private = 0;
    let mut made: Vec<String> = Vec::new();
    for entry in walkdir::WalkDir::new(folder)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            let skip = e.depth() > 0 && e.file_type().is_dir() && is_private(e.path());
            private += usize::from(skip);
            if e.depth() > 0 && e.file_type().is_dir() && project::is_made_folder(e.path()) {
                let name = e.file_name().to_string_lossy().into_owned();
                if name != ".git" && !made.contains(&name) {
                    made.push(name);
                }
                return false;
            }
            !skip
        })
    {
        let Ok(entry) = entry else {
            unreadable += 1;
            continue;
        };
        if entry.depth() == 0 || entry.file_type().is_dir() {
            continue;
        }
        // Junctions count as links too, so the walk never leaves the folder.
        if !entry.file_type().is_file() {
            links += 1;
            continue;
        }
        if files.len() == limits.max_files {
            notes.push(format!(
                "The folder has more than {} files. Basira stopped there, so this map is not complete.",
                limits.max_files
            ));
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            unreadable += 1;
            continue;
        };
        let online_only = is_online_only(&meta);
        online += usize::from(online_only);
        let relative = entry.path().strip_prefix(folder).unwrap_or(entry.path());
        files.push(Entry {
            relative: relative.to_string_lossy().replace('\\', "/"),
            path: entry.path().to_owned(),
            size: meta.len(),
            online_only,
        });
    }
    if private > 0 {
        notes.push(format!(
            "Basira left out {private} folder(s) with personal data, such as a browser's history and cookies."
        ));
    }
    if !made.is_empty() {
        notes.push(format!(
            "Basira left out what tools made or downloaded for this project: {}.",
            made.join(", ")
        ));
    }
    if links > 0 {
        notes.push(format!(
            "Basira skipped {links} link(s) that point somewhere else."
        ));
    }
    if unreadable > 0 {
        notes.push(format!(
            "Windows didn't let Basira read {unreadable} item(s)."
        ));
    }
    if online > 0 {
        notes.push(format!(
            "{online} file(s) are only online. Basira listed them but didn't open them, because that would download them."
        ));
    }
    files
}

/// A browser extension names the version of its own rules.
pub(crate) fn is_extension(file: &Entry) -> bool {
    !file.online_only
        && file.size < 1024 * 1024
        && file_name(&file.relative) == "manifest.json"
        && file.relative.matches('/').count() <= 1
        && std::fs::read_to_string(&file.path).is_ok_and(|t| t.contains("\"manifest_version\""))
}

/// Reads how a browser extension, a Windows app package or a Linux app
/// introduces itself.
fn card(files: &[Entry]) -> Option<Card> {
    let read = |f: &Entry| {
        let small = !f.online_only && f.size < 1024 * 1024;
        small.then(|| std::fs::read(&f.path).ok()).flatten()
    };
    let read = |f: &Entry| read(f).map(|d| String::from_utf8_lossy(&d).into_owned());
    let made = |name: Option<String>, about: Option<String>, f: &Entry| {
        let clean = |t: Option<String>| {
            let t = t.unwrap_or_default().trim().to_owned();
            // A pointer to a text that is kept somewhere else.
            let points = t.starts_with("ms-resource:") || t.starts_with("__MSG_");
            if points { String::new() } else { t }
        };
        let (name, about) = (clean(name), clean(about));
        let place = f.relative.clone();
        (!name.is_empty() || !about.is_empty()).then_some(Card { name, about, place })
    };
    if let Some(file) = files.iter().find(|f| is_extension(f)) {
        let manifest: serde_json::Value = serde_json::from_str(&read(file)?).ok()?;
        let folder = file.relative.strip_suffix("manifest.json")?;
        let language = manifest["default_locale"].as_str().unwrap_or("en");
        let texts = format!("{folder}_locales/{language}/messages.json");
        let texts = files.iter().find(|f| f.relative == texts).and_then(read);
        let texts = texts.and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        let get = |key: &str| {
            let value = manifest[key].as_str()?;
            let Some(id) = value
                .strip_prefix("__MSG_")
                .and_then(|v| v.strip_suffix("__"))
            else {
                return Some(value.to_owned());
            };
            let texts = texts.as_ref()?.as_object()?;
            let text = texts.iter().find(|(k, _)| k.eq_ignore_ascii_case(id))?.1;
            Some(text["message"].as_str()?.to_owned())
        };
        return made(get("name"), get("description"), file);
    }
    let first = |end: &str| {
        let fits = files.iter().filter(|f| f.relative.ends_with(end));
        fits.min_by_key(|f| (f.relative.matches('/').count(), &f.relative))
    };
    if let Some(file) = first("AppxManifest.xml") {
        let text = read(file)?;
        let get = |tag: &str| {
            let start = text.find(&format!("<{tag}>"))? + tag.len() + 2;
            let end = text[start..].find('<')?;
            let text = text[start..start + end].replace("&apos;", "'");
            Some(text.replace("&quot;", "\"").replace("&amp;", "&"))
        };
        return made(get("DisplayName"), get("Description"), file);
    }
    if let Some((file, info)) = apple_info(files) {
        let get = |key: &str| Some(info.get(key)?.as_string()?.to_owned());
        // What it tells people when it asks for something, such as the camera.
        let mut asks: Vec<&str> = info
            .iter()
            .filter(|(key, _)| key.ends_with("UsageDescription"))
            .filter_map(|(_, value)| value.as_string())
            .collect();
        asks.sort_unstable();
        asks.dedup();
        asks.truncate(4);
        let name = get("CFBundleDisplayName").or_else(|| get("CFBundleName"));
        return made(name, Some(asks.join(" ")), file);
    }
    let file = first(".desktop")?;
    let text = read(file)?;
    let get = |key: &str| {
        let mut lines = text.lines();
        Some(lines.find_map(|l| l.strip_prefix(key))?.to_owned())
    };
    made(get("Name="), get("Comment="), file)
}

/// The `Info.plist` of the outermost Mac or iPhone app.
pub(crate) fn apple_info(files: &[Entry]) -> Option<(&Entry, plist::Dictionary)> {
    let mut lists: Vec<&Entry> = files
        .iter()
        .filter(|f| file_name(&f.relative) == "Info.plist" && f.size < 1024 * 1024)
        .filter(|f| !f.online_only)
        .collect();
    lists.sort_by_key(|f| (f.relative.matches('/').count(), &f.relative));
    lists.into_iter().take(20).find_map(|f| {
        let info = plist::Value::from_file(&f.path).ok()?.into_dictionary()?;
        // Source code has one with blanks to fill in, and parts have one too.
        let program = info.get("CFBundleExecutable")?.as_string()?;
        let is_app = info.get("CFBundlePackageType")?.as_string()? == "APPL";
        (is_app && !program.contains("$(")).then_some((f, info))
    })
}

/// A program that people can start, on any system.
pub(crate) fn is_startable(program: &Program) -> bool {
    program.path.to_ascii_lowercase().ends_with(".exe")
        || ["Linux program", "macOS program", "iPhone or iPad program"]
            .iter()
            .any(|p| program.description.starts_with(p))
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn extension(entry: &Entry) -> String {
    crate::identify::extension(file_name(&entry.relative))
}

fn kinds(files: &[Entry]) -> Vec<Kind> {
    let mut found: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    for file in files {
        let kind = match extension(file).as_str() {
            "exe" | "com" | "scr" => "Programs",
            "dll" | "ocx" | "node" | "pyd" | "so" | "dylib" | "cpl" => "Code libraries",
            "sys" => "Drivers",
            "asar" => "Packed Electron code",
            "js" | "mjs" | "cjs" | "ts" | "jsx" | "tsx" | "map" | "css" | "html" | "htm"
            | "wasm" | "vue" => "Web code",
            "rs" | "go" | "java" | "kt" | "kts" | "cs" | "vb" | "c" | "h" | "cc" | "cpp"
            | "hpp" | "cxx" | "m" | "mm" | "swift" | "dart" | "php" | "svelte" | "scala" | "ex"
            | "exs" | "hs" | "zig" | "sql" => "Source code",
            "py" | "pyc" | "lua" | "rb" | "ps1" | "bat" | "cmd" | "vbs" | "sh" => "Scripts",
            "jar" | "class" | "dex" | "apk" => "Java and Android code",
            "png" | "jpg" | "jpeg" | "gif" | "svg" | "ico" | "webp" | "bmp" | "icns" => "Pictures",
            "ttf" | "otf" | "woff" | "woff2" => "Fonts",
            "mp3" | "wav" | "ogg" | "mp4" | "webm" | "flac" | "avi" => "Sound and video",
            "json" | "xml" | "yaml" | "yml" | "toml" | "ini" | "cfg" | "config" | "plist" => {
                "Settings and data"
            }
            "txt" | "md" | "pdf" | "rtf" | "doc" | "docx" => "Documents",
            "pak" | "dat" | "bin" | "db" | "sqlite" | "zip" | "7z" | "res" | "resources"
            | "assets" => "Data packs",
            _ => "Other",
        };
        let entry = found.entry(kind).or_default();
        entry.0 += 1;
        entry.1 += file.size;
    }
    let mut list: Vec<Kind> = found
        .into_iter()
        .map(|(name, (files, bytes))| Kind {
            name: name.to_owned(),
            files,
            bytes,
        })
        .collect();
    list.sort_by_key(|k| std::cmp::Reverse(k.bytes));
    list
}

fn looks_runnable(entry: &Entry) -> bool {
    if entry.online_only || entry.size < 64 {
        return false;
    }
    match extension(entry).as_str() {
        "exe" | "dll" | "sys" | "scr" | "com" | "ocx" | "cpl" | "node" | "pyd" | "so" | "dylib"
        | "msi" | "apk" => true,
        // A program can hide behind a missing or vague ending.
        "" | "bin" | "dat" | "tmp" => {
            let mut head = [0; 4];
            std::fs::File::open(&entry.path)
                .and_then(|mut f| f.read_exact(&mut head))
                .is_ok()
                && (head.starts_with(b"MZ")
                    || matches!(
                        &head,
                        b"\x7fELF" | b"\xcf\xfa\xed\xfe" | b"\xca\xfe\xba\xbe"
                    ))
        }
        _ => false,
    }
}

/// Lets files in until their sizes together reach a limit.
#[derive(Default)]
struct Room {
    used: Mutex<u64>,
    left: std::sync::Condvar,
}

/// A place in the room, given back at the end.
struct Place<'a>(&'a Room, u64);

impl Room {
    const SIZE: u64 = 96 * 1024 * 1024;

    fn enter(&self, size: u64) -> Place<'_> {
        let used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        // A file larger than the room goes in when nobody else is there.
        let is_full = |used: &mut u64| *used > 0 && *used + size > Self::SIZE;
        let used = self.left.wait_while(used, is_full);
        *used.unwrap_or_else(|e| e.into_inner()) += size;
        Place(self, size)
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        *self.0.used.lock().unwrap_or_else(|e| e.into_inner()) -= self.1;
        self.0.left.notify_all();
    }
}

fn study(
    files: &[Entry],
    options: &Options,
    limits: &Limits,
    on_progress: &(dyn Fn(usize, usize) + Sync),
    notes: &mut Vec<String>,
) -> Vec<Program> {
    let mut budget = limits.max_bytes;
    let mut left_out = 0;
    let mut runnable: Vec<&Entry> = files.iter().filter(|f| looks_runnable(f)).collect();
    // When not all fits, the app's own programs matter more than huge libraries.
    runnable.sort_by_key(|f| {
        let program = extension(f) == "exe";
        (!program, f.relative.matches('/').count(), f.size)
    });
    let chosen: Vec<&Entry> = runnable
        .into_iter()
        .filter(|f| {
            // Hashes read the whole file, so its full size counts.
            let fits = f.size <= budget;
            if fits {
                budget -= f.size;
            } else {
                left_out += 1;
            }
            fits
        })
        .collect();
    if left_out > 0 {
        notes.push(format!(
            "Basira reads at most {} MB of programs per folder, so it didn't study {left_out} program(s).",
            limits.max_bytes / 1024 / 1024
        ));
    }

    let options = Options {
        max_bytes: options.max_bytes.min(limits.max_file_bytes),
        ..options.clone()
    };
    let (next, done, failed) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    );
    let programs = Mutex::new(Vec::new());
    on_progress(0, chosen.len());
    // Checking a signature is mostly waiting, so many small files go at once.
    // Their sizes together decide how many, which keeps memory use sensible.
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(3, 12));
    let room = Room::default();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(file) = chosen.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let _place = room.enter(file.size.min(options.max_bytes));
                    // A damaged file could make a parser panic; the others still count.
                    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                        analyze_file(&file.path, &options)
                    }));
                    match result {
                        Ok(Ok(report)) => {
                            let program = summarize(file, &report);
                            programs
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push(program);
                        }
                        _ => {
                            failed.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    on_progress(done.fetch_add(1, Ordering::Relaxed) + 1, chosen.len());
                }
            });
        }
    });
    let failed = failed.into_inner();
    if failed > 0 {
        notes.push(format!("{failed} program(s) could not be read."));
    }
    let mut programs = programs.into_inner().unwrap_or_else(|e| e.into_inner());
    programs.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
    programs
}

fn summarize(file: &Entry, report: &Report) -> Program {
    let structure = report.structure.as_ref();
    let info = |key: &str| {
        structure
            .and_then(|s| s.version_info.get(key))
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    Program {
        path: file.relative.clone(),
        size: file.size,
        description: report.identity.description.clone(),
        sha256: report.hashes.sha256.clone(),
        score: report.score.value,
        level: report.score.level,
        reason: report.score.reasons.first().map(|r| r.text.clone()),
        packed: report
            .score
            .reasons
            .iter()
            .any(|r| matches!(r.id.as_str(), "packed_code" | "packer_name" | "few_imports")),
        locked: report.identity.locked.clone(),
        signed: structure.and_then(|s| s.authenticode),
        company: info("CompanyName"),
        product: info("ProductName"),
        version: info("ProductVersion").or_else(|| info("FileVersion")),
        about: info("FileDescription"),
        built_with: report.identity.built_with.clone(),
        interface: structure.and_then(|s| s.interface.clone()),
        trusted: report.signature.as_ref().map(|s| s.is_valid()),
        is_dotnet: report.identity.is_dotnet,
        is_pyinstaller: report.identity.is_pyinstaller,
    }
}

fn runtimes(files: &[Entry], programs: &[Program]) -> Vec<Runtime> {
    let mut found: Vec<Runtime> = Vec::new();
    let mut add = |name: &str, why: String| {
        if !found.iter().any(|r| r.name == name) {
            found.push(Runtime {
                name: name.to_owned(),
                why,
            });
        }
    };
    for file in files {
        let path = file.relative.to_ascii_lowercase();
        let name = file_name(&path);
        let has = format!("It contains {}.", file.relative);
        match name {
            _ if path.ends_with("resources/app.asar")
                || path.ends_with("resources/app/package.json") =>
            {
                add("Electron (a website packed as a desktop app)", has)
            }
            "nw.dll" => add("NW.js (a website packed as a desktop app)", has),
            "libcef.dll" => add("Chromium Embedded (web pages inside a program)", has),
            "webview2loader.dll" => add("WebView2 (web pages shown by Microsoft Edge)", has),
            "flutter_windows.dll" => add("Flutter", has),
            "unityplayer.dll" => add("Unity game engine", has),
            "jvm.dll" => add("Java", has),
            "electron framework" => add("Electron (a website packed as a desktop app)", has),
            "libflutter.so" | "app.framework" => add("Flutter", has),
            "libreactnativejni.so" | "libreactnative.so" => add("React Native", has),
            "libunity.so" | "unityplayer.so" => add("Unity game engine", has),
            _ if name.starts_with("libqt5core") || name.starts_with("libqt6core") => add("Qt", has),
            "manifest.json" if is_extension(file) => {
                add("Browser extension (web code that runs in a browser)", has)
            }
            "xul.dll" => add("Firefox's engine (web pages and JavaScript)", has),
            _ if name.starts_with("wxmsw") || name.starts_with("wxbase") => add("wxWidgets", has),
            _ if name.starts_with("libgtk-") => add("GTK", has),
            "coreclr.dll" | "hostfxr.dll" => add(".NET", has),
            _ if name.ends_with(".runtimeconfig.json") => add(".NET", has),
            _ if name.starts_with("qt5core") || name.starts_with("qt6core") => add("Qt", has),
            _ if name.starts_with("python3") && name.ends_with(".dll") && name != "python3.dll" => {
                add("Python", has)
            }
            _ => {}
        }
    }
    if let Some(program) = programs.iter().find(|p| p.is_pyinstaller) {
        add(
            "Python",
            format!("{} was packed with PyInstaller.", program.path),
        );
    }
    if let Some(program) = programs.iter().find(|p| p.is_dotnet) {
        add(".NET", format!("{} is .NET code.", program.path));
    }
    // Frameworks bring programs in other languages, so those would only confuse.
    let web = ["Electron", "Firefox", "Java", "NW.js"]
        .iter()
        .any(|w| found.iter().any(|r| r.name.starts_with(w)));
    if !web {
        let bundled = bundled(files.iter().map(|f| f.relative.as_str()));
        for program in programs {
            let path = program.path.to_ascii_lowercase();
            let own = is_startable(program)
                && !path.contains(".framework/")
                && !is_helper(file_name(&path))
                && !bundled.iter().any(|b| path.starts_with(&b.folder));
            for name in program.built_with.iter().filter(|_| own) {
                let why = format!("{} has its marks inside.", program.path);
                if !found.iter().any(|r| r.name == *name) {
                    found.push(Runtime {
                        name: name.clone(),
                        why,
                    });
                }
            }
        }
    }
    if found.is_empty() && !programs.is_empty() {
        found.push(Runtime {
            name: "Native program (C, C++, Rust or similar)".to_owned(),
            why: "Basira found none of the usual app frameworks.".to_owned(),
        });
    }
    found
}

/// A whole browser or Java that an app ships in a folder of its own.
pub(crate) struct Bundled {
    /// In lower case, with `/` at the end.
    pub folder: String,
    pub name: &'static str,
    pub license: &'static str,
}

pub(crate) fn bundled<'a>(paths: impl Iterator<Item = &'a str> + Clone) -> Vec<Bundled> {
    const BROWSERS: [&str; 6] = [
        "chrome.exe",
        "msedge.exe",
        "brave.exe",
        "vivaldi.exe",
        "opera.exe",
        "chrome_proxy.exe",
    ];
    let mut found: Vec<Bundled> = Vec::new();
    // A browser is not a guest in its own folder.
    let is_browser = paths
        .clone()
        .any(|p| BROWSERS.contains(&p.to_ascii_lowercase().as_str()));
    // Nor when all other programs only update it.
    let is_alone = |folder: &str| {
        !paths.clone().any(|p| {
            let p = p.to_ascii_lowercase();
            let name = file_name(&p);
            let keeps_it = ["update", "crash", "setup", "install"];
            name.ends_with(".exe")
                && p.split_once('/').map(|s| s.0) != Some(folder)
                && !keeps_it.iter().any(|k| name.contains(k))
        })
    };
    for path in paths.clone() {
        let path = path.to_ascii_lowercase();
        let (folder, name, license) = match file_name(&path) {
            "chrome.dll" | "msedge.dll" if !is_browser => (
                path.split_once('/')
                    .map(|p| p.0)
                    .filter(|folder| !is_alone(folder)),
                "Chromium (a whole browser)",
                "BSD-3-Clause and others",
            ),
            "jvm.dll" => (
                path.split_once("/bin/").map(|p| p.0),
                "Java runtime",
                "GPL-2.0 with the Classpath exception",
            ),
            "git.exe" => (
                path.find("/mingw64/bin/").map(|at| &path[..at]),
                "Git for Windows",
                "GPL-2.0",
            ),
            _ if path.contains(".install4j/") => (
                Some(".install4j"),
                "install4j (its installer)",
                "closed source",
            ),
            _ => continue,
        };
        let Some(folder) = folder.map(|f| format!("{f}/")) else {
            continue;
        };
        if !found.iter().any(|b| b.folder == folder) {
            found.push(Bundled {
                folder,
                name,
                license,
            });
        }
    }
    found
}

/// Libraries that many apps ship, so they don't hold this app's own ideas.
pub(crate) fn is_common_library(name: &str) -> bool {
    const STARTS: [&str; 52] = [
        "exiv2",
        "pdfium",
        "magick.n",
        "libgtk",
        "libhandy",
        "libadwaita",
        "libaom",
        "libsvtav1",
        "opengl32sw",
        "libpng",
        "mpg123",
        "api-ms-win",
        "vcruntime",
        "msvcp",
        "ucrtbase",
        "concrt",
        "mfc1",
        "d3dcompiler",
        "dxcompiler",
        "dxil",
        "vulkan-1",
        "vk_swiftshader",
        "libegl",
        "libglesv2",
        "ffmpeg",
        "chrome_elf",
        "libcef",
        "qt5",
        "qt6",
        "icu",
        "libcrypto",
        "libssl",
        "sqlite3",
        "system.",
        "microsoft.",
        "coreclr",
        "clr",
        "hostfxr",
        "hostpolicy",
        "webview2",
        "python3",
        "xul",
        "mozglue",
        "nss3",
        "lgpllibs",
        "softokn3",
        "freebl3",
        "mozavcodec",
        "mozavutil",
        "gkcodecs",
        "avcodec",
        "avformat",
    ];
    STARTS.iter().any(|s| name.starts_with(s))
}

pub(crate) fn is_helper(name: &str) -> bool {
    [
        "unins", "setup", "update", "crash", "elevate", "helper", "report", "squirrel",
    ]
    .iter()
    .any(|word| name.contains(word))
}

fn letters(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn logic(folder: &str, files: &[Entry], programs: &[Program], runtimes: &[Runtime]) -> Vec<Logic> {
    let mut list: Vec<Logic> = Vec::new();
    let mut add =
        |path: &str, points: u32, reason: String| match list.iter_mut().find(|l| l.path == path) {
            Some(entry) => {
                entry.points += points;
                entry.reasons.push(reason);
            }
            None => list.push(Logic {
                path: path.to_owned(),
                points,
                reasons: vec![reason],
            }),
        };
    let known: HashSet<String> = files
        .iter()
        .map(|f| f.relative.to_ascii_lowercase())
        .collect();
    let bundled = bundled(files.iter().map(|f| f.relative.as_str()));
    let is_guest = |path: &str| bundled.iter().any(|b| path.starts_with(&b.folder));
    if runtimes.iter().any(|r| r.name == "Java") {
        let jars = files
            .iter()
            .filter(|f| extension(f) == "jar" && !is_guest(&f.relative.to_ascii_lowercase()));
        if let Some(jar) = jars.max_by_key(|f| f.size) {
            let reason = "It is the largest archive of Java code that the app brings itself.";
            add(&jar.relative, 100, reason.to_owned());
        }
    }
    let electron = runtimes.iter().any(|r| r.name.starts_with("Electron"));

    for file in files {
        let path = file.relative.to_ascii_lowercase();
        let reason = match file_name(&path) {
            _ if path.ends_with("resources/app.asar") => {
                "Electron apps keep their own JavaScript code in this file."
            }
            _ if path.ends_with("resources/app/package.json") => {
                "This lists the parts of the app and names the script that starts it."
            }
            "omni.ja" if path != "omni.ja" && known.contains("xul.dll") => {
                "Apps on Firefox's engine keep their own JavaScript code in this file."
            }
            "assembly-csharp.dll" => "Unity games keep their own C# code in this file.",
            "gameassembly.dll" => "Unity puts the game's own code here after turning it into C++.",
            "app.so" if path.ends_with("data/app.so") => {
                "Flutter apps keep their own compiled Dart code in this file."
            }
            _ => continue,
        };
        add(&file.relative, 100, reason.to_owned());
    }

    let largest = programs.iter().map(|p| p.size).max().unwrap_or(0);
    for program in programs {
        let path = program.path.to_ascii_lowercase();
        let name = file_name(&path);
        if is_common_library(name) || is_helper(name) || is_guest(&path) {
            continue;
        }
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let beside = |ending: &str| {
            let base = path.strip_suffix(name).unwrap_or_default();
            known.contains(&format!("{base}{stem}{ending}"))
        };
        if name.ends_with(".dll") && beside(".runtimeconfig.json") {
            add(
                &program.path,
                90,
                "It holds the .NET code of the program with the same name.".into(),
            );
            continue;
        }
        if !is_startable(program) {
            continue;
        }
        if electron {
            // The .exe of an Electron app is mostly Electron itself.
            continue;
        }
        if beside(".runtimeconfig.json") && !program.is_dotnet {
            // Only a small starter for the .dll beside it.
            continue;
        }
        if letters(stem) == letters(folder) {
            add(
                &program.path,
                50,
                "It has the same name as the folder.".into(),
            );
        } else if program
            .product
            .as_deref()
            .is_some_and(|p| letters(p) == letters(stem))
        {
            add(
                &program.path,
                35,
                "It is named after the product it belongs to.".into(),
            );
        }
        if !program.path.contains('/') {
            add(
                &program.path,
                20,
                "It sits at the top of the folder, where the main program usually is.".into(),
            );
        }
        if program.size == largest {
            add(
                &program.path,
                15,
                "It is the largest program in the folder.".into(),
            );
        }
        if program.is_pyinstaller {
            add(
                &program.path,
                50,
                "It has the app's Python code packed inside.".into(),
            );
        }
    }
    list.sort_by(|a, b| b.points.cmp(&a.points).then_with(|| a.path.cmp(&b.path)));
    // Weak second guesses only distract from a clear first one.
    let best = list.first().map_or(0, |l| l.points);
    list.retain(|l| l.points * 2 >= best);
    list.truncate(3);
    list
}

#[cfg(test)]
mod tests {
    #[test]
    fn libraries_that_many_apps_ship_are_known() {
        for name in ["vcruntime140.dll", "qt6core.dll", "avformat-60.dll"] {
            assert!(is_common_library(name), "{name}");
        }
        for name in ["notes.dll", "my-qt6.dll", ""] {
            assert!(!is_common_library(name), "{name}");
        }
    }

    #[test]
    fn reads_how_apps_introduce_themselves() {
        let look = |files: &[(&str, &str)]| {
            let folder = tempfile::tempdir().unwrap();
            for (name, text) in files {
                let path = folder.path().join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            let files = super::walk(folder.path(), &super::Limits::default(), &mut Vec::new());
            super::card(&files).map(|c| (c.name, c.about))
        };
        let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        let manifest = r#"{"manifest_version": 3, "name": "__MSG_appName__",
            "description": "__MSG_gone__", "default_locale": "en"}"#;
        assert_eq!(
            look(&[
                ("1.0_0/manifest.json", manifest),
                (
                    "1.0_0/_locales/en/messages.json",
                    r#"{"appname": {"message": "Tab Tidy"}}"#,
                ),
            ]),
            pair("Tab Tidy", "")
        );
        let xml = "<DisplayName>Notes</DisplayName><Description>ms-resource:x</Description>";
        assert_eq!(look(&[("AppxManifest.xml", xml)]), pair("Notes", ""));
        let entry = "[Desktop Entry]\nName=Notesy\nName[ar]=x\nComment=Write notes\n";
        assert_eq!(
            look(&[("usr/share/applications/n.desktop", entry)]),
            pair("Notesy", "Write notes")
        );
        assert_eq!(look(&[("a.txt", "Name=no")]), None);
        let info = |kind: &str| {
            format!(
                "<plist version=\"1.0\"><dict><key>CFBundleName</key><string>Notes</string>\
                 <key>CFBundleExecutable</key><string>notes</string>\
                 <key>CFBundlePackageType</key><string>{kind}</string>\
                 <key>NSCameraUsageDescription</key><string>To add photos.</string></dict></plist>"
            )
        };
        let (app, part) = (info("APPL"), info("FMWK"));
        assert_eq!(
            look(&[
                ("Info.plist", &part),
                ("Notes.app/Contents/Info.plist", &app)
            ]),
            pair("Notes", "To add photos.")
        );
        assert_eq!(look(&[("Info.plist", &part)]), None);
        assert_eq!(look(&[("Info.plist", "bplist00 broken")]), None);
    }

    use super::*;
    use crate::testfiles;
    use std::fs;

    fn pe() -> Vec<u8> {
        testfiles::Pe::default().build()
    }

    fn scan(folder: &Path, limits: &Limits) -> FolderReport {
        scan_folder(folder, &Options::default(), limits, &|_, _| {}).unwrap()
    }

    fn write(folder: &Path, name: &str, data: &[u8]) {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    #[test]
    fn maps_an_electron_app() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Notes");
        write(&app, "Notes.exe", &pe());
        write(&app, "resources/app.asar", b"not a real archive");
        write(&app, "locales/en.pak", &[0; 10]);
        // A program with a misleading name is still found.
        write(&app, "cache/blob.dat", &pe());
        let seen = Mutex::new(Vec::new());
        let report = scan_folder(
            &app,
            &Options::default(),
            &Limits::default(),
            &|done, all| {
                seen.lock().unwrap().push((done, all));
            },
        )
        .unwrap();
        assert_eq!((report.name.as_str(), report.files), ("Notes", 4));
        assert!(report.runtimes[0].name.starts_with("Electron"));
        let mut paths: Vec<_> = report.programs.iter().map(|p| p.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, ["Notes.exe", "cache/blob.dat"]);
        assert_eq!(report.logic.len(), 1);
        assert_eq!(report.logic[0].path, "resources/app.asar");
        assert!(seen.into_inner().unwrap().contains(&(2, 2)));
    }

    #[test]
    fn a_native_app_points_to_its_main_program() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("My Tool");
        write(&app, "mytool.exe", &pe());
        write(&app, "unins000.exe", &pe());
        write(&app, "vcruntime140.dll", &pe());
        let report = scan(&app, &Limits::default());
        assert!(report.runtimes[0].name.starts_with("Native"));
        // A helper made with .NET isn't the app's own logic either.
        write(&app, "crashpad_handler.dll", &pe());
        write(&app, "crashpad_handler.runtimeconfig.json", b"{}");
        let report = scan(&app, &Limits::default());
        assert_eq!(report.logic.len(), 1);
        assert_eq!(report.logic[0].path, "mytool.exe");
        assert!(report.logic[0].reasons.len() >= 2);
    }

    #[test]
    fn what_a_person_did_with_an_app_is_never_read() {
        for (folder, private) in [
            ("profile/Local State", true),
            ("profile/cookies.sqlite", true),
            ("profile/places.sqlite", true),
            ("user data/visited.txt", true),
            ("data/visited.txt", false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            write(dir.path(), "tool.exe", &pe());
            write(dir.path(), folder, b"x");
            let files = scan(dir.path(), &Limits::default()).files;
            assert_eq!(files, if private { 1 } else { 2 }, "{folder}");
        }
    }

    #[test]
    fn what_programs_are_made_with_is_named_once() {
        let dir = tempfile::tempdir().unwrap();
        let go = testfiles::Pe {
            text: b"\xff Go buildinf:\x08",
            ..testfiles::Pe::default()
        }
        .build();
        for name in ["one.exe", "two.exe"] {
            write(dir.path(), name, &go);
        }
        let report = scan(dir.path(), &Limits::default());
        let names: Vec<_> = report.runtimes.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Go"]);
    }

    #[test]
    fn guests_are_not_the_app() {
        let paths = [
            "Tool.exe",
            "tool.jar",
            "jre/bin/server/jvm.dll",
            "browser/146.0/chrome.dll",
        ];
        let found = bundled(paths.into_iter());
        let folders: Vec<_> = found.iter().map(|b| b.folder.as_str()).collect();
        assert_eq!(folders, ["jre/", "browser/"]);
        assert!(bundled(["chrome.exe", "146.0/chrome.dll"].into_iter()).is_empty());
        let updated = ["Browser/1.0/chrome.dll", "Browser/x.exe", "Up/XUpdate.exe"];
        assert!(bundled(updated.into_iter()).is_empty());

        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Tool");
        for path in paths {
            write(&app, path, &pe());
        }
        let report = scan(&app, &Limits::default());
        assert_eq!(report.logic[0].path, "tool.jar");
        assert!(report.runtimes.iter().any(|r| r.name == "Java"));
    }

    #[test]
    fn personal_data_is_never_read() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("Data");
        std::fs::create_dir_all(profile.join("Default")).unwrap();
        std::fs::write(profile.join("Local State"), "{}").unwrap();
        std::fs::write(profile.join("Default/my bank.ico"), "x").unwrap();
        std::fs::write(dir.path().join("browser.exe"), "x").unwrap();
        let mut notes = Vec::new();
        let files = walk(dir.path(), &Limits::default(), &mut notes);
        assert_eq!(files.len(), 1);
        assert!(notes[0].contains("personal data"));
    }

    #[test]
    fn finds_the_apps_own_package() {
        let paths = [
            "bin/tool.exe",
            "lib/gems/gems/json-2.1/a.rb",
            "lib/gems/gems/tool-1.2.0/a.rb",
        ];
        let own = |name: &str| own_package(paths.iter().copied(), &[name.to_owned()]);
        assert_eq!(own("Tool").as_deref(), Some("lib/gems/gems/tool-1.2.0/"));
        assert_eq!(own("Other"), None);
    }

    #[test]
    fn limits_are_kept_and_explained() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.exe", "b.exe", "c.txt"] {
            write(dir.path(), name, &pe());
        }
        let report = scan(
            dir.path(),
            &Limits {
                max_files: 2,
                max_bytes: pe().len() as u64,
                ..Limits::default()
            },
        );
        assert_eq!((report.files, report.programs.len()), (2, 1));
        assert_eq!(report.notes.len(), 2, "{:?}", report.notes);
    }

    #[cfg(windows)]
    #[test]
    fn junctions_are_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let (app, outside) = (dir.path().join("app"), dir.path().join("outside"));
        write(&app, "a.txt", b"x");
        write(&outside, "secret.txt", b"x");
        let made = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(app.join("link"))
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success());
        let report = scan(&app, &Limits::default());
        assert_eq!(report.files, 1);
        assert!(report.notes[0].contains("link"), "{:?}", report.notes);
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let missing = Path::new("Z:/no/such/folder");
        assert!(scan_folder(missing, &Options::default(), &Limits::default(), &|_, _| {}).is_err());
    }
}
