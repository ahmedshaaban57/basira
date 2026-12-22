//! Studies how an app is made: its libraries, features and parts, and what is
//! still unknown. It works from a finished scan and only reads files.

pub mod compare;
mod evidence;
pub mod features;
pub mod markdown;
mod sources;

use crate::config::Config;
use crate::folder::{self, FolderReport, Runtime, is_common_library};
use crate::report::{Level, Report};
use crate::tools::{Status, ToolReport, rea};
use evidence::{Finder, Found, known_license, same_library};
use features::Definition;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const SCHEMA_VERSION: &str = "basira.blueprint/1";
/// Most clues to keep for one feature.
const MAX_EVIDENCE: usize = 8;
const MAX_HITS: usize = 200;

/// What to study.
#[derive(Clone, Copy)]
pub enum Subject<'a> {
    /// A file's report, and where its bytes are.
    File(&'a Report, &'a Path),
    Folder(&'a FolderReport),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Study {
    pub schema_version: String,
    pub basira_version: String,
    pub facts: Facts,
    /// What the app is built on.
    pub stack: Vec<Runtime>,
    pub libraries: Vec<Library>,
    pub parts: Parts,
    pub features: Vec<Feature>,
    /// Sentences about what Basira could not see.
    pub unknowns: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Facts {
    pub name: String,
    pub description: String,
    pub size: u64,
    pub files: usize,
    pub signing: String,
    pub score: u32,
    pub level: Level,
    /// The sentences behind the score, most important first.
    #[serde(default)]
    pub reasons: Vec<String>,
    /// Only for single files.
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    pub name: String,
    pub version: Option<String>,
    /// `None` when the app doesn't state it.
    pub license: Option<String>,
    pub kind: String,
    pub place: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Parts {
    pub screens: Vec<Part>,
    pub services: Vec<Part>,
    pub tasks: Vec<Part>,
    pub files: Vec<Part>,
    pub registry: Vec<Part>,
    pub endpoints: Vec<Part>,
    pub formats: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub place: String,
    pub certainty: Certainty,
}

impl Part {
    fn seen(name: &str, place: &str) -> Self {
        Self {
            name: name.chars().take(300).collect(),
            place: place.to_owned(),
            certainty: Certainty::Seen,
        }
    }

    /// Text that looks like it, which the app may never use.
    fn guessed(name: &str, place: &str) -> Self {
        Self {
            certainty: Certainty::Guessed,
            ..Self::seen(name, place)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    Seen,
    Guessed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Feature {
    pub id: String,
    pub name: String,
    pub about: String,
    /// Open tools to make your own.
    pub build: String,
    pub certainty: Certainty,
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// `library`, `import`, `code`, `dotnet`, `capa`, `permission`, `file`,
    /// `resource` or `text`.
    pub kind: String,
    pub what: String,
    pub place: String,
    /// Plain text alone is weak: it can be there for another reason.
    pub strong: bool,
}

impl Evidence {
    fn strong(kind: &str, what: &str, place: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            what: what.chars().take(200).collect(),
            place: place.to_owned(),
            strong: true,
        }
    }
}

/// One place where a free search found its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    /// `library`, `import`, `capa`, `file` or `text`.
    pub kind: String,
    pub text: String,
    pub place: String,
}

/// Visits every source of the subject. Returns file names and notes.
fn visit(
    subject: Subject,
    visit: &(dyn Fn(sources::Source) + Sync),
) -> crate::Result<(Vec<String>, Vec<String>)> {
    let (path, result) = match subject {
        Subject::File(report, path) => (
            path,
            sources::visit_file(path, report, visit).map(|()| Default::default()),
        ),
        Subject::Folder(report) => (
            Path::new(&report.path),
            sources::visit_folder(report, visit),
        ),
    };
    result.map_err(|source| crate::Error::Read {
        path: path.to_owned(),
        source,
    })
}

pub fn study(subject: Subject, definitions: &[Definition], deep: bool) -> crate::Result<Study> {
    let finder = Finder::new(definitions)
        .map_err(|e| crate::config::ConfigError::Features(e.to_string()))?;
    let all = Mutex::new(Found::default());
    let (names, notes) = visit(subject, &|source| {
        let found = finder.look(&source);
        all.lock().unwrap_or_else(|e| e.into_inner()).merge(found);
    })?;
    let mut found = all.into_inner().unwrap_or_else(|e| e.into_inner());
    for name in &names {
        finder.file_name(name, &mut found);
    }
    match subject {
        Subject::File(report, _) => from_report(report, definitions, &mut found),
        Subject::Folder(report) => from_folder(report, &mut found),
    }
    let mut libraries: Vec<Library> = std::mem::take(&mut found.libraries).into_values().collect();
    // A wish such as ^1.2 adds nothing beside the version that is really there.
    let exact = |l: &Library| {
        let version = l.version.as_deref().unwrap_or_default();
        version.starts_with(|c: char| c == 'v' || c.is_ascii_digit())
    };
    let known: std::collections::HashSet<String> = libraries
        .iter()
        .filter(|l| exact(l))
        .map(|l| l.name.to_lowercase())
        .collect();
    libraries.retain(|l| exact(l) || !known.contains(&l.name.to_lowercase()));
    libraries.sort_by_key(|l| (l.kind == "Part of Windows", l.name.to_lowercase()));
    sort_parts(&mut found.parts);
    Ok(Study {
        schema_version: SCHEMA_VERSION.to_owned(),
        basira_version: crate::version().to_owned(),
        facts: facts(subject),
        stack: stack(subject),
        features: collect(definitions, found.evidence, &libraries),
        libraries,
        parts: found.parts,
        unknowns: unknowns(subject, deep, notes),
    })
}

/// Files are read several at a time, so the order in which parts arrive changes.
fn sort_parts(parts: &mut Parts) {
    for list in [
        &mut parts.screens,
        &mut parts.services,
        &mut parts.tasks,
        &mut parts.files,
        &mut parts.registry,
        &mut parts.endpoints,
        &mut parts.formats,
    ] {
        list.sort_by_key(|p| (p.certainty == Certainty::Guessed, p.name.to_lowercase()));
    }
}

fn collect(
    definitions: &[Definition],
    evidence: Vec<(usize, Evidence)>,
    libraries: &[Library],
) -> Vec<Feature> {
    let mut lists: Vec<Vec<Evidence>> = vec![Vec::new(); definitions.len()];
    for (feature, evidence) in evidence {
        lists[feature].push(evidence);
    }
    for (d, list) in definitions.iter().zip(&mut lists) {
        for library in libraries {
            if d.libraries
                .iter()
                .any(|clue| same_library(&library.name, clue))
            {
                let version = library.version.as_deref().unwrap_or_default();
                let what = format!("{} {version}", library.name);
                list.push(Evidence::strong("library", what.trim(), &library.place));
            }
        }
    }
    let mut features: Vec<Feature> = definitions
        .iter()
        .zip(lists)
        .filter(|(_, list)| !list.is_empty())
        .map(|(d, mut list)| {
            list.sort_by(|a, b| {
                (!a.strong, &a.kind, &a.what, &a.place)
                    .cmp(&(!b.strong, &b.kind, &b.what, &b.place))
            });
            // A borrowed function is also there as text. That is no second clue.
            let mut kept: Vec<Evidence> = Vec::new();
            for e in list {
                let again =
                    |k: &Evidence| k.what == e.what || evidence::same_function(&k.what, &e.what);
                let files = kept.iter().filter(|k| k.kind == "file").count();
                if !kept.iter().any(again) && (e.kind != "file" || files < 2) {
                    kept.push(e);
                }
            }
            let mut list = kept;
            let certainty = if list[0].strong {
                Certainty::Seen
            } else {
                Certainty::Guessed
            };
            list.truncate(MAX_EVIDENCE);
            Feature {
                id: d.id.clone(),
                name: d.name.clone(),
                about: d.about.clone(),
                build: d.build.clone(),
                certainty,
                evidence: list,
            }
        })
        .collect();
    features.sort_by_key(|f| f.certainty == Certainty::Guessed);
    features
}

/// Names of what capa recognised.
fn capabilities(tools: &[ToolReport]) -> impl Iterator<Item = &str> {
    tools
        .iter()
        .filter(|t| t.tool == "capa")
        .filter_map(|t| t.data.as_ref()?["capabilities"].as_array())
        .flatten()
        .filter_map(|c| c["name"].as_str())
}

fn is_windows_library(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    // The name comes from the file, so it must not point anywhere else.
    if lower.contains(['/', '\\', ':']) {
        return false;
    }
    std::env::var_os("SystemRoot")
        .is_some_and(|root| Path::new(&root).join("System32").join(lower).is_file())
}

fn from_report(report: &Report, definitions: &[Definition], found: &mut Found) {
    let name = &report.file.name;
    for capability in capabilities(&report.tools) {
        let lower = capability.to_lowercase();
        for (feature, d) in definitions.iter().enumerate() {
            if d.capa.iter().any(|c| lower.contains(&c.to_lowercase())) {
                found
                    .evidence
                    .push((feature, Evidence::strong("capa", capability, name)));
            }
        }
    }
    for library in report.structure.iter().flat_map(|s| &s.libraries) {
        // Windows splits its functions into dozens of lists with such names.
        if library.to_ascii_lowercase().starts_with("api-ms-win") {
            continue;
        }
        let windows = is_windows_library(library);
        found.library(Library {
            name: library.clone(),
            version: None,
            license: known_license(library)
                .filter(|_| !windows)
                .map(|l| format!("usually {l}")),
            kind: if windows {
                "Part of Windows"
            } else {
                "Program library"
            }
            .to_owned(),
            place: name.clone(),
        });
    }
    let Some(apk) = &report.apk else { return };
    for permission in &apk.permissions {
        let lower = permission.to_lowercase();
        for (feature, d) in definitions.iter().enumerate() {
            if d.permissions
                .iter()
                .any(|c| lower.contains(&c.to_lowercase()))
            {
                found
                    .evidence
                    .push((feature, Evidence::strong("permission", permission, name)));
            }
        }
    }
    for library in &apk.native_libs {
        let file = library.rsplit('/').next().unwrap_or(library);
        found.library(Library {
            name: file.to_owned(),
            version: None,
            license: known_license(file).map(|l| format!("usually {l}")),
            kind: "Android library".into(),
            place: library.clone(),
        });
    }
    let manifest = "AndroidManifest.xml";
    for activity in &apk.activities {
        evidence::add(&mut found.parts.screens, Part::seen(activity, manifest));
    }
    for service in &apk.services {
        evidence::add(&mut found.parts.services, Part::seen(service, manifest));
    }
}

fn from_folder(report: &FolderReport, found: &mut Found) {
    let own: Vec<&str> = report.logic.iter().map(|l| l.path.as_str()).collect();
    for program in &report.programs {
        let lower = program.path.to_ascii_lowercase();
        let file = lower.rsplit('/').next().unwrap_or(&lower);
        let is_library = [".dll", ".node", ".pyd", ".so"]
            .iter()
            .any(|end| file.ends_with(end));
        // Windows' own small helper files would fill the list.
        if !is_library || own.contains(&&*program.path) || file.starts_with("api-ms-win") {
            continue;
        }
        found.library(Library {
            name: program
                .path
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned(),
            version: program.version.clone(),
            license: known_license(file).map(|l| format!("usually {l}")),
            kind: "Program library".into(),
            place: program.path.clone(),
        });
    }
}

fn facts(subject: Subject) -> Facts {
    match subject {
        Subject::File(report, _) => Facts {
            name: report.file.name.clone(),
            description: report.identity.description.clone(),
            size: report.file.size,
            files: 1,
            signing: match report.structure.as_ref().and_then(|s| s.authenticode) {
                Some(true) => "It carries a digital signature. Basira doesn't check it.",
                Some(false) => "It carries no signature inside the file. Windows' own files often have theirs in a separate list.",
                None => "Signing doesn't apply to this kind of file.",
            }
            .to_owned(),
            score: report.score.value,
            level: report.score.level,
            reasons: report.score.reasons.iter().map(|r| r.text.clone()).collect(),
            sha256: Some(report.hashes.sha256.clone()),
        },
        Subject::Folder(report) => {
            let signed = report.programs.iter().filter_map(|p| p.signed);
            let all = signed.clone().count();
            let worst = report.programs.first();
            Facts {
                name: report.name.clone(),
                description: report
                    .runtimes
                    .first()
                    .map_or_else(|| "Folder without programs".into(), |r| r.name.clone()),
                size: report.bytes,
                files: report.files,
                signing: match all {
                    0 => "It has no programs that could be signed.".into(),
                    _ => format!(
                        "{} of {all} programs carry a digital signature. Basira doesn't check them.",
                        signed.filter(|s| *s).count()
                    ),
                },
                score: worst.map_or(0, |p| p.score),
                level: worst.map_or(Level::Low, |p| p.level),
                reasons: worst
                    .and_then(|p| Some(format!("{}: {}", p.path, p.reason.as_ref()?)))
                    .into_iter()
                    .collect(),
                sha256: None,
            }
        }
    }
}

fn stack(subject: Subject) -> Vec<Runtime> {
    let report = match subject {
        Subject::Folder(report) => return report.runtimes.clone(),
        Subject::File(report, _) => report,
    };
    let mut list = Vec::new();
    let mut add = |name: &str, why: &str| {
        list.push(Runtime {
            name: name.to_owned(),
            why: why.to_owned(),
        });
    };
    add(
        &report.identity.description,
        "This is the file's own format.",
    );
    let i = &report.identity;
    if i.is_electron {
        add(
            "Electron (a website packed as a desktop app)",
            "Its code archive, app.asar, is there.",
        );
    }
    if i.is_dotnet {
        add(".NET", "It holds .NET code.");
    }
    if i.is_pyinstaller {
        add("Python", "It was packed with PyInstaller.");
    }
    let has = |name: &str| {
        let libs = report.apk.iter().flat_map(|a| &a.native_libs);
        libs.into_iter().any(|l| l.ends_with(name))
    };
    if has("/libflutter.so") {
        add("Flutter", "It contains libflutter.so.");
    }
    if has("/libreactnativejni.so") || has("/libreactnative.so") {
        add("React Native", "It contains React Native's library.");
    }
    if has("/libunity.so") {
        add("Unity game engine", "It contains libunity.so.");
    }
    let die = report.tools.iter().find(|t| t.tool == "die");
    let items = die.and_then(|t| t.data.as_ref()?["items"].as_array());
    for item in items.into_iter().flatten() {
        if item["kind"] == "debug data" {
            continue;
        }
        if let Some(text) = item["text"].as_str() {
            add(
                text,
                match item["guess"].as_bool() {
                    Some(true) => "Detect It Easy guesses this.",
                    _ => "Detect It Easy recognised it.",
                },
            );
        }
    }
    list
}

fn unknowns(subject: Subject, deep: bool, notes: Vec<String>) -> Vec<String> {
    let mut list = Vec::new();
    let mut add = |text: String| list.push(text);
    let (packed, tools): (Vec<&str>, &[ToolReport]) = match subject {
        Subject::File(report, _) => {
            let packed =
                report.score.reasons.iter().any(|r| {
                    matches!(r.id.as_str(), "packed_code" | "packer_name" | "few_imports")
                });
            if report.file.truncated {
                add("The file is very large, so only its beginning was studied.".into());
            }
            if let Some(kind) = &report.identity.installer {
                add(format!(
                    "This is an installer ({kind}). The app inside it is packed, so this mostly describes the installer. Study the installed app's folder instead."
                ));
            }
            if report.identity.is_pyinstaller {
                add("The Python code inside is packed, so Basira didn't read it.".into());
            }
            for warning in report.apk.iter().flat_map(|a| &a.warnings) {
                add(warning.clone());
            }
            (
                packed.then_some(&*report.file.name).into_iter().collect(),
                &report.tools,
            )
        }
        Subject::Folder(report) => {
            report.notes.iter().for_each(|n| add(n.clone()));
            let packed = report.programs.iter().filter(|p| p.packed);
            (packed.map(|p| &*p.path).collect(), &report.tools)
        }
    };
    notes.into_iter().for_each(&mut add);
    if !packed.is_empty() {
        let names: Vec<&str> = packed.iter().take(10).copied().collect();
        let more = match packed.len() - names.len() {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        add(format!(
            "The code in these files looks packed, which hides what it does: {}{more}.",
            names.join(", ")
        ));
    }
    for tool in tools.iter().filter(|t| t.status != Status::Ok) {
        add(format!(
            "{} gave no answer: {}",
            tool_name(&tool.tool),
            tool.message
        ));
    }
    // A clean "no" and "nobody looked" are different things.
    if matches!(subject, Subject::Folder(_)) {
        add("capa and Detect It Easy only read single files. Drop the main program into Basira by itself for their answers.".into());
    }
    if !deep {
        add(
            "Deep mode was off, so REA and the other slow tools did not read the code itself."
                .into(),
        );
    }
    add("Basira reads files without running them. Anything the app downloads, builds or decides while it runs is not visible.".into());
    add("Code made smaller for release loses its original names, so a feature can be there without a clue.".into());
    list
}

/// The web code that REA can follow: an Electron archive, or a folder of code.
fn web_app(subject: Subject) -> Option<PathBuf> {
    match subject {
        Subject::File(report, path) => {
            let is_archive = report.file.name.to_ascii_lowercase().ends_with(".asar");
            is_archive.then(|| path.to_owned())
        }
        Subject::Folder(report) => {
            let root = Path::new(&report.path);
            let files = folder::walk(root, &folder::Limits::default(), &mut Vec::new());
            files
                .into_iter()
                .filter(|f| !f.online_only && f.relative.to_ascii_lowercase().ends_with(".asar"))
                .max_by_key(|f| f.size)
                .map(|f| f.path)
                .or_else(|| {
                    let app = root.join("resources").join("app");
                    app.join("package.json").is_file().then_some(app)
                })
        }
    }
}

/// Asks REA where a feature is in an app's web code. REA first reads the whole
/// app, which can take minutes; `cache` keeps that for the next question.
pub fn ask_rea(subject: Subject, words: &[String], cache: &Path, config: &Config) -> ToolReport {
    match web_app(subject) {
        Some(app) => rea::find_feature(&app, words, cache, config),
        None => ToolReport::new(
            "rea_trace",
            Status::Failed,
            "REA can only follow features in apps made of web code, such as Electron apps. This isn't one.",
        ),
    }
}

/// The words REA should look for: the ones on the list, or else a few clues.
pub fn rea_words(feature: &Definition) -> Vec<String> {
    let words = if feature.rea.is_empty() {
        &feature.code
    } else {
        &feature.rea
    };
    let tidy = |w: &String| w.trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
    words.iter().map(tidy).take(3).collect()
}

pub fn tool_name(id: &str) -> &str {
    match id {
        "die" => "Detect It Easy",
        "floss" => "FLOSS",
        "rea" => "REA",
        "rea_analyze" => "REA's deep analysis",
        "rea_desktop" => "REA's app overview",
        "kuna" => "Kuna",
        other => other,
    }
}

/// Looks for any text in names, libraries, functions and contents.
pub fn search(subject: Subject, text: &str) -> crate::Result<Vec<Hit>> {
    let text = text.trim();
    if text.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let lower = text.to_lowercase();
    let fits = |t: &str| t.to_lowercase().contains(&lower);
    let hits = Mutex::new(Vec::new());
    let put = |kind: &str, text: &str, place: &str| {
        let mut hits = hits.lock().unwrap_or_else(|e| e.into_inner());
        if hits.len() < MAX_HITS {
            hits.push(Hit {
                kind: kind.to_owned(),
                text: text.chars().take(300).collect(),
                place: place.to_owned(),
            });
        }
    };
    if let Subject::File(report, _) = subject {
        let name = &report.file.name;
        if let Some(structure) = &report.structure {
            let libraries = structure.libraries.iter().filter(|l| fits(l));
            libraries.for_each(|l| put("library", l, name));
            let imports = structure.imports.groups.values().flatten();
            imports
                .filter(|i| fits(i))
                .for_each(|i| put("import", i, name));
        }
        let capa = capabilities(&report.tools).filter(|c| fits(c));
        capa.for_each(|c| put("capa", c, name));
    }
    let Ok(matcher) = aho_corasick::AhoCorasick::builder()
        .ascii_case_insensitive(true)
        .build([text.as_bytes().to_vec(), evidence::wide(text)])
    else {
        return Ok(Vec::new());
    };
    let (names, _) = visit(subject, &|source| {
        let mut end = 0;
        for hit in matcher
            .find_iter(source.data)
            .filter(|h| {
                // Matches close together show the same piece of text.
                let new = h.start() >= end;
                if new {
                    end = h.end() + 80;
                }
                new
            })
            .take(20)
        {
            let step = 1 + hit.pattern().as_usize();
            let around = excerpt(source.data, hit.start(), hit.end(), step);
            put("text", &around, &source.name_at(hit.start()));
        }
    })?;
    let mut hits_so_far = Vec::new();
    for name in names.iter().filter(|n| fits(n)).take(50) {
        hits_so_far.push(Hit {
            kind: "file".into(),
            text: name.clone(),
            place: name.clone(),
        });
    }
    let mut hits = hits.into_inner().unwrap_or_else(|e| e.into_inner());
    hits.append(&mut hits_so_far);
    let order = ["library", "import", "capa", "file", "text"];
    hits.sort_by_key(|h| {
        (
            order.iter().position(|o| *o == h.kind),
            is_common_library(&h.place.to_lowercase()),
            h.place.clone(),
        )
    });
    hits.dedup();
    Ok(hits)
}

/// The match with some readable text around it. `step` is 2 for UTF-16.
fn excerpt(data: &[u8], start: usize, end: usize, step: usize) -> String {
    let readable = |at: usize| {
        data.get(at).is_some_and(|b| (0x20..0x7f).contains(b))
            && (step == 1 || data.get(at + 1) == Some(&0))
    };
    let mut from = start;
    while from >= step && start - from < 60 * step && readable(from - step) {
        from -= step;
    }
    let mut to = end;
    while to - end < 60 * step && readable(to) {
        to += step;
    }
    let bytes: Vec<u8> = data[from..to.min(data.len())]
        .iter()
        .step_by(step)
        .copied()
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests;
