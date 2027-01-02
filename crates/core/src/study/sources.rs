//! Finds the parts of an app that are worth reading and hands them out one by
//! one, so a large app never sits in memory as a whole. Read-only.

use crate::bundle::{self, Bundle, How};
use crate::folder::{self, FolderReport};
use crate::project;
use crate::report::{Format, Report};
use crate::structure;
use rayon::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_FILE: u64 = 512 * 1024 * 1024;
const MAX_ALL: u64 = 1536 * 1024 * 1024;
/// Larger files are read one by one, so that memory use stays sensible.
const LARGE: u64 = 32 * 1024 * 1024;
/// Most bytes to unpack from one Android app.
const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

/// Most bytes of a list of libraries.
const MAX_LIST: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A native or .NET program.
    Program { dotnet: bool },
    /// JavaScript, HTML or an Electron archive full of them.
    Web,
    /// Lists and settings, such as `package.json`.
    Data,
    /// Electron's own program, read only to learn its version.
    Runtime,
    /// Libraries of this kind, one on each line. A version can follow the name.
    Packages(&'static str),
    /// The unpacked classes of a Java archive.
    Java,
    /// A list of other people's packages with their licences.
    Notice,
    /// A short text in which the app introduces itself.
    Readme,
    /// Help and settings that people can read.
    Text,
    /// A list of the app's own texts with their translations.
    Labels,
    /// A script that finishes commands in a terminal.
    Completion,
    /// The names in a Unity game's code.
    Names,
    /// Source code in this language.
    Code(&'static str),
}

pub struct Source<'a> {
    /// Relative to the app, with `/`.
    pub name: &'a str,
    pub kind: Kind,
    pub data: &'a [u8],
    /// Files inside an Electron archive: name, start and end in `data`.
    pub inner: Vec<(String, usize, usize)>,
    /// Another maker's library that the app ships.
    pub foreign: bool,
    /// One of the app's own main programs.
    pub main: bool,
    /// The group of files it was read in, and its place in there.
    pub turn: (usize, usize),
}

impl Source<'_> {
    /// The name of the inner file at this place, or of the source itself.
    pub fn name_at(&self, offset: usize) -> String {
        let after = self.inner.partition_point(|f| f.1 <= offset);
        match after.checked_sub(1).map(|i| &self.inner[i]) {
            Some((name, _, end)) if offset < *end => format!("{}/{name}", self.name),
            _ => self.name.to_owned(),
        }
    }
}

type Visit<'a> = &'a (dyn Fn(Source) + Sync);

/// Answers that wait for the ones before them. The last number keeps the order
/// of the parts of one file.
type Waiting<T> = BTreeMap<((usize, usize), usize), T>;

/// Looks at many sources at once, but takes the answers in the order of the
/// files. Without this the same app could give another report each time.
pub fn in_order<T: Send, R>(
    look: impl Fn(&Source) -> T + Sync,
    mut take: impl FnMut(T) + Send,
    run: impl FnOnce(Visit) -> R,
) -> R {
    let state: Mutex<(Waiting<T>, _)> = Mutex::new((BTreeMap::new(), &mut take));
    let result = run(&|source| {
        let turn = source.turn;
        let answer = look(&source);
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        let (waiting, take) = &mut *state;
        // A group starts when the one before it has ended.
        while let Some(first) = waiting.first_entry()
            && first.key().0.0 < turn.0
        {
            take(first.remove());
        }
        waiting.insert((turn, waiting.len()), answer);
    });
    let (waiting, take) = state.into_inner().unwrap_or_else(|e| e.into_inner());
    waiting.into_values().for_each(take);
    result
}

/// Visits one file. `path` is where its bytes are, which can have another name.
pub fn visit_file(
    path: &Path,
    report: &Report,
    visit: Visit,
) -> std::io::Result<(Vec<String>, Vec<String>)> {
    let data = read(path, MAX_FILE)?;
    let name = report.file.name.as_str();
    if report.identity.format.is_program() {
        if let Some(bundle) = bundle::open(name, &data) {
            return Ok(visit_bundle(name, &data, bundle, true, visit));
        }
        if report.identity.is_pyinstaller {
            visit(source(name, Kind::Program { dotnet: false }, &data));
            let note = "The Python code inside is packed in a way that Basira doesn't know, so it didn't read it.";
            return Ok((Vec::new(), vec![note.into()]));
        }
    }
    let data = crate::packed::readable(data);
    if report.identity.format == Format::Apk {
        visit_apk(&data, visit);
        return Ok(Default::default());
    }
    let kind = match crate::identify::extension(name).as_str() {
        "asar" => Kind::Web,
        "jar" => {
            visit_archive(name, &data, Kind::Java, visit);
            return Ok(Default::default());
        }
        "js" | "mjs" | "cjs" | "html" | "htm" => Kind::Web,
        _ => Kind::Program {
            dotnet: report.identity.is_dotnet,
        },
    };
    visit(Source {
        main: true,
        ..source(name, kind, &data)
    });
    Ok(Default::default())
}

/// Hands out what a program carries inside. Returns the names of those files,
/// and a sentence about it.
fn visit_bundle(
    name: &str,
    data: &[u8],
    bundle: Bundle,
    main: bool,
    visit: Visit,
) -> (Vec<String>, Vec<String>) {
    let how = bundle.how;
    let (mut names, mut all, mut inner) = (Vec::new(), Vec::new(), Vec::new());
    // With the other two, the program around them is not the app's own code.
    if how == How::Costura {
        visit(Source {
            main,
            ..source(name, Kind::Program { dotnet: true }, data)
        });
    }
    let mut own = 0;
    for (title, content) in bundle.files {
        let place = format!("{name}/{title}");
        let lower = title.to_ascii_lowercase();
        if matches!(how, How::PyInstaller | How::Nuitka | How::PythonZip) && lower.ends_with(".py")
        {
            let start = all.len();
            all.extend(content);
            inner.push((title, start, all.len()));
            own += 1;
        } else if lower.ends_with(".dll") || lower.ends_with(".exe") {
            if !content.is_empty() {
                let dotnet = structure::parse(&content).is_some_and(|s| s.is_dotnet);
                own += 1;
                visit(Source {
                    main,
                    ..source(&place, Kind::Program { dotnet }, &content)
                });
            }
        } else if lower.ends_with(".json") || lower.ends_with("/metadata") {
            visit(source(&place, Kind::Data, &content));
        }
        names.push(place);
    }
    names.extend(inner.iter().map(|f| format!("{name}/{}", f.0)));
    if !inner.is_empty() {
        visit(Source {
            inner,
            main,
            ..source(name, Kind::Program { dotnet: false }, &all)
        });
    }
    let others = bundle.packages.len();
    if others > 0 {
        let kind = match how {
            How::PyInstaller | How::Nuitka | How::PythonZip => "Python package",
            _ => "Program library",
        };
        let place = format!("{name} (packed inside)");
        visit(source(
            &place,
            Kind::Packages(kind),
            bundle.packages.join("\n").as_bytes(),
        ));
    }
    let note = format!(
        "{name} carries other files inside ({}). Basira opened it without running it: {own} part(s) of the app's own code and {others} library(ies) by others.",
        how.name()
    );
    (names, vec![note])
}

/// Visits the app's own files in a folder. Returns every file name and
/// sentences about what was left out.
pub fn visit_folder(
    report: &FolderReport,
    visit: Visit,
) -> std::io::Result<(Vec<String>, Vec<String>)> {
    let root = Path::new(&report.path);
    std::fs::read_dir(root)?;
    let mut notes = Vec::new();
    let files = folder::walk(root, &folder::Limits::default(), &mut Vec::new());
    let electron = is_electron(report);
    let guests = Guests::new(report, &files);
    let package = own_package(report, files.iter().map(|f| f.relative.as_str()));
    let is_ours = |path: &str| {
        let path = path.to_ascii_lowercase();
        package.as_ref().is_none_or(|p| path.starts_with(p))
    };
    let (mut left, mut skipped) = (MAX_ALL, 0);
    let mut chosen: Vec<(&str, &PathBuf, Kind)> = Vec::new();
    let mut large = Vec::new();
    let old = old_versions(&files);
    if !old.is_empty() {
        notes.push(format!(
            "The folder also holds an older version of the app in {}. Basira described the newest one only.",
            old.join(", ")
        ));
    }
    // When not all fits, the app's own programs and code go first.
    let mut order: Vec<&folder::Entry> = files.iter().collect();
    order.sort_by_key(|f| {
        let is_library = crate::identify::extension(&f.relative) == "dll";
        let is_logic = report.logic.iter().any(|l| l.path == f.relative);
        (!is_logic, is_library)
    });
    let own_texts = files
        .iter()
        .filter(|f| guests.has_own_labels(&f.relative))
        .max_by_key(|f| (f.size, std::cmp::Reverse(&f.relative)))
        .map(|f| &f.relative);
    for file in order {
        if guests.holds(&file.relative)
            || guests.is_pythons(&file.relative)
            || old.iter().any(|o| file.relative.starts_with(o))
        {
            continue;
        }
        let inside = package.as_ref().and_then(|p| {
            let path = file.relative.to_ascii_lowercase();
            path.starts_with(p).then(|| &file.relative[p.len()..])
        });
        let name = inside.unwrap_or(&file.relative);
        let kind = if inside.is_some() && name.ends_with(".rb") && !name.contains("test/") {
            Some(Kind::Text)
        } else if own_texts == Some(&file.relative) {
            Some(Kind::Labels)
        } else if guests.is_own_python(&file.relative) || is_python_zip(file) {
            Some(Kind::Program { dotnet: false })
        } else {
            choose(name, report, electron)
                .or_else(|| choose(&file.relative, report, electron))
                .or_else(|| {
                    // `Microsoft.PCManager.Web.dll` sounds like a library, but not in PC Manager.
                    let program = report.programs.iter().find(|p| p.path == file.relative)?;
                    let dotnet = program.is_dotnet;
                    let is_own =
                        !electron && guests.has_own_name(name) && !is_translated_library(name);
                    is_own.then_some(Kind::Program { dotnet })
                })
        };
        let Some(kind) = kind else { continue };
        if matches!(kind, Kind::Text | Kind::Readme) && !is_ours(&file.relative) {
            continue;
        }
        if file.online_only || file.size > MAX_FILE || file.size > left {
            skipped += 1;
            continue;
        }
        left -= file.size;
        let list = if file.size > LARGE {
            &mut large
        } else {
            &mut chosen
        };
        list.push((file.relative.as_str(), &file.path, kind));
    }
    if skipped > 0 {
        notes.push(format!(
            "{skipped} file(s) were too large or only online, so their contents were not read."
        ));
    }
    // A few at a time, because each one is loaded whole.
    let opened = Mutex::new(BTreeMap::new());
    let groups = chosen.chunks(32).chain(large.chunks(1));
    for (number, group) in groups.enumerate() {
        group
            .par_iter()
            .enumerate()
            .for_each(|(place, (name, path, kind))| {
                let visit: Visit = &|source| {
                    visit(Source {
                        turn: (number, place),
                        ..source
                    });
                };
                if let Ok(data) = read(path, MAX_FILE) {
                    if crate::identify::extension(name) == "zip" {
                        let app = report.logic.first().map_or(*name, |l| l.path.as_str());
                        if let Some(bundle) = bundle::python_zip(app, &data) {
                            let answer = visit_bundle(name, &data, bundle, true, visit);
                            let mut opened = opened.lock().unwrap_or_else(|e| e.into_inner());
                            opened.insert((number, place), answer);
                        }
                        return;
                    }
                    let main =
                        report.logic.iter().any(|l| l.path == *name) || guests.is_own_python(name);
                    let is_program = matches!(kind, Kind::Program { .. });
                    if is_program
                        && !guests.is_foreign(name)
                        && let Some(bundle) = bundle::open(name, &data)
                    {
                        let answer = visit_bundle(name, &data, bundle, main, visit);
                        let mut opened = opened.lock().unwrap_or_else(|e| e.into_inner());
                        opened.insert((number, place), answer);
                        return;
                    }
                    let data = crate::packed::readable(data);
                    let ending = crate::identify::extension(name);
                    if ending == "apk" {
                        visit_apk(&data, visit);
                    } else if matches!(ending.as_str(), "jar" | "ja" | "xpi") {
                        visit_archive(name, &data, *kind, visit);
                    } else {
                        // Some apps pack this folder into one file.
                        let shown = name.replace("node_modules.asar/", "node_modules/");
                        let shown = match shown.strip_suffix("node_modules.asar") {
                            Some(start) => format!("{start}node_modules"),
                            None => shown,
                        };
                        visit(Source {
                            main,
                            // Beside its own package, only its main program is the app.
                            foreign: guests.is_foreign(name)
                                || !is_ours(name) && !report.logic.iter().any(|l| l.path == *name),
                            ..source(&shown, *kind, &data)
                        });
                    }
                }
            });
    }
    let mut packed = packed_names(&files);
    for (inside, note) in opened
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_values()
    {
        packed.extend(inside);
        notes.extend(note);
    }
    let names = files.into_iter().map(|f| f.relative);
    Ok((names.chain(packed).collect(), notes))
}

/// `languages/en.json`: the labels of an app, one file for each language.
fn is_english_json(path: &str) -> bool {
    const FOLDERS: [&str; 8] = [
        "lang",
        "langs",
        "language",
        "languages",
        "locale",
        "locales",
        "i18n",
        "translations",
    ];
    const NAMES: [&str; 5] = ["en", "en-us", "en_us", "en-gb", "english"];
    let mut parts = path.rsplit('/');
    let file = parts.next().and_then(|f| f.strip_suffix(".json"));
    file.is_some_and(|f| NAMES.contains(&f))
        && parts.next().is_some_and(|f| FOLDERS.contains(&f))
        && !path.contains("node_modules/")
}

/// Whether this ZIP file holds the Python code of an app beside it.
fn is_python_zip(file: &folder::Entry) -> bool {
    crate::identify::extension(&file.relative) == "zip"
        && !file.online_only
        && std::fs::File::open(&file.path)
            .ok()
            .and_then(|f| zip::ZipArchive::new(std::io::BufReader::new(f)).ok())
            .is_some_and(|z| z.index_for_name("encodings/__init__.pyc").is_some())
}

/// Names inside ZIP files that go by another ending, as games keep their data.
/// Their contents can be packed in ways that Basira doesn't know.
fn packed_names(files: &[folder::Entry]) -> Vec<String> {
    const KNOWN: [&str; 14] = [
        "exe", "dll", "png", "webp", "js", "json", "jar", "apk", "zip", "docx", "xlsx", "pptx",
        "nupkg", "whl",
    ];
    let mut names = Vec::new();
    for file in files {
        let ending = crate::identify::extension(&file.relative);
        if file.online_only || file.size < 100 || KNOWN.contains(&ending.as_str()) {
            continue;
        }
        // One folder for each language, with the same names in it.
        let mut folders = file.relative.split('/').rev().skip(1);
        if folders.any(|f| is_language_code(f) && f != "en") {
            continue;
        }
        let Ok(mut open) = std::fs::File::open(&file.path) else {
            continue;
        };
        let mut start = [0; 4];
        if open.read_exact(&mut start).is_err() || start != *b"PK\x03\x04" {
            continue;
        }
        let Ok(archive) = zip::ZipArchive::new(open) else {
            continue;
        };
        for index in 0..archive.len().min(5000) {
            if let Some(Ok(name)) = archive.name_for_index(index)
                && !name.ends_with('/')
            {
                names.push(format!("{}/{name}", file.relative));
            }
        }
        if names.len() > 20_000 {
            break;
        }
    }
    names
}

/// The texts of a .NET program again in another language: `de/App.resources.dll`.
fn is_translated_library(path: &str) -> bool {
    let Some((folder, name)) = path.rsplit_once('/') else {
        return false;
    };
    let folder = folder.rsplit('/').next().unwrap_or(folder);
    name.to_ascii_lowercase().ends_with(".resources.dll")
        && is_language_code(folder)
        && !folder.starts_with("en")
}

/// `de`, `pt-BR` or `zh-hant`.
pub fn is_language_code(name: &str) -> bool {
    let (first, rest) = name.split_once(['-', '_']).unwrap_or((name, ""));
    first.len() == 2
        && first.bytes().all(|b| b.is_ascii_lowercase())
        && (rest.is_empty() || (2..=7).contains(&rest.len()) && rest.is_ascii())
}

/// The language that a file in an app's own code holds, when many files side by
/// side do: `build/en-DgG1z_Jc.js`, `i18n/pt-BR.json`.
pub fn languages(inner: &[(String, usize, usize)]) -> Vec<Option<&str>> {
    static NAME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?:^|/)([a-z]{2}(?:[-_](?:[A-Z]{2}|Han[st]|419))?)(?:[-.][\w-]{8})?\.(?:m?js|json)$",
        )
        .expect("built-in pattern is valid")
    });
    let found: Vec<_> = inner
        .iter()
        .map(|f| Some(NAME.captures(&f.0)?.get(1)?.as_str()))
        .collect();
    let many = found.iter().flatten().count() >= 6 && found.contains(&Some("en"));
    if many { found } else { vec![None; inner.len()] }
}

pub fn own_package<'a>(
    report: &FolderReport,
    paths: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let mut names = vec![report.name.clone()];
    names.extend(report.logic.iter().filter_map(|l| {
        let file = l.path.rsplit('/').next()?;
        Some(file.strip_suffix(".exe").unwrap_or(file).to_owned())
    }));
    folder::own_package(paths, &names)
}

/// Folders with older copies of an Electron app. Its updater keeps the last one.
fn old_versions(files: &[folder::Entry]) -> Vec<String> {
    let mut copies: Vec<(std::time::SystemTime, String)> = files
        .iter()
        .filter_map(|f| {
            let start = ["resources/app/package.json", "resources/app.asar"]
                .iter()
                .find_map(|end| f.relative.strip_suffix(end))?;
            let is_copy = start.matches('/').count() == 1;
            let time = std::fs::metadata(&f.path).and_then(|m| m.modified()).ok()?;
            is_copy.then(|| (time, start.to_owned()))
        })
        .collect();
    copies.sort();
    copies.dedup_by(|a, b| a.1 == b.1);
    copies.pop();
    copies.into_iter().map(|c| c.1).collect()
}

/// First parts of names that many different apps and libraries share.
const MAKERS: [&str; 6] = [
    "microsoft",
    "system",
    "windows",
    "google",
    "amazon",
    "mozilla",
];

/// Tells the app's own files from what others made.
struct Guests<'a> {
    folders: Vec<folder::Bundled>,
    report: &'a FolderReport,
    /// Letters of the product and company of the app's main program.
    main: Option<(String, String)>,
    /// Letters of the names of its main programs, such as `pcmanager`.
    names: Vec<String>,
    /// The same names whole and however short, and the name of the app.
    whole: Vec<String>,
    /// The folder with the parts of Python, when the app's own code is beside
    /// them, such as `lib/`.
    python: Option<String>,
}

fn letters(text: &Option<String>) -> String {
    let text = text.as_deref().unwrap_or_default();
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Letters of a file's name without its ending.
fn own_stem(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |f| f.0);
    letters(&Some(stem.to_owned()))
}

fn whole_names(report: &FolderReport) -> Vec<String> {
    let stems = report.logic.iter().map(|l| own_stem(&l.path));
    let mut names: Vec<String> = stems.chain([letters(&Some(report.name.clone()))]).collect();
    names.retain(|n| n.len() >= 3 && !MAKERS.contains(&&**n));
    names
}

/// The folder with the parts of Python, when the app's own code is beside them.
fn python_folder<'a>(
    files: impl Iterator<Item = &'a str> + Clone,
    own: &[String],
) -> Option<String> {
    let marks = ["encodings/__init__.pyc", "encodings/__init__.py"];
    let folder = files.clone().find_map(|f| {
        let f = f.to_ascii_lowercase();
        Some(marks.iter().find_map(|m| f.strip_suffix(m))?.to_owned())
    });
    let folder = folder.filter(|f| f.ends_with('/'))?;
    let mut inside = files.filter_map(|f| {
        let path = f.to_ascii_lowercase();
        path.strip_prefix(&*folder).map(str::to_owned)
    });
    inside.any(|i| is_in_own_folder(&i, own)).then_some(folder)
}

/// Tells which names of files are Python's and its libraries', not the app's.
pub fn pythons_own(report: &FolderReport, names: &[String]) -> impl Fn(&str) -> bool {
    let own = whole_names(report);
    let folder = python_folder(names.iter().map(String::as_str), &own);
    move |path| {
        let path = path.to_ascii_lowercase();
        let inside = folder.as_ref().and_then(|f| path.strip_prefix(&**f));
        inside.is_some_and(|i| !is_in_own_folder(i, &own))
    }
}

/// Whether the first folder of this path has one of the names.
fn is_in_own_folder(path: &str, names: &[String]) -> bool {
    let folder = path.split_once('/').map(|p| letters(&Some(p.0.to_owned())));
    folder.is_some_and(|f| names.contains(&f))
}

impl<'a> Guests<'a> {
    fn new(report: &'a FolderReport, files: &[folder::Entry]) -> Self {
        let main = report
            .logic
            .iter()
            .find_map(|l| report.programs.iter().find(|p| p.path == l.path))
            .map(|p| (letters(&p.product), letters(&p.company)))
            .filter(|m| !m.0.is_empty());
        let names = report
            .logic
            .iter()
            .filter_map(|l| {
                let file = l.path.rsplit('/').next()?;
                let name = letters(&Some(
                    file.rsplit_once('.').map_or(file, |f| f.0).to_owned(),
                ));
                // Microsoft writes `MSPaint` in one place and `Paint` in another.
                let name = name.strip_prefix("ms").unwrap_or(&name).to_owned();
                // `Garden.Launcher.exe` belongs to an app whose code is `Garden.dll`.
                let first = file
                    .split('.')
                    .next()
                    .filter(|_| file.matches('.').count() > 1);
                let first = first.map(|f| letters(&Some(f.to_owned())));
                let first = first.filter(|f| f.len() >= 5 && !MAKERS.contains(&&**f));
                Some([(name.len() >= 7).then_some(name), first])
            })
            .flatten()
            .flatten()
            .collect();
        let whole = whole_names(report);
        let python = python_folder(files.iter().map(|f| f.relative.as_str()), &whole);
        Self {
            whole,
            python,
            folders: folder::bundled(files.iter().map(|f| f.relative.as_str())),
            report,
            main,
            names,
        }
    }

    fn holds(&self, path: &str) -> bool {
        let path = path.to_ascii_lowercase();
        self.folders.iter().any(|b| path.starts_with(&b.folder))
    }

    /// Whether a file came with Python, in an app that keeps its own code beside it.
    fn is_pythons(&self, path: &str) -> bool {
        let path = path.to_ascii_lowercase();
        let inside = self.python.as_ref().and_then(|p| path.strip_prefix(&**p));
        // The names of libraries are still wanted, so only the rest is left out.
        inside.is_some_and(|i| !is_in_own_folder(i, &self.whole) && !i.contains(".dist-info/"))
            && !path.ends_with(".dll")
            && !path.ends_with(".pyd")
    }

    /// The app's own Python code, which is beside Python's.
    fn is_own_python(&self, path: &str) -> bool {
        let path = path.to_ascii_lowercase();
        let inside = self.python.as_ref().and_then(|p| path.strip_prefix(&**p));
        (path.ends_with(".pyc") || path.ends_with(".py"))
            && inside.is_some_and(|i| is_in_own_folder(i, &self.whole))
    }

    /// Whether this is a list of translations for the app itself.
    fn has_own_labels(&self, path: &str) -> bool {
        let lower = path.to_ascii_lowercase();
        if is_english_json(&lower) {
            return !self.holds(path) && !self.is_pythons(path);
        }
        lower.ends_with(".mo")
            && lower.contains("/lc_messages/")
            && self.whole.contains(&own_stem(&lower))
    }

    /// Whether a file has the app's own name in its name.
    fn has_own_name(&self, path: &str) -> bool {
        let file = letters(&path.rsplit('/').next().map(str::to_owned));
        self.names.iter().any(|name| file.contains(name))
    }

    /// A whole program by others in a folder of its own, such as the terminal
    /// that a Git app shows. Its maker and its product both have other names.
    fn is_another_app(&self, program: &folder::Program, main: &(String, String)) -> bool {
        let (product, company) = (letters(&program.product), letters(&program.company));
        let other = |its: &str, own: &str| {
            !its.is_empty() && !own.is_empty() && !its.contains(own) && !own.contains(its)
        };
        program.path.to_ascii_lowercase().ends_with(".exe")
            && program.path.contains('/')
            && !self.report.logic.iter().any(|l| l.path == program.path)
            && !self.has_own_name(&program.path)
            && other(&product, &main.0)
            && other(&company, &main.1)
    }

    fn is_foreign(&self, path: &str) -> bool {
        // Qt's own plug-ins can use cameras and devices that the app never does.
        const QT: [&str; 7] = [
            "multimedia/",
            "platforms/",
            "imageformats/",
            "styles/",
            "tls/",
            "iconengines/",
            "networkinformation/",
        ];
        let lower = path.to_ascii_lowercase();
        // What a Mac or iPhone app brings along.
        if lower.contains(".framework/") {
            return true;
        }
        let python = self.python.as_ref().and_then(|p| lower.strip_prefix(&**p));
        if python.is_some_and(|inside| !is_in_own_folder(inside, &self.whole)) {
            return true;
        }
        // Compiled parts of Python packages, which say what Python can do.
        if lower.ends_with(".pyd") {
            return !self.has_own_name(path);
        }
        let is_library = lower.ends_with(".dll");
        if is_library && QT.iter().any(|f| lower.contains(f)) {
            return self.report.runtimes.iter().any(|r| r.name == "Qt");
        }
        if is_library && is_numbered_library(&lower) && !self.has_own_name(path) {
            return true;
        }
        let program = self.report.programs.iter().find(|p| p.path == path);
        if let (Some(program), Some(main)) = (program, &self.main)
            && self.is_another_app(program, main)
        {
            return true;
        }
        let (Some(program), true) = (program, is_library) else {
            return false;
        };
        let Some((product, company)) = &self.main else {
            // The main program says nothing about itself, so only names can tell.
            let stem = |p: &str| {
                let file = p.rsplit('/').next().unwrap_or(p).to_ascii_lowercase();
                file.split('.').next().unwrap_or_default().to_owned()
            };
            let mut own = self.report.logic.iter().map(|l| stem(&l.path));
            return !own.any(|o| !o.is_empty() && stem(path).contains(&o));
        };
        // .NET fills in a file's own name when its makers left these empty.
        if self.has_own_name(path) {
            return false;
        }
        let (its_product, its_company) = (letters(&program.product), letters(&program.company));
        !its_product.is_empty()
            && its_product != *product
            && (its_company.is_empty() || its_company != *company)
    }
}

/// `libcairo-2.dll`: open libraries from Linux carry the number of their edition.
fn is_numbered_library(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.strip_suffix(".dll").unwrap_or(file);
    let edition = stem.rsplit_once('-').map(|(_, number)| number);
    stem.starts_with("lib")
        && edition.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub fn is_electron(report: &FolderReport) -> bool {
    report
        .runtimes
        .iter()
        .any(|r| r.name.starts_with("Electron"))
}

fn choose(relative: &str, report: &FolderReport, electron: bool) -> Option<Kind> {
    let path = relative.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    if project::is_completion(&path) {
        let readable = name.ends_with(".ps1") || name.ends_with(".fish");
        return readable.then_some(Kind::Completion);
    }
    if report.project.is_some() {
        // How a project is run says little about what it does.
        let about_work = [
            "changelog",
            "changes",
            "contributing",
            "code_of_conduct",
            "security",
        ];
        if project::is_aside(relative) || about_work.iter().any(|a| name.starts_with(a)) {
            return None;
        }
        if project::is_manifest(name) {
            return Some(Kind::Data);
        }
        if let Some(language) = project::language(name) {
            return Some(Kind::Code(language));
        }
    }
    if matches!(name, "manifest.json" | "androidmanifest.xml" | "info.plist")
        && path.matches('/').count() <= 6
    {
        return Some(Kind::Data);
    }
    if name == "global-metadata.dat" {
        return Some(Kind::Names);
    }
    if name.ends_with(".dex") {
        return Some(Kind::Program { dotnet: false });
    }
    // The texts of browser extensions, one folder for each language.
    if path.contains("_locales/") && name.ends_with(".json") {
        return path.contains("_locales/en").then_some(Kind::Text);
    }
    let depth = path.matches('/').count();
    let is_text = [".txt", ".md", ".html"].iter().any(|e| name.ends_with(e));
    if is_text
        && (name.contains("thirdparty")
            || name.contains("third-party")
            || name.contains("third_party"))
        || matches!(name, "notices.txt" | "notice.txt" | "notices.md")
    {
        return Some(Kind::Notice);
    }
    if name.starts_with("readme") && depth <= 1 && (is_text || name == "readme") {
        // Neither a translation nor the readme of an example speaks for the app.
        let example = ["example", "sample", "demo"]
            .iter()
            .any(|w| path.starts_with(w));
        return (!example && !is_translated(name)).then_some(Kind::Readme);
    }
    if name.ends_with(".jar") {
        return Some(Kind::Java);
    }
    // At the top is Firefox's own part, deeper ones hold the app.
    if name == "omni.ja" {
        return (depth > 0).then_some(Kind::Web);
    }
    // Licence texts name hundreds of websites, and an uninstaller is not the app.
    let leftover = name.starts_with("is-") && name.ends_with(".tmp");
    if name.starts_with("licen") || name.starts_with("unins") || leftover {
        return None;
    }
    if matches!(name, "package.json" | "app-update.yml")
        || name.ends_with(".deps.json")
        || (name.ends_with(".nuspec") && depth == 0)
        || (name == "metadata" && path.contains(".dist-info/"))
    {
        return Some(Kind::Data);
    }
    if name.ends_with(".asar") {
        return Some(Kind::Web);
    }
    // Windows Store apps keep the texts of their buttons in `.pri` files.
    let is_help = [
        "pri", "txt", "md", "rst", "man", "conf", "cfg", "ini", "yaml", "yml", "toml",
    ];
    let others = [
        "node_modules/",
        "/site-packages/",
        "/lib/python",
        "licenses/",
        "/gems/",
        "/plugins/",
        "extensions/",
        "/share/man/",
        "/share/doc/",
        "microsoft.system.package.metadata/",
    ];
    // The same texts again in other languages.
    let in_languages = [
        "lang/",
        "langs/",
        "languages/",
        "locale/",
        "locales/",
        "translations/",
    ];
    let is_translation = in_languages
        .iter()
        .any(|f| path.starts_with(f) || path.contains(&format!("/{f}")));
    if is_translation && !name.starts_with("en") && !path.contains("/en") {
        return None;
    }
    // The texts of Windows itself, which some apps bring along.
    if name.ends_with(".pri")
        && ["windows.", "microsoft."]
            .iter()
            .any(|m| name.starts_with(m))
    {
        return None;
    }
    if name == "appxmanifest.xml" {
        return Some(Kind::Text);
    }
    if is_help.contains(&crate::identify::extension(name).as_str())
        && depth <= 5
        && !ends_with_a_language(name)
        && !others.iter().any(|o| path.contains(o))
    {
        return Some(Kind::Text);
    }
    let web = [".js", ".mjs", ".cjs", ".html", ".htm"];
    if web.iter().any(|end| name.ends_with(end)) {
        // Parts made by others say little about this app.
        return (!path.contains("node_modules/")).then_some(Kind::Web);
    }
    if is_translated_library(relative) {
        return None;
    }
    let program = report.programs.iter().find(|p| p.path == relative)?;
    // The main program of an Electron app is Electron itself, which can do
    // everything. Reading it would make every feature look present.
    if electron && !path.contains("resources/") && program.size > 50 * 1024 * 1024 {
        return name.ends_with(".exe").then_some(Kind::Runtime);
    }
    (!folder::is_common_library(name)).then_some(Kind::Program {
        dotnet: program.is_dotnet,
    })
}

fn read(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?
        .take(max)
        .read_to_end(&mut data)?;
    Ok(data)
}

fn source<'a>(name: &'a str, kind: Kind, data: &'a [u8]) -> Source<'a> {
    let inner = if kind == Kind::Web {
        asar_files(data).unwrap_or_default()
    } else {
        Vec::new()
    };
    Source {
        name,
        kind,
        data,
        inner,
        foreign: false,
        main: false,
        turn: (0, 0),
    }
}

/// Unpacks an archive of code and hands it out as one source with many parts.
fn visit_archive(name: &str, data: &[u8], kind: Kind, visit: Visit) {
    const WANTED: [&str; 13] = [
        "class",
        "js",
        "mjs",
        "jsm",
        "html",
        "xhtml",
        "properties",
        "ftl",
        "dtd",
        "sql",
        "json",
        "md",
        "cjs",
    ];
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(data)) else {
        return;
    };
    let (mut all, mut inner) = (Vec::new(), Vec::new());
    for index in 0..archive.len() {
        let Ok(file) = archive.by_index(index) else {
            continue;
        };
        let Ok(path) = file.name().map(|n| n.into_owned()) else {
            continue;
        };
        let lower = path.to_ascii_lowercase();
        if lower.ends_with("pom.properties") {
            let mut text = Vec::new();
            if file.take(1024 * 1024).read_to_end(&mut text).is_ok() {
                visit(source(&format!("{name}/{path}"), Kind::Data, &text));
            }
            continue;
        }
        if !WANTED.contains(&crate::identify::extension(&lower).as_str()) {
            continue;
        }
        // Firefox's own tools for web developers, not the app's.
        if lower.contains("/devtools/") {
            continue;
        }
        // Other languages repeat the same texts.
        if lower.contains("/locale/") && !lower.contains("en-us") {
            continue;
        }
        let left = MAX_UNPACKED.saturating_sub(all.len() as u64);
        let start = all.len();
        if left == 0 {
            break;
        }
        if file.take(left).read_to_end(&mut all).is_err() {
            all.truncate(start);
            continue;
        }
        inner.push((path, start, all.len()));
        // So that a text can't run on into the next file.
        all.push(0);
    }
    if !inner.is_empty() {
        visit(Source {
            name,
            kind,
            data: &all,
            inner,
            foreign: false,
            main: false,
            turn: (0, 0),
        });
    }
}

/// Reads the list at the start of an Electron archive. The files after it are
/// not compressed.
fn asar_files(data: &[u8]) -> Option<Vec<(String, usize, usize)>> {
    let number = |at: usize| -> Option<usize> {
        let bytes = data.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    };
    if number(0)? != 4 {
        return None;
    }
    let base = number(4)?.checked_add(8)?;
    let list = data.get(16..16usize.checked_add(number(12)?)?)?;
    // serde_json refuses lists that are nested too deeply.
    let list: Value = serde_json::from_slice(list).ok()?;
    let mut files = Vec::new();
    let mut waiting = vec![(String::new(), &list["files"])];
    while let Some((folder, entries)) = waiting.pop() {
        for (name, entry) in entries.as_object().into_iter().flatten() {
            let path = format!("{folder}{name}");
            if entry["files"].is_object() {
                waiting.push((format!("{path}/"), &entry["files"]));
            } else if let (Some(offset), Some(size)) = (
                entry["offset"].as_str().and_then(|o| o.parse().ok()),
                entry["size"].as_u64(),
            ) && let Some(start) = base.checked_add(offset)
                && let Some(end) = start.checked_add(size as usize)
                && end <= data.len()
            {
                files.push((path, start, end));
            }
        }
    }
    files.sort_by_key(|f| f.1);
    Some(files)
}

fn visit_apk(data: &[u8], visit: Visit) {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(data)) else {
        return;
    };
    let mut left = MAX_UNPACKED;
    for index in 0..archive.len() {
        let Ok(file) = archive.by_index(index) else {
            continue;
        };
        let Ok(name) = file.name().map(|n| n.into_owned()) else {
            continue;
        };
        if name.ends_with("libraries/dependencies.pb") {
            let mut list = Vec::new();
            if file.take(MAX_LIST).read_to_end(&mut list).is_ok() {
                let list = crate::apk::bundle_libraries(&list).join("\n");
                visit(source(
                    &name,
                    Kind::Packages("Android library"),
                    list.as_bytes(),
                ));
            }
            continue;
        }
        // In an app bundle all of this is in the folder of the app's main part.
        let short = name.strip_prefix("base/").unwrap_or(&name);
        let short = short.strip_prefix("root/").unwrap_or(short);
        let kind = if name.ends_with(".dex") {
            Kind::Program { dotnet: false }
        } else if short.starts_with("assets/") && (name.ends_with(".js") || name.ends_with(".html"))
        {
            Kind::Web
        } else if short.starts_with("META-INF/") && name.ends_with(".version") {
            Kind::Data
        } else {
            continue;
        };
        let mut content = Vec::new();
        if file.take(left).read_to_end(&mut content).is_err() {
            continue;
        }
        left -= content.len() as u64;
        visit(source(&name, kind, &content));
    }
}

/// Whether a file such as `readme-german.txt` or `readme.zh-cn.md` is in another
/// language than English.
fn is_translated(name: &str) -> bool {
    const LANGUAGES: &str = " arabic basque brazilian bulgarian catalan chinese chinesesimplified \
        chinesetraditional corsican croatian czech danish dutch estonian finnish french galician \
        german greek hebrew hindi hungarian indonesian italian japanese korean latvian lithuanian \
        koreana latam norwegian persian pirate polish portuguese romanian russian schinese serbian \
        slovak slovenian spanish swedish tchinese thai turkish ukrainian vietnamese \
        ar bg br ca cn cs da de el es et eu fa fi fr gl he hi hr hu id it ja jp ko kr lt lv nl no \
        pl pt ro ru sk sl sr sv th tr tw ua uk vi zh ";
    let mut words = name.split(['.', '-', '_', ' ']).skip(1);
    words.any(|word| !word.is_empty() && LANGUAGES.contains(&format!(" {word} ")))
}

/// Whether the name of a text file ends with another language: `ui_german.txt`.
/// Short codes don't count here, because `who_is_it.txt` may well be English.
fn ends_with_a_language(name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let last = stem.rsplit_once(['-', '_', '.']).map(|(_, last)| last);
    // `App.ar-SA.pri` names the region too.
    let whole = stem.rsplit_once('.').map(|(_, last)| last);
    last.is_some_and(|word| word.len() > 3 && is_translated(&format!("x.{word}")))
        || whole.is_some_and(|w| {
            w.contains(['-', '_']) && is_language_code(w) && !w.eq_ignore_ascii_case("en-us")
        })
}

/// An Electron archive for tests: a list, then the files one after another.
#[cfg(test)]
pub fn build_asar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut list = serde_json::json!({ "files": {} });
    let mut content = Vec::new();
    for (path, data) in files {
        let mut place = &mut list;
        for part in path.split('/') {
            place = &mut place["files"][part];
        }
        *place = serde_json::json!({ "size": data.len(), "offset": content.len().to_string() });
        content.extend_from_slice(data);
    }
    let list = list.to_string();
    let padded = list.len().div_ceil(4) * 4;
    let mut out = Vec::new();
    for number in [4, padded + 8, padded + 4, list.len()] {
        out.extend_from_slice(&(number as u32).to_le_bytes());
    }
    out.extend_from_slice(list.as_bytes());
    out.resize(16 + padded, 0);
    out.extend_from_slice(&content);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_readmes_and_those_of_examples_stay_out() {
        let dir = tempfile::tempdir().unwrap();
        let options = crate::Options::default();
        let limits = folder::Limits::default();
        let report = folder::scan_folder(dir.path(), &options, &limits, &|_, _| {}).unwrap();
        let kind = |path: &str| choose(path, &report, false);
        for own in [
            "README.md",
            "Docs/ReadMe.txt",
            "readme-first.txt",
            "README.en.md",
        ] {
            assert_eq!(kind(own), Some(Kind::Readme), "{own}");
        }
        for other in [
            "Docs/ReadMe-German.txt",
            "README.zh-CN.md",
            "Examples/Readme.txt",
        ] {
            assert_eq!(kind(other), None, "{other}");
        }
    }

    #[test]
    fn texts_named_after_another_language_are_left_out() {
        let kind = |path: &str| choose(path, &FolderReport::default(), false);
        for own in ["public/ui_english.txt", "who_is_it.txt", "polish.txt"] {
            assert_eq!(kind(own), Some(Kind::Text), "{own}");
        }
        for other in [
            "public/ui_german.txt",
            "public/ui_pirate.txt",
            "help-thai.md",
        ] {
            assert_eq!(kind(other), None, "{other}");
        }
    }

    #[test]
    fn help_deep_inside_a_folder_is_left_out() {
        let kind = |path: &str| choose(path, &FolderReport::default(), false);
        assert_eq!(kind("a/b/c/d/e/help.txt"), Some(Kind::Text));
        assert_eq!(kind("a/b/c/d/e/f/help.txt"), None);
    }

    fn program(path: &str, product: &str, company: &str) -> folder::Program {
        serde_json::from_value(serde_json::json!({
            "path": path, "size": 1, "description": "", "sha256": "", "score": 0,
            "level": "low", "reason": null, "packed": false, "signed": null,
            "company": company, "product": product, "is_dotnet": false, "is_pyinstaller": false,
        }))
        .unwrap()
    }

    #[test]
    fn libraries_of_other_makers_are_foreign() {
        let report = FolderReport {
            programs: vec![
                program("engine.dll", "Notes Engine", "Example Ltd"),
                program("zip.dll", "Zip Library", "Somebody Else"),
                program("nameless.dll", "Zip Library", ""),
                program("same.dll", "Notes", "Somebody Else"),
                program("silent.dll", "", "Somebody Else"),
                program("tool.exe", "Zip Library", "Somebody Else"),
                program("bin/libdraw-1.0-0.dll", "", ""),
                program("bin/libdraw.dll", "", ""),
            ],
            ..FolderReport::default()
        };
        let guests = Guests {
            folders: Vec::new(),
            report: &report,
            main: Some(("notes".into(), "exampleltd".into())),
            names: Vec::new(),
            whole: Vec::new(),
            python: None,
        };
        let foreign = report.programs.iter().map(|p| &*p.path);
        let foreign: Vec<_> = foreign.filter(|p| guests.is_foreign(p)).collect();
        assert_eq!(
            foreign,
            ["zip.dll", "nameless.dll", "bin/libdraw-1.0-0.dll"]
        );
    }

    #[test]
    fn a_library_with_the_apps_first_name_is_its_own() {
        let report = FolderReport {
            logic: serde_json::from_value(serde_json::json!([
                {"path": "Garden.Launcher.exe", "points": 1, "reasons": []},
                {"path": "Microsoft.Tool.exe", "points": 1, "reasons": []},
            ]))
            .unwrap(),
            ..FolderReport::default()
        };
        let guests = Guests::new(&report, &[]);
        assert!(guests.has_own_name("Garden.dll"));
        assert!(guests.has_own_name("Garden.Core.dll"));
        assert!(!guests.has_own_name("Microsoft.Extensions.dll"));
        assert!(!guests.has_own_name("Zip.dll"));
    }

    #[test]
    fn a_whole_program_by_others_is_told_from_the_app() {
        let report = FolderReport {
            logic: serde_json::from_value(serde_json::json!([
                {"path": "Garden.exe", "points": 1, "reasons": []},
            ]))
            .unwrap(),
            programs: vec![
                program("Garden.exe", "Garden", "Ann's Tools"),
                program("term/Shell.exe", "Shell", "Joe"),
                program("bin/Helper.exe", "Helper", "Ann's Tools"),
                program("bin/GardenSync.exe", "Sync", "Joe"),
            ],
            ..FolderReport::default()
        };
        let guests = Guests::new(&report, &[]);
        assert!(guests.is_foreign("term/Shell.exe"));
        assert!(!guests.is_foreign("bin/Helper.exe"));
        assert!(!guests.is_foreign("Garden.exe"));
    }

    #[test]
    fn labels_in_english_are_found() {
        assert!(is_english_json("config/languages/en.json"));
        assert!(is_english_json("resources/i18n/en_us.json"));
        assert!(!is_english_json("config/languages/de.json"));
        assert!(!is_english_json("config/en.json"));
        assert!(!is_english_json("node_modules/dates/locale/en.json"));
    }

    #[test]
    fn an_apps_own_python_code_is_told_from_pythons() {
        let report = FolderReport {
            logic: serde_json::from_value(serde_json::json!([
                {"path": "garden.exe", "points": 1, "reasons": []},
            ]))
            .unwrap(),
            ..FolderReport::default()
        };
        let entry = |relative: &str| folder::Entry {
            path: relative.into(),
            relative: relative.to_owned(),
            size: 1,
            online_only: false,
        };
        let python = ["lib/encodings/__init__.pyc", "lib/email/guide.rst"];
        let mut files: Vec<_> = python.iter().map(|f| entry(f)).collect();
        // Without code under the app's name, nobody can tell which is which.
        assert!(!Guests::new(&report, &files).is_pythons(python[1]));
        files.push(entry("lib/garden/garden.pyc"));
        let guests = Guests::new(&report, &files);
        assert!(guests.is_pythons(python[1]));
        assert!(!guests.is_pythons("garden.exe"));
        assert!(guests.is_foreign("lib/libaom.dll"));
        assert!(!guests.is_foreign("garden.exe"));
        assert!(guests.is_own_python("lib/garden/garden.pyc"));
        assert!(!guests.is_own_python("lib/json/garden.pyc"));
        assert!(guests.has_own_labels("share/locale/de/LC_MESSAGES/garden.mo"));
        assert!(!guests.has_own_labels("share/locale/de/LC_MESSAGES/gtk30.mo"));
    }

    #[test]
    fn only_the_newest_copy_of_an_app_is_described() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        for (name, age) in [("app-1", 500), ("app-2", 100)] {
            let relative = format!("{name}/resources/app.asar");
            let path = dir.path().join(&relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let file = std::fs::File::create(&path).unwrap();
            let time = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            file.set_modified(time).unwrap();
            files.push(folder::Entry {
                path,
                relative,
                size: 0,
                online_only: false,
            });
        }
        assert_eq!(old_versions(&files), ["app-1/"]);
        assert!(old_versions(&files[..1]).is_empty());
    }

    #[test]
    fn names_inside_zip_files_with_another_ending_are_read() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        for relative in ["loc/en/loc.archive", "loc/de/loc.archive", "plain.archive"] {
            let path = dir.path().join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut data = b"no archive, only a long text. ".repeat(9);
            if relative.starts_with("loc") {
                let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
                let options = zip::write::SimpleFileOptions::default();
                writer.start_file("howtoplay_pyramid.bin", options).unwrap();
                writer.write_all(b"text").unwrap();
                data = writer.finish().unwrap().into_inner();
            }
            std::fs::write(&path, &data).unwrap();
            files.push(folder::Entry {
                path,
                relative: relative.to_owned(),
                size: data.len() as u64,
                online_only: false,
            });
        }
        assert_eq!(
            packed_names(&files),
            ["loc/en/loc.archive/howtoplay_pyramid.bin"]
        );
    }

    #[test]
    fn language_files_inside_an_app_are_recognised() {
        let file = |name: &str| (name.to_owned(), 0, 0);
        let mut list: Vec<_> = [
            "en-DgG1z_Jc",
            "te--JqvvPL1",
            "fr-CA-DvnMEYWw",
            "zh-Hant-CgLeWZmx",
            "de",
            "pt-BR",
        ]
        .iter()
        .map(|n| file(&format!("build/{n}.js")))
        .collect();
        list.push(file("build/main-B4qvGjkf.js"));
        let found = languages(&list);
        let expected = ["en", "te", "fr-CA", "zh-Hant", "de", "pt-BR"].map(Some);
        assert_eq!(found[..6], expected);
        assert_eq!(found[6], None);
        assert!(languages(&list[..3]).iter().all(Option::is_none));
        assert!(is_translated_library("app/pt-BR/App.resources.dll"));
        assert!(!is_translated_library("app/en-US/App.resources.dll"));
    }

    #[test]
    fn java_archives_are_unpacked() {
        use std::io::Write;
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, text) in [
            ("a/Main.class", "first text"),
            ("logo.png", "no"),
            ("META-INF/maven/g/a/pom.properties", "artifactId=a"),
        ] {
            writer.start_file(name, options).unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        let data = writer.finish().unwrap().into_inner();
        let seen = std::sync::Mutex::new(Vec::new());
        visit_archive("app.jar", &data, Kind::Java, &|s| {
            let place = s.name_at(2);
            seen.lock().unwrap().push((s.kind, place, s.data.to_vec()));
        });
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, Kind::Data);
        assert_eq!(seen[1].1, "app.jar/a/Main.class");
        assert_eq!(seen[1].2, b"first text\0");
    }

    #[test]
    fn answers_come_in_the_order_of_the_files() {
        let mut taken = Vec::new();
        in_order(
            |s| s.name.to_owned(),
            |name| taken.push(name),
            |visit| {
                let turns = [
                    ("c", (0, 2)),
                    ("a", (0, 0)),
                    ("b1", (0, 1)),
                    ("b2", (0, 1)),
                    ("e", (1, 1)),
                    ("d", (1, 0)),
                ];
                for (name, turn) in turns {
                    visit(Source {
                        turn,
                        ..source(name, Kind::Data, b"")
                    });
                }
            },
        );
        assert_eq!(taken, ["a", "b1", "b2", "c", "d", "e"]);
    }

    #[test]
    fn electron_archives_name_their_files() {
        let data = build_asar(&[("main.js", b"hello"), ("lib/a.js", b"world")]);
        let source = source("app.asar", Kind::Web, &data);
        let at = memchr::memmem::find(&data, b"world").unwrap();
        assert_eq!(source.name_at(at), "app.asar/lib/a.js");
        assert_eq!(source.name_at(0), "app.asar");
        // Damaged lists are ignored instead of trusted.
        for broken in [
            &data[..20],
            b"\x04\0\0\0\xff\xff\xff\xff\0\0\0\0\xff\xff\xff\xff",
        ] {
            assert!(asar_files(broken).is_none());
        }
    }
}
