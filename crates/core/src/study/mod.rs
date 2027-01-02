//! Studies how an app is made: its libraries, features and parts, and what is
//! still unknown. It works from a finished scan and only reads files.

pub mod compare;
mod evidence;
pub mod features;
mod labels;
pub mod markdown;
mod package;
pub mod secrets;
mod slices;
pub(crate) mod sources;
pub mod steps;
mod texts;
pub mod whole;
mod windows;

#[doc(hidden)]
pub use texts::rows;

use crate::config::Config;
use crate::folder::{self, FolderReport, Runtime, is_common_library};
use crate::project::{self, Project};
use crate::report::{Level, Report};
use crate::tools::{Status, ToolReport, rea};
use evidence::{Finder, Found, known_license, same_library};
use features::Definition;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: &str = "basira.blueprint/2";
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
    /// What its source code says, when there is any.
    #[serde(default)]
    pub project: Option<Project>,
    /// Where the app says in its own words what it is.
    #[serde(default)]
    pub about: Vec<Part>,
    /// The website that its window shows, when it is little more than that.
    #[serde(default)]
    pub website: Option<String>,
    /// Words that it uses far more often than ordinary programs do.
    #[serde(default)]
    pub topics: Vec<Topic>,
    /// Some of its own texts, chosen because they hold those words.
    #[serde(default)]
    pub texts: Vec<Part>,
    /// What its buttons, menus and options say.
    #[serde(default)]
    pub orders: Vec<Part>,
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
    /// `window` or `terminal`, for the main program.
    #[serde(default)]
    pub interface: Option<String>,
    /// Names the app goes by, so that they can be left out of a prompt.
    #[serde(default)]
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    pub word: String,
    /// In how many different texts it appears.
    pub count: u32,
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
    /// The app's programs with what their maker says about each one.
    #[serde(default)]
    pub programs: Vec<Part>,
    /// Names of files and folders that say what the app is about.
    #[serde(default)]
    pub names: Vec<Part>,
    /// The parts its makers divided the code into, such as `reverseproxy`.
    #[serde(default)]
    pub modules: Vec<Part>,
    /// What is on each built-in window, such as "Add to archive: OK (button)".
    #[serde(default)]
    pub windows: Vec<Part>,
    /// What is in each menu, such as "File: Open, Save".
    #[serde(default)]
    pub menus: Vec<Part>,
    /// Web addresses that it answers itself, from its source code.
    #[serde(default)]
    pub routes: Vec<Part>,
    /// Tables of its database.
    #[serde(default)]
    pub tables: Vec<Part>,
    /// Settings that it reads from the environment.
    #[serde(default)]
    pub variables: Vec<Part>,
    /// Options for the command line, such as "--runs: How often to run it".
    #[serde(default)]
    pub options: Vec<Part>,
    /// What can be typed after the program's name, such as "backup".
    #[serde(default)]
    pub commands: Vec<Part>,
    /// Functions of a small language that it understands, such as "map(f)".
    #[serde(default)]
    pub functions: Vec<Part>,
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
    /// How to see that your own version works.
    #[serde(default)]
    pub check: String,
    pub certainty: Certainty,
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// `library`, `import`, `symbol`, `code`, `dotnet`, `capa`, `permission`, `file`,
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
        Subject::File(report, path) => (path, sources::visit_file(path, report, visit)),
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
    let (package, problems) = package::of(subject);
    let mut study = match &package {
        Some((package, report)) => {
            let mut study = study_one(package.subject(), definitions, deep)?;
            package.describe(&mut study, report);
            study
        }
        None => study_one(subject, definitions, deep)?,
    };
    study.unknowns.splice(0..0, problems);
    Ok(study)
}

fn study_one(subject: Subject, definitions: &[Definition], deep: bool) -> crate::Result<Study> {
    let finder = Finder::new(definitions)
        .map_err(|e| crate::config::ConfigError::Features(e.to_string()))?;
    let mut found = Found::default();
    let (names, notes) = sources::in_order(
        |source| finder.look(source),
        |new| found.merge(new),
        |look| visit(subject, look),
    )?;
    let is_source = matches!(subject, Subject::Folder(r) if r.project.is_some());
    for name in &names {
        if !is_source || !project::is_aside(name) {
            finder.file_name(name, &mut found);
        }
    }
    let guests = folder::bundled(names.iter().map(String::as_str));
    if let Subject::Folder(report) = subject {
        let is_pythons = sources::pythons_own(report, &names);
        found.paths.retain(|path| !is_pythons(path));
    }
    match subject {
        Subject::File(report, _) => from_report(report, definitions, &mut found),
        Subject::Folder(report) => from_folder(report, &guests, &mut found),
    }
    let tools = match subject {
        Subject::File(report, _) => &report.tools,
        Subject::Folder(report) => &report.tools,
    };
    from_rea(tools, &mut found);
    let packed = packed_names(tools);
    for name in &packed {
        finder.file_name(&format!("(packed inside)/{name}"), &mut found);
        let file = name.rsplit('/').next().unwrap_or(name);
        // The setup program's own helpers.
        if name.starts_with('$') && !name.starts_with("$INSTDIR") {
            continue;
        }
        if file.to_ascii_lowercase().ends_with(".dll") && !is_windows_library(file) {
            found.library(Library {
                name: file.to_owned(),
                version: None,
                license: known_license(file).map(|l| format!("usually {l}")),
                kind: "Program library".into(),
                place: format!("(packed inside)/{name}"),
            });
        }
    }
    // The readme at the top speaks for the whole project.
    found
        .about
        .sort_by_key(|a| (a.place.matches('/').count(), a.place.clone()));
    for text in descriptions(subject) {
        evidence::add(&mut found.about, text);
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
    let mut libraries = merge_versions(libraries);
    for library in libraries.iter_mut().filter(|l| l.license.is_none()) {
        let notice = found.notices.get(&library.name.to_lowercase());
        let usual = || evidence::usual_license(&library.kind, &library.name);
        library.license = notice
            .cloned()
            .or_else(|| Some(format!("usually {}", usual()?)));
    }
    libraries.sort_by_key(|l| (l.kind == "Part of Windows", l.name.to_lowercase()));
    sort_parts(&mut found.parts);
    let package = match subject {
        Subject::Folder(report) => sources::own_package(report, names.iter().map(String::as_str)),
        Subject::File(..) => None,
    };
    if let Some(package) = package {
        let inside = |n: &String| {
            let is_in = n.to_ascii_lowercase().starts_with(&package);
            is_in.then(|| n[package.len()..].to_owned())
        };
        found.paths = names.iter().filter_map(inside).collect();
    }
    // Names of libraries say nothing about the app.
    let bought: std::collections::HashSet<String> =
        libraries.iter().map(|l| l.name.to_lowercase()).collect();
    found.paths.retain(|path| {
        let file = path.rsplit('/').next().unwrap_or(path).to_lowercase();
        let stem = file.rsplit_once('.').map_or(&*file, |s| s.0);
        let is_dotnet = [
            "system.",
            "presentation",
            "microsoft.extensions.",
            "microsoft.web.",
        ];
        !bought.contains(stem)
            && !bought.contains(&file)
            && !folder::is_common_library(&file)
            && !is_dotnet.iter().any(|d| file.starts_with(d))
    });
    found.parts.names = texts::telling_names(&found.paths);
    let code: Vec<String> = found.code.iter().cloned().collect();
    found.parts.modules = texts::telling_names(&code);
    evidence::tidy_options(&mut found.parts.options);
    evidence::tidy_options(&mut found.parts.commands);
    if let Subject::Folder(report) = subject {
        found.parts.programs = programs(report, &guests);
        found.parts.programs.extend(add_ons(&found.paths));
    }
    Ok(Study {
        schema_version: SCHEMA_VERSION.to_owned(),
        basira_version: crate::version().to_owned(),
        website: (found.empty_window && !has_other_screens(&names))
            .then(|| website(&facts(subject).names, &found.parts.endpoints))
            .flatten(),
        facts: facts(subject),
        stack: stack(subject),
        features: collect(definitions, found.evidence, &libraries),
        libraries,
        project: match subject {
            Subject::Folder(report) => report.project.clone(),
            Subject::File(..) => None,
        },
        parts: found.parts,
        about: found.about,
        topics: found.texts.topics(),
        texts: found.texts.choose(),
        orders: found.texts.orders(),
        unknowns: unknowns(subject, deep, notes, &guests),
    })
}

/// The parts of an app that is made of many, each named after what it does:
/// `Garden.Plugin.TreeViewer.dll` and its neighbours.
fn add_ons(paths: &[String]) -> Vec<Part> {
    const LEAST: usize = 6;
    let mut groups: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        Default::default();
    for path in paths {
        let file = path.rsplit('/').next().unwrap_or(path);
        let Some(stem) = file.strip_suffix(".dll") else {
            continue;
        };
        if let Some((group, last)) = stem.rsplit_once('.')
            && last.len() > 2
            && last.starts_with(|c: char| c.is_ascii_uppercase())
        {
            groups.entry(group).or_default().insert(last);
        }
    }
    // `PDFViewer` is shown as `PDF Viewer`.
    let spaced = |name: &str| {
        let letters: Vec<char> = name.chars().collect();
        let mut out = String::new();
        for (i, c) in letters.iter().enumerate() {
            let small = |at: Option<&char>| at.is_some_and(|c| c.is_lowercase());
            let is_new = small(i.checked_sub(1).and_then(|b| letters.get(b)))
                || i > 0 && small(letters.get(i + 1));
            if c.is_uppercase() && is_new {
                out.push(' ');
            }
            out.push(*c);
        }
        out
    };
    groups.retain(|_, parts| parts.len() >= LEAST);
    groups
        .into_iter()
        .take(3)
        .map(|(group, parts)| {
            let parts: Vec<String> = parts.into_iter().take(40).map(spaced).collect();
            Part::seen(&format!("{group}, its parts: {}", parts.join(", ")), group)
        })
        .collect()
}

/// Whether an Electron app keeps its screens in a second archive or beside the
/// first one.
fn has_other_screens(names: &[String]) -> bool {
    let own = |n: &&String| !n.contains("node_modules/") && !n.contains("default_app");
    let archives = names.iter().filter(own).filter(|n| n.ends_with(".asar"));
    let pages = names.iter().filter(own).any(|n| n.ends_with("/index.html"));
    archives.count() > 1 || pages
}

/// The address that has the app's own name.
fn website(names: &[String], addresses: &[Part]) -> Option<String> {
    let names: Vec<String> = names.iter().map(|n| letters(n)).collect();
    let is_own = |address: &&Part| {
        let mut parts = address.name.rsplit('.');
        let (Some(end), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        let name = letters(name);
        name.len() >= 4
            && end.bytes().all(|b| b.is_ascii_lowercase())
            && names.iter().any(|n| n.starts_with(&name))
    };
    addresses.iter().find(is_own).map(|a| a.name.clone())
}

/// One line for each library, even when an app holds several versions of it.
fn merge_versions(list: Vec<Library>) -> Vec<Library> {
    let mut merged: std::collections::BTreeMap<(String, String), Library> = Default::default();
    for library in list {
        let key = (library.name.to_lowercase(), library.kind.clone());
        let Some(known) = merged.get_mut(&key) else {
            merged.insert(key, library);
            continue;
        };
        known.license = known.license.take().or(library.license);
        if let Some(new) = library.version {
            match &mut known.version {
                Some(old) if !old.split(", ").any(|v| v == new) => {
                    old.push_str(", ");
                    old.push_str(&new);
                }
                Some(_) => {}
                empty => *empty = Some(new),
            }
        }
    }
    merged.into_values().collect()
}

/// Programs that can be started, such as "VPNService.exe: Keeps the tunnel open".
fn programs(report: &FolderReport, guests: &[folder::Bundled]) -> Vec<Part> {
    let mut list: Vec<Part> = Vec::new();
    for program in &report.programs {
        let lower = program.path.to_ascii_lowercase();
        let file = program.path.rsplit('/').next().unwrap_or(&program.path);
        let own = lower.ends_with(".exe") && !guests.iter().any(|g| lower.starts_with(&g.folder));
        if !own || lower.contains("node_modules/") || list.iter().any(|p| p.name.starts_with(file))
        {
            continue;
        }
        let text = match program.about.as_deref().map(str::trim) {
            Some(about) if !about.is_empty() => format!("{file}: {about}"),
            _ => file.to_owned(),
        };
        list.push(Part::seen(&text, &program.path));
    }
    let main: Vec<&String> = report.logic.iter().map(|l| &l.path).collect();
    let main = |place: &String| main.contains(&place);
    // The main program first, then the ones that say something.
    list.sort_by_key(|p| {
        (
            !main(&p.place),
            folder::is_helper(
                &p.place
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_lowercase(),
            ),
            !p.name.contains(": "),
            p.place.matches('/').count(),
            p.name.to_lowercase(),
        )
    });
    list.truncate(40);
    list
}

/// What the makers wrote in the main program's own details.
fn descriptions(subject: Subject) -> Vec<Part> {
    let found = match subject {
        Subject::File(report, _) => report
            .structure
            .iter()
            .flat_map(|s| ["FileDescription", "Comments"].map(|k| s.version_info.get(k)))
            .flatten()
            .map(|text| (text.clone(), report.file.name.clone()))
            .collect(),
        Subject::Folder(report) => main_program(report)
            .and_then(|p| Some((p.about.clone()?, p.path.clone())))
            .into_iter()
            .chain(report.project.iter().filter_map(|p| p.about.clone()))
            .chain(
                report
                    .card
                    .iter()
                    .map(|c| (c.about.clone(), c.place.clone())),
            )
            .collect::<Vec<_>>(),
    };
    found
        .into_iter()
        .filter(|(text, place)| {
            // Some makers only write the name of the file here.
            let file = place.rsplit(['/', '\\']).next().unwrap_or(place);
            let stem = file.rsplit_once('.').map_or(file, |f| f.0);
            let text = text.trim().to_lowercase();
            let is_file = [".dll", ".exe"].iter().any(|end| text.ends_with(end));
            !text.is_empty() && text != stem.to_lowercase() && !(is_file && !text.contains(' '))
        })
        .map(|(text, place)| Part::seen(&text, &place))
        .collect()
}

/// The program that people start.
fn main_program(report: &FolderReport) -> Option<&folder::Program> {
    let logic = report.logic.iter();
    let own = |end: &str| {
        logic.clone().find_map(|l| {
            let fits = l.path.to_ascii_lowercase().ends_with(end);
            report.programs.iter().find(|p| fits && p.path == l.path)
        })
    };
    let named = || {
        // Such as Zotero\zotero.exe, when the code itself is in another file.
        let wanted = format!("{}.exe", report.name.to_lowercase());
        let mut programs = report.programs.iter();
        programs.find(|p| p.path.to_lowercase() == wanted)
    };
    let top = || {
        let programs = report.programs.iter();
        programs
            .filter(|p| !p.path.contains('/') && p.path.to_ascii_lowercase().ends_with(".exe"))
            .max_by_key(|p| p.size)
    };
    named()
        .or_else(|| own(".exe"))
        .or_else(top)
        .or_else(|| own(".dll"))
}

/// REA's answers about .NET programs, from a deep scan.
/// The files inside a setup file, when 7-Zip could list them.
fn packed_names(tools: &[ToolReport]) -> Vec<String> {
    let answer = tools.iter().find(|t| t.tool == "7zip");
    let files = answer.and_then(|t| t.data.as_ref()?["files"].as_array());
    let names = files.into_iter().flatten();
    names
        .filter_map(|n| n.as_str())
        // The tables of an MSI package are no files.
        .filter(|n| !n.starts_with(['!', '[']) && !n.starts_with("Binary."))
        .map(str::to_owned)
        .collect()
}

fn from_rea(tools: &[ToolReport], found: &mut Found) {
    let data = tools
        .iter()
        .filter(|t| t.tool == "rea_managed")
        .filter_map(|t| t.data.as_ref());
    for data in data {
        for r in data["references"].as_array().into_iter().flatten() {
            let Some(name) = r["name"].as_str() else {
                continue;
            };
            // These belong to .NET itself.
            let own = [
                "System",
                "Microsoft.CSharp",
                "Microsoft.Win32",
                "WindowsBase",
                "Presentation",
            ];
            if own.iter().any(|o| name.starts_with(o)) || matches!(name, "mscorlib" | "netstandard")
            {
                continue;
            }
            found.library(Library {
                name: name.to_owned(),
                version: r["version"].as_str().map(str::to_owned),
                license: None,
                kind: ".NET package".into(),
                place: "REA's list of references".into(),
            });
        }
        for screen in data["screens"].as_array().into_iter().flatten() {
            if let Some(name) = screen.as_str() {
                let part = Part::seen(name, "REA's list of .NET types");
                evidence::add(&mut found.parts.screens, part);
            }
        }
    }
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
    // These keep the order they have in their program.
    parts.windows.sort_by(|a, b| a.place.cmp(&b.place));
    parts.menus.sort_by(|a, b| a.place.cmp(&b.place));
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
                check: d.check.clone(),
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
        // Parts of the Mac or the iPhone itself.
        if library.starts_with("/System/Library/") || library.starts_with("/usr/lib/") {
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

fn from_folder(report: &FolderReport, guests: &[folder::Bundled], found: &mut Found) {
    for guest in guests {
        found.library(Library {
            name: guest.name.to_owned(),
            version: None,
            license: Some(format!("usually {}", guest.license)),
            kind: "Whole program inside".into(),
            place: guest.folder.clone(),
        });
    }
    for (name, path) in apple_parts(Path::new(&report.path)) {
        found.library(Library {
            license: known_license(&name).map(|l| format!("usually {l}")),
            name,
            version: None,
            kind: "Program library".into(),
            place: path,
        });
    }
    let own: Vec<&str> = report.logic.iter().map(|l| l.path.as_str()).collect();
    let own_part = OwnPart::new(report);
    for program in &report.programs {
        let lower = program.path.to_ascii_lowercase();
        let file = lower.rsplit('/').next().unwrap_or(&lower);
        let is_library = [".dll", ".node", ".pyd", ".so"]
            .iter()
            .any(|end| file.ends_with(end));
        if guests.iter().any(|g| lower.starts_with(&g.folder)) {
            continue;
        }
        // Windows' own small helper files would fill the list.
        if !is_library || own.contains(&&*program.path) || file.starts_with("api-ms-win") {
            continue;
        }
        let license = known_license(file).map(|l| format!("usually {l}"));
        if license.is_none() && own_part.fits(program) {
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
            license,
            kind: "Program library".into(),
            place: program.path.clone(),
        });
    }
}

/// Tells the app's own library files, such as `discord_voice.node`, from what it
/// got from others.
struct OwnPart {
    company: Option<String>,
    names: Vec<String>,
}

impl OwnPart {
    fn new(report: &FolderReport) -> Self {
        let main = |path: &str| report.programs.iter().find(|p| p.path == path);
        let mut companies = report.logic.iter().filter_map(|l| main(&l.path));
        // Microsoft makes many libraries that other apps use as well.
        let company = companies
            .find_map(|p| p.company.clone().filter(|c| !c.trim().is_empty()))
            .filter(|c| !c.to_lowercase().contains("microsoft"));
        let card = report.card.as_ref().map(|c| c.name.clone());
        let files = report.logic.iter().filter_map(|l| {
            let file = l.path.rsplit('/').next()?;
            Some(file.strip_suffix(".exe")?.to_owned())
        });
        let names = [Some(report.name.clone()), card].into_iter().flatten();
        let names = names.chain(files).map(|n| letters(&n));
        Self {
            company,
            names: names.filter(|n| n.len() >= 5).collect(),
        }
    }

    fn fits(&self, program: &folder::Program) -> bool {
        let file = letters(program.path.rsplit('/').next().unwrap_or_default());
        self.names.iter().any(|n| file.starts_with(n.as_str()))
            || self.company.is_some() && self.company == program.company
    }
}

fn letters(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Libraries that a Mac or iPhone app brings along: frameworks, and the folders
/// that Apple's tools make for the files of a Swift package.
fn apple_parts(folder: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let walk = walkdir::WalkDir::new(folder).max_depth(7).into_iter();
    for entry in walk.flatten().filter(|e| e.file_type().is_dir()).take(5000) {
        let name = entry.file_name().to_string_lossy();
        let library = if let Some(name) = name.strip_suffix(".framework") {
            name
        } else if let Some((package, _)) =
            name.strip_suffix(".bundle").and_then(|n| n.split_once('_'))
        {
            package
        } else {
            continue;
        };
        let path = entry.path().strip_prefix(folder).unwrap_or(entry.path());
        let path = path.to_string_lossy().replace('\\', "/");
        found.push((library.to_owned(), path));
    }
    found
}

fn signing(report: &Report) -> String {
    if let Some(signature) = &report.signature {
        return signature.sentence();
    }
    match report.structure.as_ref().and_then(|s| s.authenticode) {
        Some(true) => "It carries a digital signature. Basira could not ask Windows whether it is valid.",
        Some(false) => "It carries no signature inside the file. Windows' own files often have theirs in a separate list.",
        None => "Signing doesn't apply to this kind of file.",
    }
    .to_owned()
}

fn product(report: &Report) -> Option<&str> {
    let info = &report.structure.as_ref()?.version_info;
    Some(info.get("ProductName")?.as_str())
}

/// Tidies the names an app goes by, the longest first.
fn names<const N: usize>(list: [Option<&str>; N]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in list.into_iter().flatten().map(str::trim) {
        // Short or ordinary names would make holes in every sentence.
        let long = name.chars().filter(|c| c.is_alphanumeric()).count() >= 3;
        if long && !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.to_owned());
        }
    }
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    names
}

fn facts(subject: Subject) -> Facts {
    match subject {
        Subject::File(report, _) => Facts {
            name: report.file.name.clone(),
            description: report.identity.description.clone(),
            size: report.file.size,
            files: 1,
            signing: signing(report),
            interface: report.structure.as_ref().and_then(|s| s.interface.clone()),
            names: names([
                report.file.name.rsplit_once('.').map(|n| n.0),
                product(report),
            ]),
            score: report.score.value,
            level: report.score.level,
            reasons: report
                .score
                .reasons
                .iter()
                .map(|r| r.text.clone())
                .collect(),
            sha256: Some(report.hashes.sha256.clone()),
        },
        Subject::Folder(report) => {
            let signed = report.programs.iter().filter_map(|p| p.signed);
            let all = signed.clone().count();
            let worst = report.programs.first();
            Facts {
                name: report.name.clone(),
                description: match (&report.project, report.runtimes.first()) {
                    (Some(project), _) => source_description(project),
                    (_, Some(runtime)) => runtime.name.clone(),
                    _ => "Folder without programs".into(),
                },
                size: report.bytes,
                files: report.files,
                signing: match all {
                    0 => "It has no programs that could be signed.".into(),
                    _ => {
                        let valid = |p: &&folder::Program| p.trusted == Some(true);
                        format!(
                            "{} of {all} programs carry a digital signature, and Windows accepts the signature of {}.",
                            signed.filter(|s| *s).count(),
                            report.programs.iter().filter(valid).count(),
                        )
                    }
                },
                interface: main_program(report).and_then(|p| p.interface.clone()),
                names: names([
                    Some(&*report.name),
                    report.card.as_ref().map(|c| &*c.name),
                    report.project.as_ref().and_then(|p| p.name.as_deref()),
                    main_program(report).and_then(|p| p.product.as_deref()),
                    main_program(report)
                        .and_then(|p| p.path.rsplit('/').next()?.rsplit_once('.'))
                        .map(|n| n.0),
                ]),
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

fn source_description(project: &Project) -> String {
    let names: Vec<&str> = project.languages.iter().take(2).map(|l| &*l.name).collect();
    format!("Source code, mostly {}", names.join(" and "))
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
    for name in &i.built_with {
        add(name, "It has its marks inside.");
    }
    if i.is_pyinstaller {
        add("Python", "It was packed with PyInstaller.");
    }
    if i.opened.as_deref() == Some("Nuitka") {
        add("Python", "It was made into a program with Nuitka.");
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

fn unknowns(
    subject: Subject,
    deep: bool,
    notes: Vec<String>,
    guests: &[folder::Bundled],
) -> Vec<String> {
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
                let seen = match packed_names(&report.tools).len() {
                    0 => String::new(),
                    n => format!(" Only the names of {n} files inside are known."),
                };
                add(format!(
                    "This is an installer ({kind}). The app inside it is packed, so this mostly describes the installer.{seen} Study the installed app's folder instead."
                ));
            }
            if let Some(lock) = &report.identity.locked {
                add(format!(
                    "Its code is locked with {lock}, and only opens while the program runs. Basira never runs programs, so most of its features stay hidden. When you have the whole app, study its folder instead: the files next to a locked program are often open."
                ));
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
            let is_stub = |p: &folder::Program| p.path.ends_with("Microsoft.Apps.Stubs.dll");
            let says_so = |p: &folder::Program| {
                let about = p.about.as_deref().unwrap_or_default();
                report.bytes < 5_000_000
                    && (about.ends_with("Stub") || p.path.ends_with("Stub.exe"))
            };
            if report.programs.iter().any(|p| is_stub(p) || says_so(p)) {
                add("This is only a small placeholder from the Microsoft Store. The app itself is not on this computer yet, so there is almost nothing to study. Open the app once, let it install, then study it again.".into());
            }
            let locked = |p: &&folder::Program| p.locked.is_some();
            for program in report.programs.iter().filter(locked).take(10) {
                add(format!(
                    "The code of {} is locked with {}, and only opens while it runs. Basira read its windows, menus and details as far as they are open, and the other files as usual.",
                    program.path,
                    program.locked.as_deref().unwrap_or_default()
                ));
            }
            let packed = report.programs.iter().filter(|p| p.packed && !locked(p));
            (packed.map(|p| &*p.path).collect(), &report.tools)
        }
    };
    notes.into_iter().for_each(&mut add);
    if matches!(subject, Subject::Folder(_)) {
        for guest in guests {
            add(format!(
                "The folder {} holds a whole program by others: {}. Basira left it out of the features, because it can do much that the app may never use.",
                guest.folder.trim_end_matches('/'),
                guest.name
            ));
        }
    }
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
    let is_source = matches!(subject, Subject::Folder(r) if r.project.is_some());
    if is_source {
        add("Basira read the source code as text. It didn't build it, so it can't say whether it works or what it downloads while it is built.".into());
    } else if matches!(subject, Subject::Folder(_)) {
        add("capa and Detect It Easy only read single files. Drop the main program into Basira by itself for their answers.".into());
    }
    if !deep && !is_source {
        add(
            "Deep mode was off, so REA and the other slow tools did not read the code itself."
                .into(),
        );
    }
    add("Basira reads files without running them. Anything the app downloads, builds or decides while it runs is not visible.".into());
    if !is_source {
        add("Code made smaller for release loses its original names, so a feature can be there without a clue.".into());
    }
    list
}

/// The slow look at a whole folder: REA's overview, and its answers about the
/// app's own .NET program when there is one.
pub fn ask_rea_about_folder(report: &FolderReport, config: &Config) -> Vec<ToolReport> {
    let root = Path::new(&report.path);
    let dotnet = report.logic.iter().find_map(|l| {
        let mut programs = report.programs.iter();
        programs.find(|p| p.is_dotnet && p.path == l.path)
    });
    let mut answers = vec![rea::inspect_desktop_application(root, config)];
    answers.extend(dotnet.map(|p| rea::managed(&root.join(&p.path), config)));
    answers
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
        "7zip" => "7-Zip",
        "rea" => "REA",
        "rea_analyze" => "REA's deep analysis",
        "rea_desktop" => "REA's app overview",
        "rea_managed" => "REA's look at the .NET program",
        "kuna" => "Kuna",
        other => other,
    }
}

/// Looks for any text in names, libraries, functions and contents.
pub fn search(subject: Subject, text: &str) -> crate::Result<Vec<Hit>> {
    match package::of(subject).0 {
        Some((package, _)) => search_one(package.subject(), text),
        None => search_one(subject, text),
    }
}

fn search_one(subject: Subject, text: &str) -> crate::Result<Vec<Hit>> {
    let text = text.trim();
    if text.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let lower = text.to_lowercase();
    let fits = |t: &str| t.to_lowercase().contains(&lower);
    let hit = |kind: &str, text: &str, place: &str| Hit {
        kind: kind.to_owned(),
        text: text.chars().take(300).collect(),
        place: place.to_owned(),
    };
    let mut hits = Vec::new();
    if let Subject::File(report, _) = subject {
        let name = &report.file.name;
        if let Some(structure) = &report.structure {
            let libraries = structure.libraries.iter().filter(|l| fits(l));
            hits.extend(libraries.map(|l| hit("library", l, name)));
            let imports = structure.imports.groups.values().flatten();
            hits.extend(imports.filter(|i| fits(i)).map(|i| hit("import", i, name)));
        }
        let capa = capabilities(&report.tools).filter(|c| fits(c));
        hits.extend(capa.map(|c| hit("capa", c, name)));
        hits.truncate(MAX_HITS);
    }
    let Ok(matcher) = aho_corasick::AhoCorasick::builder()
        .ascii_case_insensitive(true)
        .build([text.as_bytes().to_vec(), evidence::wide(text)])
    else {
        return Ok(Vec::new());
    };
    let look = |source: &sources::Source| {
        let mut end = 0;
        let mut texts = Vec::new();
        for found in matcher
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
            let step = 1 + found.pattern().as_usize();
            let around = excerpt(source.data, found.start(), found.end(), step);
            texts.push(hit("text", &around, &source.name_at(found.start())));
        }
        texts
    };
    let take = |texts: Vec<Hit>| {
        let room = MAX_HITS - hits.len();
        hits.extend(texts.into_iter().take(room));
    };
    let (names, _) = sources::in_order(look, take, |look| visit(subject, look))?;
    let mut hits_so_far = Vec::new();
    for name in names.iter().filter(|n| fits(n)).take(50) {
        hits_so_far.push(Hit {
            kind: "file".into(),
            text: name.clone(),
            place: name.clone(),
        });
    }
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
