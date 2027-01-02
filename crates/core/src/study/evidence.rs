//! Looks through the parts of an app for clues, libraries and places it uses.

use super::features::Definition;
use super::sources::{Kind, Source};
use super::texts::Texts;
use super::{Evidence, Library, Part, Parts};
use crate::report::StringKind;
use crate::{project, strings, structure};
use aho_corasick::AhoCorasick;
use rayon::prelude::*;
use regex::Regex;
use regex::bytes::Regex as Bytes;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

/// Most parts of one kind to keep.
const MAX_PARTS: usize = 150;
const MAX_LIBRARIES: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Where {
    /// Web code only.
    Code,
    /// A name inside a .NET program.
    Dotnet,
    /// A Windows function named in a program's text, which may call it later.
    Import,
    /// A name that a compiler left in a program or a Java class.
    Symbol,
    Anywhere,
}

struct Clue<'a> {
    feature: usize,
    place: Where,
    text: &'a str,
}

/// Everything one or more sources gave.
#[derive(Default)]
pub struct Found {
    pub evidence: Vec<(usize, Evidence)>,
    pub libraries: BTreeMap<(String, Option<String>), Library>,
    pub parts: Parts,
    pub texts: Texts,
    /// Names of the app's own files and folders.
    pub paths: Vec<String>,
    /// Its window has hardly any code of its own.
    pub empty_window: bool,
    /// Where the app says in its own words what it is.
    pub about: Vec<Part>,
    /// Licences from the lists of other people's packages that apps ship.
    pub notices: HashMap<String, String>,
    /// Paths of the app's own code that the compiler left in its programs.
    pub code: BTreeSet<String>,
}

impl Found {
    pub fn merge(&mut self, other: Self) {
        self.evidence.extend(other.evidence);
        for library in other.libraries.into_values() {
            self.library(library);
        }
        self.texts.merge(other.texts);
        self.paths.extend(other.paths);
        self.code.extend(other.code);
        self.empty_window |= other.empty_window;
        self.notices.extend(other.notices);
        other
            .about
            .into_iter()
            .for_each(|a| add(&mut self.about, a));
        let Parts {
            screens,
            services,
            tasks,
            files,
            registry,
            endpoints,
            formats,
            routes,
            tables,
            variables,
            options,
            commands,
            functions,
            // These are made at the end, from all sources together.
            programs: _,
            names: _,
            modules: _,
            windows,
            menus,
        } = other.parts;
        let mine = &mut self.parts;
        for (to, from) in [
            (&mut mine.screens, screens),
            (&mut mine.services, services),
            (&mut mine.tasks, tasks),
            (&mut mine.files, files),
            (&mut mine.registry, registry),
            (&mut mine.endpoints, endpoints),
            (&mut mine.formats, formats),
            (&mut mine.windows, windows),
            (&mut mine.menus, menus),
            (&mut mine.routes, routes),
            (&mut mine.tables, tables),
            (&mut mine.variables, variables),
            (&mut mine.options, options),
            (&mut mine.commands, commands),
            (&mut mine.functions, functions),
        ] {
            from.into_iter().for_each(|part| add(to, part));
        }
    }

    pub fn library(&mut self, library: Library) {
        let name = library.name.trim().to_lowercase();
        if name.is_empty() || name.len() > 200 || self.libraries.len() >= MAX_LIBRARIES {
            return;
        }
        let library = Library {
            version: library.version.as_deref().and_then(tidy_version),
            ..library
        };
        let key = (name, library.version.clone());
        let known = self.libraries.entry(key).or_insert_with(|| library.clone());
        known.license = known.license.take().or(library.license);
    }
}

/// The version alone. Some files put other words there, or a folder.
fn tidy_version(text: &str) -> Option<String> {
    let first = text.split_whitespace().next()?;
    let number = first.trim_start_matches(['v', '^', '~', '>', '<', '=']);
    number
        .starts_with(|c: char| c.is_ascii_digit())
        .then(|| first.to_owned())
}

pub fn add(list: &mut Vec<Part>, part: Part) {
    if list.len() < MAX_PARTS && !list.iter().any(|p| p.name.eq_ignore_ascii_case(&part.name)) {
        list.push(part);
    }
}

pub struct Finder<'a> {
    definitions: &'a [Definition],
    clues: Vec<Clue<'a>>,
    /// Which clue each pattern belongs to.
    patterns: Vec<usize>,
    matcher: AhoCorasick,
}

pub fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

impl<'a> Finder<'a> {
    pub fn new(definitions: &'a [Definition]) -> Result<Self, aho_corasick::BuildError> {
        let mut clues = Vec::new();
        for (feature, d) in definitions.iter().enumerate() {
            for (place, list) in [
                (Where::Code, &d.code),
                (Where::Dotnet, &d.dotnet),
                (Where::Import, &d.imports),
                (Where::Symbol, &d.symbols),
                (Where::Anywhere, &d.strings),
            ] {
                clues.extend(list.iter().map(|text| Clue {
                    feature,
                    place,
                    text,
                }));
            }
        }
        let (mut patterns, mut texts) = (Vec::new(), Vec::new());
        for (index, clue) in clues.iter().enumerate() {
            patterns.push(index);
            texts.push(clue.text.as_bytes().to_vec());
            if clue.place == Where::Anywhere {
                patterns.push(index);
                texts.push(wide(clue.text));
            }
        }
        let matcher = AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build(texts)?;
        Ok(Self {
            definitions,
            clues,
            patterns,
            matcher,
        })
    }

    pub fn look(&self, source: &Source) -> Found {
        let mut found = Found::default();
        match source.kind {
            Kind::Runtime => electron_version(source, &mut found),
            Kind::Data => {
                data_file(source.name, source.data, &mut found);
                self.permissions(source, &mut found);
            }
            Kind::Code(_) => {
                self.text(source, &mut found);
                web_code(source, &mut found);
                code_parts(source, &mut found);
                app_texts(source, &mut found);
            }
            Kind::Web => {
                for (name, start, end) in &source.inner {
                    let place = format!("{}/{name}", source.name);
                    data_file(&place, &source.data[*start..*end], &mut found);
                    if is_page(name) && !name.contains("node_modules/") {
                        add(&mut found.parts.screens, Part::seen(name, &place));
                    }
                    self.file_name(&place, &mut found);
                }
                if source.inner.is_empty() && is_page(source.name) {
                    let page = Part::seen(source.name, source.name);
                    add(&mut found.parts.screens, page);
                }
                self.text(source, &mut found);
                web_code(source, &mut found);
                app_texts(source, &mut found);
                found.empty_window = has_empty_window(source);
            }
            Kind::Java => {
                for (name, start, end) in &source.inner {
                    self.file_name(&format!("{}/{name}", source.name), &mut found);
                    if name.ends_with(".json") {
                        let place = format!("{}/{name}", source.name);
                        data_file(&place, &source.data[*start..*end], &mut found);
                    }
                }
                self.text(source, &mut found);
                java_libraries(source, &mut found);
                app_texts(source, &mut found);
            }
            Kind::Packages(kind) => {
                for name in String::from_utf8_lossy(source.data).lines() {
                    let file = name.rsplit('/').next().unwrap_or(name);
                    let (name, version) = file.split_once(' ').unwrap_or((file, ""));
                    found.library(Library {
                        name: name.to_owned(),
                        version: (!version.is_empty()).then(|| version.to_owned()),
                        license: None,
                        kind: kind.to_owned(),
                        place: source.name.to_owned(),
                    });
                }
            }
            Kind::Notice => notices(source.data, &mut found.notices),
            Kind::Readme => {
                found.about.extend(introduction(source));
                app_texts(source, &mut found);
            }
            Kind::Text => app_texts(source, &mut found),
            Kind::Labels => labels(source, &mut found),
            Kind::Completion => completion(source, &mut found.parts),
            Kind::Names => found.texts.read_names(source.data),
            Kind::Program { .. } => found = self.program(source),
        }
        found
    }

    /// What a phone app or a browser extension asks its user for.
    fn permissions(&self, source: &Source, found: &mut Found) {
        let name = source.name.to_ascii_lowercase();
        let lists = ["manifest.json", "androidmanifest.xml", "info.plist"];
        if !lists.iter().any(|l| name.ends_with(l)) {
            return;
        }
        let text = lossy(source.data).to_lowercase();
        for (feature, d) in self.definitions.iter().enumerate() {
            for clue in &d.permissions {
                if text.contains(&clue.to_lowercase()) {
                    let evidence = Evidence::strong("permission", clue, source.name);
                    found.evidence.push((feature, evidence));
                }
            }
        }
    }

    /// Clues of the kind `files`.
    pub fn file_name(&self, path: &str, found: &mut Found) {
        let lower = format!("/{}", path.to_lowercase());
        // Every Electron app has Chromium's own language files.
        if lower.ends_with(".pak") || lower.contains("node_modules/") {
            return;
        }
        if !by_others(&lower) && found.paths.len() < 200_000 {
            found.paths.push(path.to_owned());
        }
        for (feature, d) in self.definitions.iter().enumerate() {
            for clue in &d.files {
                let clue = clue.to_lowercase();
                let fits = if clue.ends_with('/') {
                    lower.contains(&clue)
                } else {
                    lower.ends_with(&clue)
                };
                if fits {
                    found
                        .evidence
                        .push((feature, Evidence::strong("file", path, path)));
                }
            }
        }
    }

    fn text(&self, source: &Source, found: &mut Found) {
        let data = source.data;
        let own_list = own_list(data);
        // The list of file names at the start of an archive is not code.
        let first = source.inner.first().map_or(0, |f| f.1);
        let look = |(from, piece): &(usize, &[u8])| {
            let mut done = vec![false; self.clues.len()];
            let mut evidence = Vec::new();
            for hit in self.matcher.find_overlapping_iter(*piece) {
                let index = self.patterns[hit.pattern().as_usize()];
                let (start, end) = (from + hit.start(), from + hit.end());
                if done[index] || start < first || own_list.contains(&start) {
                    continue;
                }
                if let Some(new) = self.judge(source, &self.clues[index], start, end) {
                    done[index] = true;
                    evidence.push((index, new));
                }
            }
            evidence
        };
        let pieces = strings::pieces(data, strings::NO_TEXT);
        let hits: Vec<_> = pieces.par_iter().map(look).collect();
        // The first place in the file counts.
        let mut done = vec![false; self.clues.len()];
        for (index, evidence) in hits.into_iter().flatten() {
            if !std::mem::replace(&mut done[index], true) {
                found.evidence.push((self.clues[index].feature, evidence));
            }
        }
    }

    /// Whether a clue at this place says something about the app.
    fn judge(&self, source: &Source, clue: &Clue, start: usize, end: usize) -> Option<Evidence> {
        let data = source.data;
        let whole = |function| is_whole_word(data, start, end, function);
        let (fits, kind, strong) = match (clue.place, source.kind) {
            (Where::Anywhere, _) => (true, "text", false),
            (Where::Code, Kind::Web) => (true, "code", true),
            (Where::Dotnet, Kind::Program { dotnet: true }) => (whole(false), "dotnet", true),
            (Where::Import, Kind::Program { .. }) => (whole(true), "text", false),
            (Where::Symbol, Kind::Program { .. } | Kind::Java) => (true, "symbol", true),
            (Where::Code, Kind::Code(l)) if project::is_web(l) => (true, "code", true),
            (Where::Dotnet, Kind::Code(l)) if project::is_dotnet(l) => {
                (whole(false), "dotnet", true)
            }
            // Python and scripts can call Windows functions too.
            (Where::Import, Kind::Code(_)) => (whole(true), "import", true),
            (Where::Symbol, Kind::Code(_)) => (true, "symbol", true),
            _ => (false, "", false),
        };
        // Source code also has remarks for people, which do nothing.
        if matches!(source.kind, Kind::Code(_)) && is_remark(data, start) {
            return None;
        }
        if !fits {
            return None;
        }
        let place = source.name_at(start);
        // What a bundled library could do says little about the app.
        if place.contains("node_modules/") {
            return None;
        }
        Some(Evidence {
            strong: strong && !source.foreign,
            ..Evidence::strong(kind, clue.text, &place)
        })
    }

    /// Reads a program. A large one takes seconds, so its parts are read at the
    /// same time and put together in this order.
    fn program(&self, source: &Source) -> Found {
        let (name, data) = (source.name, source.data);
        type Job<'a> = Box<dyn Fn(&mut Found) + Sync + 'a>;
        let mut jobs: Vec<Job> = vec![
            Box::new(|found| self.text(source, found)),
            Box::new(|found| self.structure(source, found)),
            Box::new(|found| compiled_libraries(source, found)),
        ];
        let own: [Job; 5] = [
            Box::new(|found| {
                let (windows, menus) = super::windows::read(data);
                for (texts, list) in [
                    (windows, &mut found.parts.windows),
                    (menus, &mut found.parts.menus),
                ] {
                    texts.iter().for_each(|text| {
                        let part = Part {
                            name: text.chars().take(700).collect(),
                            ..Part::seen("", name)
                        };
                        add(list, part);
                    });
                }
            }),
            Box::new(|found| {
                if !matches!(source.kind, Kind::Program { dotnet: true }) {
                    return;
                }
                let labels = super::labels::read(data);
                let long = |text: &String| Part {
                    name: text.chars().take(700).collect(),
                    ..Part::seen("", name)
                };
                let parts = &mut found.parts;
                let groups = labels.groups.iter().map(long);
                groups.for_each(|part| add(&mut parts.windows, part));
                let screens = labels.screens.iter().map(long);
                screens.for_each(|part| add(&mut parts.screens, part));
                let about = labels.about.iter().map(long);
                about.for_each(|part| add(&mut found.about, part));
            }),
            Box::new(|found| {
                found.code = own_code(data);
                if let Some(text) = said_in_help(name, data) {
                    add(&mut found.about, Part::seen(&text, name));
                }
            }),
            Box::new(|found| {
                if source.main {
                    help_text(source, &mut found.parts);
                    small_language(source, &mut found.parts);
                }
            }),
            Box::new(|found| {
                let kind = (false, source.main);
                let dotnet = matches!(source.kind, Kind::Program { dotnet: true });
                let clean = dotnet.then(|| super::labels::without_data(data)).flatten();
                let data = match &clean {
                    Some(clean) => clean.as_slice().into(),
                    None if dotnet => data.into(),
                    None => super::slices::apart(data),
                };
                let data = &*data;
                let own = match &clean {
                    None if !dotnet => super::slices::own_go_texts(source.data),
                    _ => None,
                };
                match own {
                    Some(own) => found.texts.read_own(&own, data, name, kind),
                    None => found.texts.read_as(data, name, kind, &mut HashSet::new()),
                }
            }),
        ];
        let texts: Job = Box::new(|found| {
            for item in &strings::extract(data, 5, 20_000).items {
                program_text(item.kind, &item.text, name, &mut found.parts);
            }
        });
        if !source.foreign {
            if !by_others(name) {
                jobs.extend(own);
            }
            jobs.push(texts);
        }
        let answers: Vec<Found> = jobs
            .par_iter()
            .map(|job| {
                let mut found = Found::default();
                job(&mut found);
                found
            })
            .collect();
        let mut all = Found::default();
        answers.into_iter().for_each(|found| all.merge(found));
        all
    }

    /// What the tables of a program say: borrowed functions and resources.
    fn structure(&self, source: &Source, found: &mut Found) {
        let (name, data) = (source.name, source.data);
        if let Some(structure) = structure::parse(data) {
            for import in structure.imports.groups.values().flatten() {
                let function = import.rsplit('!').next().unwrap_or(import);
                for (feature, d) in self.definitions.iter().enumerate() {
                    let on = |list: &[String]| list.iter().any(|c| same_function(function, c));
                    let strong = on(&d.imports);
                    if strong || on(&d.maybe) {
                        let evidence = Evidence {
                            // What another maker's library can do is only a hint.
                            strong: strong && !source.foreign,
                            ..Evidence::strong("import", function, name)
                        };
                        found.evidence.push((feature, evidence));
                    }
                }
                if function.starts_with("StartServiceCtrlDispatcher") {
                    let text = format!("{name} can run as a Windows service");
                    add(&mut found.parts.services, Part::seen(&text, name));
                }
            }
            let resources = structure.resources.by_type.iter();
            for (kind, count) in resources.filter(|_| !source.foreign) {
                for (feature, d) in self.definitions.iter().enumerate() {
                    if d.resources
                        .iter()
                        .any(|clue| clue.eq_ignore_ascii_case(kind))
                    {
                        found
                            .evidence
                            .push((feature, Evidence::strong("resource", kind, name)));
                    }
                }
                if kind == "dialog" {
                    let text = format!("{count} built-in dialog window(s) in {name}");
                    add(&mut found.parts.screens, Part::seen(&text, name));
                }
            }
        }
    }
}

/// Where Basira's own list of features sits, when it studies itself.
fn own_list(data: &[u8]) -> std::ops::Range<usize> {
    let mark = ["[[fea", "ture]]"].concat();
    let find = memchr::memmem::Finder::new(mark.as_bytes());
    match find.find_iter(data).count() {
        // Other people's lists look different, so a few of these mean nothing.
        0..30 => 0..0,
        _ => {
            let start = find.find(data).unwrap_or(0);
            let end = memchr::memmem::rfind(data, mark.as_bytes()).unwrap_or(start);
            start..end + 2000
        }
    }
}

/// Packages and add-ons that come along. They have a purpose of their own.
fn by_others(path: &str) -> bool {
    let path = format!("/{}", path.to_ascii_lowercase());
    [
        "/node_modules/",
        "/node_modules.asar.unpacked/",
        "extensions/",
        "/plugins/",
        "/gems/",
        "/site-packages/",
        "/share/man/",
        "/share/doc/",
    ]
    .iter()
    .any(|folder| path.contains(folder))
}

/// Texts of the app's own code, not of the packages it brings along.
fn app_texts(source: &Source, found: &mut Found) {
    let is_help = matches!(source.kind, Kind::Readme | Kind::Text);
    if source.foreign || !is_help && by_others(&format!("{}/", source.name)) {
        return;
    }
    // Many files start with the same licence, which counts once.
    let mut seen = HashSet::new();
    if source.inner.is_empty() {
        let is_help = matches!(source.kind, Kind::Readme | Kind::Text);
        found
            .texts
            .read_as(source.data, source.name, (is_help, source.main), &mut seen);
        return;
    }
    let languages = super::sources::languages(&source.inner);
    for ((name, start, end), language) in source.inner.iter().zip(languages) {
        let lower = name.to_ascii_lowercase();
        // The same texts again in other languages.
        let skip = language.is_some_and(|l| !l.starts_with("en"))
            || lower.contains("node_modules/")
            || lower.contains("licen")
            || JAVA.iter().any(|j| lower.starts_with(j.0));
        if !skip {
            let place = format!("{}/{name}", source.name);
            let kind = (language.is_some(), false);
            let data = &source.data[*start..*end];
            found.texts.read_as(data, &place, kind, &mut seen);
        }
    }
}

/// Whether an Electron app opens an address and brings no screens for it, so
/// that what people see comes from a website.
fn has_empty_window(source: &Source) -> bool {
    let read = |wanted: &str| {
        let file = source.inner.iter().find(|f| f.0 == wanted)?;
        serde_json::from_slice::<Value>(&source.data[file.1..file.2]).ok()
    };
    let package = read("package.json").unwrap_or_default();
    let main = package["main"].as_str().unwrap_or_default();
    let Some((folder, _)) = main.trim_start_matches("./").rsplit_once('/') else {
        return false;
    };
    let folder = format!("{folder}/");
    let (mut screens, mut opens) = (0, false);
    for (name, start, end) in &source.inner {
        let is_page = name.ends_with(".html");
        let is_code = name.ends_with(".js") || name.ends_with(".mjs");
        if name.starts_with("node_modules/") || !is_page && !is_code {
            continue;
        }
        if !name.starts_with(&folder) {
            screens += end - start;
        } else if is_page {
            // Screens and inner code share a folder, so sizes tell nothing.
            return false;
        } else {
            let data = &source.data[*start..*end];
            opens |= memchr::memmem::find(data, b"loadURL(").is_some();
        }
    }
    opens && screens < 60_000
}

/// Java packages that many apps contain: folder, name and licence.
const JAVA: [(&str, &str, &str); 16] = [
    ("org/bouncycastle/", "Bouncy Castle", "MIT"),
    ("com/google/gson/", "Gson", "Apache-2.0"),
    ("com/google/common/", "Guava", "Apache-2.0"),
    ("com/fasterxml/jackson/", "Jackson", "Apache-2.0"),
    ("com/formdev/flatlaf/", "FlatLaf", "Apache-2.0"),
    ("org/apache/commons/", "Apache Commons", "Apache-2.0"),
    ("org/apache/http/", "Apache HttpClient", "Apache-2.0"),
    ("org/apache/logging/", "Log4j", "Apache-2.0"),
    ("org/slf4j/", "SLF4J", "MIT"),
    ("okhttp3/", "OkHttp", "Apache-2.0"),
    ("io/netty/", "Netty", "Apache-2.0"),
    ("kotlin/", "Kotlin", "Apache-2.0"),
    ("org/python/", "Jython", "PSF-2.0"),
    ("org/jruby/", "JRuby", "EPL-2.0 and others"),
    ("org/eclipse/swt/", "SWT", "EPL-2.0"),
    ("javafx/", "JavaFX", "GPL-2.0 with the Classpath exception"),
];

fn java_libraries(source: &Source, found: &mut Found) {
    for (folder, name, license) in JAVA {
        if source.inner.iter().any(|f| f.0.starts_with(folder)) {
            found.library(Library {
                name: name.into(),
                version: None,
                license: Some(format!("usually {license}")),
                kind: "Java library".into(),
                place: source.name.to_owned(),
            });
        }
    }
}

/// Lines such as `ws 8.1.0 - MIT`, which many apps ship in one long file.
fn notices(data: &[u8], list: &mut HashMap<String, String>) {
    static LINE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?m-u)^(@?[A-Za-z0-9][A-Za-z0-9@/._-]{0,80}) v?\d[0-9A-Za-z.+-]* - ([A-Za-z0-9(][A-Za-z0-9 ().+-]{1,60}?)\r?$",
        )
    });
    for hit in LINE.captures_iter(data) {
        let license = lossy(&hit[2]);
        if !license.starts_with("SEE ") {
            list.entry(lossy(&hit[1]).to_lowercase()).or_insert(license);
        }
    }
}

fn is_remark(data: &[u8], at: usize) -> bool {
    let start = data[..at]
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |n| n + 1);
    let line = data[start..at].trim_ascii_start();
    ["//", "#", "*", "/*", "--", "<!--"]
        .iter()
        .any(|mark| line.starts_with(mark.as_bytes()))
}

/// Web addresses it answers, tables it keeps, settings and options it reads.
fn code_parts(source: &Source, found: &mut Found) {
    static ROUTE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r#"(?i-u)(?:[.@]|\b)(route|get|post|put|patch|delete|handlefunc|handle|(?:get|post|put|patch|delete|request)mapping|http(?:get|post|put|delete)|map(?:get|post|put|delete))\s*\(\s*(?:value\s*=\s*)?["'](/[A-Za-z0-9_/{}<>:.*-]{0,100})["']"#,
        )
    });
    static TABLE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r#"(?i-u)\bcreate\s+(?:virtual\s+)?table\s+(?:if\s+not\s+exists\s+)?["'`\[]?([A-Za-z_][A-Za-z0-9_.]{1,60})"#,
        )
    });
    static VARIABLE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r#"(?-u)(?:process\.env\.|import\.meta\.env\.|environ(?:\.get\(|\[)\s*["']|[gG]etenv\(\s*["']|LookupEnv\(\s*"|env::var(?:_os)?\(\s*"|GetEnvironmentVariable\(\s*")([A-Z][A-Z0-9_]{2,60})"#,
        )
    });
    static OPTION: LazyLock<Bytes> =
        LazyLock::new(|| pattern(r#"(?-u)["'](--[a-z][a-z0-9-]{1,40})["']"#));
    let parts = &mut found.parts;
    for (rule, list) in [
        (&*TABLE, &mut parts.tables),
        (&*VARIABLE, &mut parts.variables),
        (&*OPTION, &mut parts.options),
    ] {
        for hit in rule.captures_iter(source.data) {
            if !is_remark(source.data, hit.get(0).map_or(0, |m| m.start())) {
                add(list, Part::seen(&lossy(&hit[1]), source.name));
            }
        }
    }
    for hit in ROUTE.captures_iter(source.data) {
        let (verb, path) = (lossy(&hit[1]).to_ascii_uppercase(), lossy(&hit[2]));
        let verb = verb
            .trim_start_matches("HTTP")
            .trim_start_matches("MAP")
            .trim_end_matches("MAPPING");
        let name = match verb {
            "GET" | "POST" | "PUT" | "PATCH" | "DELETE" => format!("{verb} {path}"),
            _ => path,
        };
        add(&mut parts.routes, Part::seen(&name, source.name));
    }
}

/// The first real sentences of a readme file.
fn introduction(source: &Source) -> Option<Part> {
    if source.name.to_ascii_lowercase().ends_with(".html") {
        return None;
    }
    // Many a README is written partly as a web page.
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)<!--.*?-->|<(/?[A-Za-z][A-Za-z0-9]*)[^<>]*>")
            .expect("built-in pattern is valid")
    });
    static LINK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"!\[[^\]\n]*\]\([^)\n]*\)|\[([^\]\n]*)\]\([^)\n]*\)")
            .expect("built-in pattern is valid")
    });
    const LINKED: char = '\u{1}';
    let text = String::from_utf8_lossy(&source.data[..source.data.len().min(20_000)]);
    let text = TAG.replace_all(&text, |tag: &regex::Captures| {
        let is_link = tag.get(1).is_some_and(|t| t.as_str() == "a");
        if is_link {
            LINKED.to_string()
        } else {
            String::new()
        }
    });
    // Adverts, menus and thanks have links, so those lines count only when
    // there are no others.
    let pick = |linked: bool| -> Vec<String> {
        text.lines()
            .filter(|l| (l.contains("](") || l.contains(LINKED)) == linked)
            .map(|l| LINK.replace_all(l, "$1").replace(LINKED, ""))
            .map(|l| {
                l.trim()
                    .trim_matches(['#', '=', '-', '*', '_', ' '])
                    .to_owned()
            })
            .filter(|l| !l.starts_with('<') && !l.starts_with('!'))
            .filter(|l| l.split_whitespace().count() >= 5 && !l.contains("://"))
            .filter(|l| !l.to_ascii_lowercase().contains("copyright"))
            .take(4)
            .collect()
    };
    let mut lines = pick(false);
    if lines.is_empty() {
        lines = pick(true);
    }
    (!lines.is_empty()).then(|| Part::seen(&lines.join(" "), source.name))
}

/// The licence that a package with this name normally has.
/// Made by `scripts/make_licences.py`.
pub fn usual_license(kind: &str, name: &str) -> Option<&'static str> {
    type List = (
        HashMap<&'static str, &'static str>,
        Vec<(&'static str, &'static str)>,
    );
    static KNOWN: LazyLock<HashMap<&str, List>> = LazyLock::new(|| {
        let mut all: HashMap<&str, List> = HashMap::new();
        for line in include_str!("licences.txt").lines() {
            let mut parts = line.splitn(3, ' ');
            let (Some(kind), Some(name), Some(license)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let list = all.entry(kind).or_default();
            match name.strip_suffix('*') {
                Some(start) => list.1.push((start, license)),
                None => drop(list.0.insert(name, license)),
            }
        }
        all
    });
    let kind = match kind {
        "Rust crate" => "rust",
        "Go module" => "go",
        "npm package" => "npm",
        ".NET package" => "net",
        "Java library" => "java",
        "Android library" => "android",
        "Python package" => "python",
        "Library file" => "dll",
        _ => return None,
    };
    let list = KNOWN.get(kind)?;
    let name = name.to_lowercase();
    // The longest start is the closest one.
    let start = || {
        let fitting = list.1.iter().filter(|(s, _)| name.starts_with(s));
        fitting.max_by_key(|(s, _)| s.len()).map(|(_, l)| *l)
    };
    list.0.get(&*name).copied().or_else(start)
}

fn is_page(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".html") || name.ends_with(".htm")
}

fn is_letter(b: Option<&u8>) -> bool {
    b.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn is_whole_word(data: &[u8], start: usize, end: usize, function: bool) -> bool {
    if start > 0 && is_letter(data.get(start - 1)) {
        return false;
    }
    let after = data.get(end);
    !is_letter(after)
        || (function && matches!(after, Some(b'A' | b'W')) && !is_letter(data.get(end + 1)))
}

/// Windows has two forms of many functions: one ends with A, the other with W.
pub fn same_function(function: &str, clue: &str) -> bool {
    function.eq_ignore_ascii_case(clue)
        || function
            .strip_suffix(['A', 'W'])
            .is_some_and(|f| f.eq_ignore_ascii_case(clue))
}

fn pattern(text: &str) -> Bytes {
    Bytes::new(text).expect("built-in pattern is valid")
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn electron_version(source: &Source, found: &mut Found) {
    static VERSION: LazyLock<Bytes> =
        LazyLock::new(|| pattern(r"(?-u)\b(Electron|Chrome)/(\d+\.\d+[0-9.]*)"));
    for hit in VERSION.captures_iter(source.data) {
        let (name, license) = match &hit[1] {
            b"Electron" => ("Electron", "MIT"),
            _ => ("Chromium", "BSD-3-Clause and others"),
        };
        found.library(Library {
            name: name.into(),
            version: Some(lossy(&hit[2])),
            license: Some(license.into()),
            kind: "App framework".into(),
            place: source.name.to_owned(),
        });
    }
}

/// Lists of packages: npm, .NET, Python and Android.
fn data_file(path: &str, data: &[u8], found: &mut Found) {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let root = [
        "package.json",
        "resources/app/package.json",
        "extension/package.json",
    ];
    let extension = name == "manifest.json" && lower.matches('/').count() <= 1;
    if root.contains(&&*lower) || lower.ends_with(".asar/package.json") || extension {
        let package = serde_json::from_slice::<Value>(data).unwrap_or_default();
        let text = package["description"].as_str().unwrap_or_default();
        if text.split_whitespace().count() > 1 && !text.starts_with("__MSG_") {
            add(&mut found.about, Part::seen(text, path));
        }
    }
    if name.ends_with(".nuspec") && !lower.contains('/') {
        static ABOUT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?s)<description>([^<]{1,500})</description>").expect("valid")
        });
        let text = lossy(data);
        let text = ABOUT
            .captures(&text)
            .map_or("", |c| c.get(1).map_or("", |t| t.as_str()));
        if text.split_whitespace().count() > 1 {
            add(&mut found.about, Part::seen(text.trim(), path));
        }
    }
    let mut put = |name: &str, version: Option<&str>, license: Option<String>, kind: &str| {
        found.library(Library {
            name: name.to_owned(),
            version: version
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty()),
            license: license.filter(|l| !l.trim().is_empty()),
            kind: kind.to_owned(),
            place: path.to_owned(),
        });
    };
    for (name, version, kind) in project::libraries(path, &lossy(data)) {
        put(&name, version.as_deref(), None, kind);
    }
    if name == "package.json" {
        let Ok(package) = serde_json::from_slice::<Value>(data) else {
            return;
        };
        if let Some((_, inside)) = path.rsplit_once("node_modules/") {
            // Only the package itself, not examples inside it.
            let depth = if inside.starts_with('@') { 2 } else { 1 };
            if inside.matches('/').count() == depth
                && let Some(name) = package["name"].as_str()
            {
                let license = npm_license(&package);
                put(name, package["version"].as_str(), license, "npm package");
            }
            return;
        }
        for (name, version) in package["dependencies"].as_object().into_iter().flatten() {
            put(name, version.as_str(), None, "npm package");
        }
    } else if name == "pom.properties" {
        let text = String::from_utf8_lossy(data);
        let get = |key: &str| {
            let lines = text.lines().filter_map(|l| l.split_once('='));
            lines.into_iter().find(|l| l.0 == key).map(|l| l.1.trim())
        };
        if let Some(id) = get("artifactId") {
            put(id, get("version"), None, "Java library");
        }
    } else if name.ends_with(".deps.json") {
        let Ok(list) = serde_json::from_slice::<Value>(data) else {
            return;
        };
        for (id, entry) in list["libraries"].as_object().into_iter().flatten() {
            if entry["type"] == "package"
                && let Some((name, version)) = id.split_once('/')
            {
                put(name, Some(version), None, ".NET package");
            }
        }
    } else if name == "metadata" {
        let text = String::from_utf8_lossy(data);
        // The headers end at the first empty line.
        let headers: Vec<(&str, &str)> = text
            .lines()
            .take_while(|l| !l.trim().is_empty())
            .filter_map(|l| l.split_once(": "))
            .collect();
        let get = |key: &str| headers.iter().find(|h| h.0 == key).map(|h| h.1);
        let license = get("License-Expression")
            .or(get("License"))
            .filter(|l| l.len() < 80)
            .or_else(|| {
                let class = headers.iter().find(|h| h.1.starts_with("License ::"))?.1;
                class.rsplit(":: ").next()
            });
        if let Some(name) = get("Name") {
            let license = license.map(str::to_owned);
            put(name, get("Version"), license, "Python package");
        }
        // A Python package on its own, not one that an app brings along.
        if lower.matches('/').count() == 1
            && let Some(summary) = get("Summary")
        {
            add(&mut found.about, Part::seen(summary, path));
        }
    } else if let Some(id) = name.strip_suffix(".version") {
        let version = String::from_utf8_lossy(data);
        let id = id.replacen('_', ":", 1);
        put(&id, version.lines().next(), None, "Android library");
    }
}

fn npm_license(package: &Value) -> Option<String> {
    let license = &package["license"];
    let text = license
        .as_str()
        .or(license["type"].as_str())
        .or(package["licenses"][0]["type"].as_str())?;
    Some(match text {
        // npm's word for "nobody else may use this".
        "UNLICENSED" => "closed source (UNLICENSED)".to_owned(),
        text => text.to_owned(),
    })
}

/// The start of a help text, up to the end of its first sentence.
fn meaning(text: &str) -> String {
    let text = text.trim().replace("''", "'");
    let end = [". ", "  ", "\n", "\r"].iter().filter_map(|e| text.find(e));
    let first = text[..end.min().unwrap_or(text.len())].trim_end_matches(['.', ';', ',']);
    if first.chars().count() <= 110 {
        return first.to_owned();
    }
    let cut: String = first.chars().take(110).collect();
    let at = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}...", &cut[..at])
}

fn with_meaning(name: &str, text: &str, place: &str) -> Part {
    let meaning = meaning(text);
    if meaning.is_empty() || meaning == name {
        return Part::seen(name, place);
    }
    Part::seen(&format!("{name}: {meaning}"), place)
}

/// Commands and options with their help, from scripts for PowerShell and fish.
fn completion(source: &Source, parts: &mut Parts) {
    static POWERSHELL: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?-u)CompletionResult\]::new\('((?:[^']|'')+)',[^\[\n]*\[CompletionResultType\]::(ParameterName|ParameterValue), *'((?:[^']|'')*)'",
        )
    });
    static FISH: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r#"(?m-u)^\s*complete\s[^\n]*?(?:-l|--long-option)[ =]([a-z][a-z0-9-]*)[^\n]*?\s(?:-d|--description)[ =]["']([^"'\n]*)["']"#,
        )
    });
    for hit in POWERSHELL.captures_iter(source.data) {
        let name = lossy(&hit[1]);
        let part = with_meaning(&name, &lossy(&hit[3]), source.name);
        if &hit[2] == b"ParameterValue" {
            add(&mut parts.commands, part);
        } else if name.starts_with("--") {
            add(&mut parts.options, part);
        }
    }
    for hit in FISH.captures_iter(source.data) {
        let name = format!("--{}", lossy(&hit[1]));
        add(
            &mut parts.options,
            with_meaning(&name, &lossy(&hit[2]), source.name),
        );
    }
}

/// What a Rust program says about itself in its help. The compiler puts that
/// sentence between the maker's address and the version, with nothing between.
fn said_in_help(name: &str, data: &[u8]) -> Option<String> {
    static ABOUT: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?-u)[A-Za-z0-9_.+-]+@[A-Za-z0-9-]+\.[A-Za-z0-9.-]+>([A-Z][ -;=?-~]{14,200}?)\d+\.\d+\.\d+",
        )
    });
    let Some(hit) = ABOUT.captures(data) else {
        return said_after_its_name(name, data)
            .or_else(|| said_twice(data))
            .or_else(|| said_before_version(data));
    };
    let text = lossy(&hit[1]);
    let text = text.trim();
    // Another maker's name can follow the first one.
    (text.contains(' ') && !text.contains('@')).then(|| text.to_owned())
}

/// Help often starts with the program's name: `tool - A faster way to dig`.
fn said_after_its_name(name: &str, data: &[u8]) -> Option<String> {
    let file = name.rsplit('/').next().unwrap_or(name);
    let stem = file.rsplit_once('.').map_or(file, |f| f.0).to_lowercase();
    if stem.len() < 2 {
        return None;
    }
    let start = format!("{stem} - ");
    memchr::memmem::find_iter(data, start.as_bytes()).find_map(|at| {
        let rest = &data[at + start.len()..];
        let size = rest
            .iter()
            .take(200)
            .position(|b| !(b' '..=b'~').contains(b))?;
        let text = lossy(&rest[..size]);
        let words = text.split(' ').count();
        let is_sentence = text.starts_with(|c: char| c.is_ascii_uppercase())
            && (4..30).contains(&words)
            && !text.contains(['%', '{', '=']);
        is_sentence.then(|| text.trim().to_owned())
    })
}

/// A Rust program has a short and a long text about itself. The long one often
/// starts with the short one, and the compiler puts both side by side.
fn said_twice(data: &[u8]) -> Option<String> {
    static START: LazyLock<Bytes> = LazyLock::new(|| pattern(r"(?-u)An? [a-z][ -~]{13}"));
    let mut from = 0;
    while let Some(hit) = START.find_at(data, from) {
        from = hit.start() + 1;
        let rest = &data[hit.start()..];
        let near = &rest[1..rest.len().min(200)];
        let Some(size) = memchr::memmem::find(near, hit.as_bytes()).map(|s| s + 1) else {
            continue;
        };
        let text = &rest[..size];
        let is_sentence = text.iter().all(|b| (b' '..=b'~').contains(b))
            && text.iter().filter(|b| **b == b' ').count() >= 3;
        if is_sentence && rest[size..].starts_with(text) {
            return Some(lossy(text).trim().to_owned());
        }
    }
    None
}

/// Without a maker's address, the version comes right after the sentence:
/// `Dig and water small gardens1.2.3`.
fn said_before_version(data: &[u8]) -> Option<String> {
    static ABOUT: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?-u)[a-z\x00]([A-Z][a-z]*(?:,? (?:[a-z]+|[A-Z]+[a-z]*)(?:[-/'][a-z]+)*){3,20})\.?\d{1,3}\.\d{1,3}\.\d{1,3}[^\d./-]",
        )
    });
    Some(lossy(&ABOUT.captures(data)?[1]))
}

/// The app's own words from its list of translations.
fn labels(source: &Source, found: &mut Found) {
    let json = super::labels::from_json(source.data).unwrap_or_default();
    let texts = super::labels::originals(source.data)
        .unwrap_or_else(|| json.iter().map(String::as_str).collect());
    let labels = super::labels::from_originals(&texts);
    let long = |text: &String| Part {
        name: text.chars().take(700).collect(),
        ..Part::seen("", source.name)
    };
    let groups = labels.groups.iter().map(long);
    groups.for_each(|part| add(&mut found.parts.windows, part));
    let about = labels.about.iter().map(long);
    about.for_each(|part| add(&mut found.about, part));
    // The line under a letter of a menu's label marks its key.
    let all = texts.join("\0").replace('_', "");
    let kind = (false, true);
    found
        .texts
        .read_as(all.as_bytes(), source.name, kind, &mut HashSet::new());
}

/// Options from the help that a program prints, and the commands of a Go
/// program, which has a function to set up each one.
fn help_text(source: &Source, parts: &mut Parts) {
    static OPTION: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?m-u)^[ \t]{1,10}(?:-[A-Za-z0-9?](?:, ?| +|/))?(--[a-z][a-z0-9-]{1,40})(?:[ =\[<][!-~]{1,30}){0,3}?(?:[ \t]{2,}|\t|: |\r?\n[ \t]{8,})([A-Za-z][\t -~]{7,300})",
        )
    });
    static COMMAND: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?-u)\bmain\.(?:[nN]ew([A-Z][A-Za-z0-9]{1,40}?)(?:Command|Cmd)|([a-z][A-Za-z0-9]{1,40}?)Cmd)[\x00.]",
        )
    });
    // The way Go's own tools write it: `-client`, and the meaning below it.
    static SHORT: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?m-u)^[ \t]{1,10}(-[a-z][a-z0-9-]{1,40})(?:[ =][A-Za-z<\[][!-~]{0,30})?\r?\n(?:[ ]{4,}|[ ]*\t[ \t]*)([A-Z][\t -~]{7,300})",
        )
    });
    // An example in the help, such as `$ tool -install`, with its meaning below.
    static EXAMPLE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(r"(?m-u)^[ \t]+\$ ([a-z][!-~]{1,30} [ -~]{1,80})\r?\n[ \t]+([A-Z][\t -~]{9,300})")
    });
    for hit in OPTION
        .captures_iter(source.data)
        .chain(SHORT.captures_iter(source.data))
    {
        let part = with_meaning(&lossy(&hit[1]), &lossy(&hit[2]), source.name);
        add(&mut parts.options, part);
    }
    for hit in EXAMPLE.captures_iter(source.data).take(8) {
        let part = with_meaning(&lossy(&hit[1]), &lossy(&hit[2]), source.name);
        add(&mut parts.commands, part);
    }
    if memchr::memmem::find(source.data, b"\xff Go buildinf:").is_none() {
        return;
    }
    for hit in COMMAND.captures_iter(source.data) {
        let name = hit.get(1).or(hit.get(2)).map(|m| lossy(m.as_bytes()));
        let mut words = String::new();
        let mut before = 'A';
        for c in name.unwrap_or_default().chars() {
            if c.is_ascii_uppercase() && !before.is_ascii_uppercase() {
                words.push(' ');
            }
            words.push(c.to_ascii_lowercase());
            before = c;
        }
        add(&mut parts.commands, Part::seen(&words, source.name));
    }
}

/// Functions of a small language that the program understands, such as
/// `def map(f): [.[] | f];`. The program defines them in that language itself.
fn small_language(source: &Source, parts: &mut Parts) {
    static WHOLE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(r"(?m-u)^def [a-z]\w*(?:\([^()\n]{1,80}\))?:[^\n]{1,300};[ \t\r]*$")
    });
    static NAME: LazyLock<Bytes> =
        LazyLock::new(|| pattern(r"(?m-u)^def ([a-z]\w{0,40})(\([^()\n]{1,80}\))?:"));
    // A line that ends with `;` is not Python. A few could be a coincidence.
    if WHOLE.find_iter(source.data).take(8).count() < 8 {
        return;
    }
    let mut seen = HashSet::new();
    for hit in NAME.captures_iter(source.data) {
        let name = lossy(&hit[1]);
        if seen.insert(name.clone()) {
            let inputs = hit.get(2).map_or(String::new(), |m| lossy(m.as_bytes()));
            let part = Part::seen(&format!("{name}{inputs}"), source.name);
            add(&mut parts.functions, part);
        }
    }
}

/// Keeps each option once, with its meaning when one place gives it.
pub fn tidy_options(list: &mut Vec<Part>) {
    let key = |part: &Part| part.name.split(": ").next().unwrap_or("").to_owned();
    let explained: HashSet<String> = list
        .iter()
        .filter(|p| p.name.contains(": "))
        .map(key)
        .collect();
    let all: HashSet<String> = list.iter().map(key).collect();
    let mut seen = HashSet::new();
    list.retain(|p| {
        let name = key(p);
        // `--no-color` says nothing new after `--color`, and every tool has a help.
        let opposite = name.strip_prefix("--no-").map(|n| format!("--{n}"));
        !opposite.is_some_and(|o| all.contains(&o))
            && !matches!(&*name, "--help" | "--version" | "help")
            && (p.name.contains(": ") || !explained.contains(&name))
            && seen.insert(name)
    });
}

/// The parts that the makers divided their code into. Go keeps the names of its
/// packages in a program, Rust and Flutter the paths of source files.
fn own_code(data: &[u8]) -> BTreeSet<String> {
    static GO: LazyLock<Bytes> =
        LazyLock::new(|| pattern(r"(?-u)\nmod\t([^\t\n]{3,200})\t[^\t\n]{2,80}"));
    static RUST: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(r"(?-u)(?:crates[/\\]([A-Za-z0-9_-]{2,40})[/\\])?src[/\\]([a-z0-9_/\\-]{2,80})\.rs")
    });
    static DART: LazyLock<Bytes> =
        LazyLock::new(|| pattern(r"(?-u)package:([a-z0-9_]{2,40})/([a-z0-9_/]{2,80})\.dart"));
    const MOST: usize = 5000;
    // Folders that only sort the code.
    let tidy = |path: &str| -> String {
        let path = path.replace('\\', "/");
        let parts = path.split('/').filter(|part| {
            !matches!(
                *part,
                "internal"
                    | "modules"
                    | "src"
                    | "pkg"
                    | "cmd"
                    | "mod"
                    | "lib"
                    | "main"
                    | "generated"
            )
        });
        parts.collect::<Vec<_>>().join("/")
    };
    let mut found = BTreeSet::new();
    if let Some(module) = GO.captures(data).map(|hit| hit[1].to_vec()) {
        let start = [&module[..], b"/"].concat();
        for at in memchr::memmem::find_iter(data, &start) {
            let rest = &data[at + start.len()..];
            let end = rest
                .iter()
                .take(100)
                .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-')));
            // A function follows the package: `caddyhttp/fileserver.(*FileServer)`.
            if let Some(end) = end.filter(|&e| e > 1 && rest[e] == b'.') {
                found.insert(tidy(&lossy(&rest[..end])));
            }
            if found.len() >= MOST {
                break;
            }
        }
    }
    for hit in RUST.captures_iter(data).take(100_000) {
        // Libraries stand in longer paths, such as `library/std/src/thread/mod.rs`.
        let start = hit.get(0).map_or(0, |m| m.start());
        if start > 0 && matches!(data[start - 1], b'/' | b'\\') {
            continue;
        }
        let part = hit.get(1).map(|m| lossy(m.as_bytes()) + "/");
        found.insert(tidy(&(part.unwrap_or_default() + &lossy(&hit[2]))));
        if found.len() >= MOST {
            break;
        }
    }
    let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for hit in DART.captures_iter(data).take(100_000) {
        let files = packages.entry(lossy(&hit[1])).or_default();
        files.insert(tidy(&lossy(&hit[2])));
    }
    packages.retain(|name, _| name != "flutter");
    // The app itself is the largest one. Its helpers start with the same word.
    if let Some((name, _)) = packages.iter().max_by_key(|p| p.1.len()) {
        let first = name.split('_').next().unwrap_or(name).to_owned();
        let own = packages
            .into_iter()
            .filter(|p| p.0.split('_').next() == Some(&first));
        found.extend(own.flat_map(|p| p.1).take(MOST));
    }
    found.remove("");
    found
}

fn compiled_libraries(source: &Source, found: &mut Found) {
    static CRATE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?-u)(?:index\.crates\.io|github\.com)-[0-9a-f]{16}[/\\]([A-Za-z0-9_-]{1,64}?)-(\d+\.\d+\.\d+[0-9A-Za-z.+-]*)[/\\]",
        )
    });
    static GO: LazyLock<Bytes> =
        LazyLock::new(|| pattern(r"(?-u)\ndep\t([^\t\n]{3,200})\t(v[^\t\n]{2,80})"));
    /// Packages every Android developer knows, by the names of their code.
    const ANDROID: [(&str, &str, &str); 12] = [
        ("Lokhttp3/", "OkHttp", "Apache-2.0"),
        ("Lretrofit2/", "Retrofit", "Apache-2.0"),
        ("Lcom/google/firebase/", "Firebase", "Apache-2.0"),
        (
            "Lcom/google/firebase/analytics/",
            "firebase-analytics",
            "closed source",
        ),
        (
            "Lcom/google/android/gms/",
            "Google Play services",
            "closed source",
        ),
        ("Lcom/facebook/react/", "React Native", "MIT"),
        ("Lio/flutter/", "Flutter", "BSD-3-Clause"),
        ("Lkotlin/", "Kotlin", "Apache-2.0"),
        ("Landroidx/compose/", "Jetpack Compose", "Apache-2.0"),
        ("Landroidx/room/", "Room (SQLite)", "Apache-2.0"),
        ("Lcom/bumptech/glide/", "Glide", "BSD and others"),
        ("Lio/realm/", "realm", "Apache-2.0"),
    ];
    for (rule, kind) in [(&*CRATE, "Rust crate"), (&*GO, "Go module")] {
        for hit in rule.captures_iter(source.data) {
            found.library(Library {
                name: lossy(&hit[1]),
                version: Some(lossy(&hit[2])),
                license: None,
                kind: kind.into(),
                place: source.name.to_owned(),
            });
        }
    }
    if source.name.ends_with(".dex") {
        for (code, name, license) in ANDROID {
            if memchr::memmem::find(source.data, code.as_bytes()).is_some() {
                found.library(Library {
                    name: name.into(),
                    version: None,
                    license: Some(format!("usually {license}")),
                    kind: "Android library".into(),
                    place: source.name.to_owned(),
                });
            }
        }
    }
}

/// The website in an address, unless nearly every program names it.
fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#', '"', '\'', ' ', '\\']).next()?;
    let host = host.rsplit('@').next()?.trim_end_matches(['.', ',', ')']);
    let bare = host.split(':').next()?;
    let is_name = bare
        .rsplit_once('.')
        .is_some_and(|(_, end)| end.len() >= 2 || bare.parse::<std::net::Ipv4Addr>().is_ok());
    let clean = host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b));
    let common = strings::is_common_url(&format!("://{bare}"));
    (clean && !common && (is_name || bare == "localhost")).then(|| host.to_ascii_lowercase())
}

fn web_code(source: &Source, found: &mut Found) {
    static URL: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(r"(?-u)\b(?:https?|wss?)://[A-Za-z0-9][A-Za-z0-9.-]{1,252}(?::\d{1,5})?")
    });
    // Comments that build tools keep, such as `/*! name v1.2.3 | MIT */`.
    static BANNER: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?-u)/\*(?:!|\*?\s*@license)[\s*]{0,20}(@?[A-Za-z][A-Za-z0-9@/._-]{1,40})\s+(?:- )?(?:version |v)?(\d+\.\d+(?:\.\d+)?[0-9A-Za-z.-]{0,20})([^\x00]{0,200})",
        )
    });
    static MODULE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(r"(?-u)node_modules/((?:@[a-z0-9][a-z0-9._-]{0,60}/)?[a-z0-9][a-z0-9._-]{0,60})/")
    });
    static LICENSE: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(
            r"(?-u)\b(MIT|Apache-2\.0|Apache License|BSD(?:-[23]-Clause)?|ISC|MPL-2\.0|LGPL|GPL)\b",
        )
    });
    static EXTENSIONS: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(r#"(?-u)extensions:\s?\[((?:\s?["'][A-Za-z0-9]{1,12}["'],?){1,40})"#)
    });
    static FOLDER: LazyLock<Bytes> =
        LazyLock::new(|| pattern(r#"(?-u)\.getPath\(["']([A-Za-z]{3,20})["']\)"#));
    static REGISTRY: LazyLock<Bytes> = LazyLock::new(|| {
        pattern(r"(?i-u)\b(?:HKCU|HKLM|HKEY_[A-Z_]{4,30})(?:\\{1,2}[A-Za-z0-9_. -]{1,60}){1,10}")
    });
    let first = source.inner.first().map_or(0, |f| f.1);
    // Text inside other people's packages is not the app's own.
    let own = |at: usize| -> Option<String> {
        let place = source.name_at(at);
        let lower = place.to_ascii_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        // Fonts and licence texts name websites of their own makers.
        let foreign = lower.contains("node_modules/")
            || name.starts_with("licen")
            || [".ttf", ".otf", ".woff", ".woff2"]
                .iter()
                .any(|end| name.ends_with(end));
        (at >= first && !foreign).then_some(place)
    };
    let mut hosts = HashSet::new();
    for hit in URL.find_iter(source.data) {
        let Some(host) = host(&lossy(hit.as_bytes())) else {
            continue;
        };
        if !hosts.contains(&host)
            && let Some(place) = own(hit.start())
        {
            add(&mut found.parts.endpoints, Part::guessed(&host, &place));
            hosts.insert(host);
        }
    }
    for hit in REGISTRY.find_iter(source.data) {
        if let Some(place) = own(hit.start()) {
            let key = lossy(hit.as_bytes()).replace(r"\\", r"\");
            add(&mut found.parts.registry, Part::guessed(&key, &place));
        }
    }
    // The rest is only found in web code.
    if matches!(source.kind, Kind::Code(language) if !project::is_web(language)) {
        return;
    }
    let start = |hit: &regex::bytes::Captures| hit.get(0).map_or(0, |m| m.start());
    for hit in BANNER.captures_iter(source.data) {
        const NOISE: [&str; 7] = [
            "copyright",
            "license",
            "licensed",
            "version",
            "apache",
            "the",
            "mit",
        ];
        let name = lossy(&hit[1]);
        if NOISE.contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        found.library(Library {
            name: name
                .trim_end_matches(".js")
                .trim_end_matches(".min")
                .to_owned(),
            version: Some(lossy(&hit[2])),
            license: LICENSE.find(&hit[3]).map(|m| lossy(m.as_bytes())),
            kind: "npm package".into(),
            place: source.name_at(start(&hit)),
        });
    }
    let mut modules = HashSet::new();
    for hit in MODULE.captures_iter(source.data) {
        let name = lossy(&hit[1]);
        if !modules.contains(&name)
            && let Some(place) = own(start(&hit))
        {
            modules.insert(name.clone());
            found.library(Library {
                name,
                version: None,
                license: None,
                kind: "npm package".into(),
                place,
            });
        }
    }
    for hit in EXTENSIONS.captures_iter(source.data) {
        let Some(place) = own(start(&hit)) else {
            continue;
        };
        for ending in lossy(&hit[1]).split(',') {
            let ending = ending.trim().trim_matches(['"', '\'']).to_lowercase();
            if !ending.is_empty() {
                let part = Part::seen(&format!(".{ending}"), &place);
                add(&mut found.parts.formats, part);
            }
        }
    }
    for hit in FOLDER.captures_iter(source.data) {
        if let Some(place) = own(start(&hit)) {
            let name = format!("Electron's \"{}\" folder", lossy(&hit[1]));
            add(&mut found.parts.files, Part::seen(&name, &place));
        }
    }
}

fn program_text(kind: StringKind, text: &str, place: &str, parts: &mut Parts) {
    static ENDING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\*\.([A-Za-z0-9]{1,8})\b").expect("built-in pattern is valid")
    });
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    if lower.contains("schtasks") && lower.contains("create") {
        add(&mut parts.tasks, Part::guessed(text, place));
    }
    match kind {
        StringKind::Url => {
            if let Some(host) = host(text) {
                add(&mut parts.endpoints, Part::guessed(&host, place));
            }
        }
        StringKind::Domain | StringKind::Ip if text.len() < 100 => {
            if let Some(host) = host(&format!("://{text}")) {
                add(&mut parts.endpoints, Part::guessed(&host, place));
            }
        }
        StringKind::RegistryKey => add(&mut parts.registry, Part::guessed(text, place)),
        // Libraries are listed elsewhere, and paths from the computer that
        // built the program are of no use.
        StringKind::FilePath
            if ![".pdb", ".dll", ".c", ".cpp", ".h", ".rs", ".go", ".s"]
                .iter()
                .any(|end| lower.ends_with(end))
                && ![
                    "/usr/local/go",
                    "github.com/",
                    "golang.org/",
                    "google.golang.org/",
                ]
                .iter()
                .any(|start| lower.starts_with(start))
                && !(text.contains('/') && text.ends_with(".Sys"))
                && !lower.starts_with(r"\\?\")
                && !(lower.starts_with(r"\\.\") && !lower.contains("pipe")) =>
        {
            add(&mut parts.files, Part::guessed(text, place));
        }
        _ => {}
    }
    for hit in ENDING.captures_iter(text) {
        let ending = format!(".{}", hit[1].to_lowercase());
        add(&mut parts.formats, Part::guessed(&ending, place));
    }
}

/// The licence that a library file with this name normally has.
pub fn known_license(file: &str) -> Option<&'static str> {
    // Python's own parts end in `.pyd`, some with a mark such as `.cp313-win_amd64`.
    let stem = match file.rsplit_once('.') {
        Some((stem, end)) if matches!(&*end.to_ascii_lowercase(), "dll" | "node") => stem,
        Some((stem, end)) if end.eq_ignore_ascii_case("pyd") => {
            stem.split_once('.').map_or(stem, |s| s.0)
        }
        _ => file,
    };
    usual_license("Library file", stem).or_else(|| {
        // A .NET library file has the name of its package.
        let package = usual_license(".NET package", stem);
        package.filter(|_| file.to_ascii_lowercase().ends_with(".dll"))
    })
}

/// Whether a library that was found is the one a clue names. Files often have
/// a version at the end, such as `avcodec-60.dll`.
pub fn same_library(found: &str, clue: &str) -> bool {
    let lower = found.to_lowercase();
    // Go names start with a website. Their last part alone is often an
    // ordinary word, so a clue must give the whole name.
    let site = |name: &str| name.split_once('/').is_some_and(|(s, _)| s.contains('.'));
    if site(&lower) || site(clue) {
        let clue = clue.to_lowercase();
        return lower
            .strip_prefix(&*clue)
            .is_some_and(|rest| site(&clue) && (rest.is_empty() || rest.starts_with('/')));
    }
    // npm names such as @sentry/electron keep their first part.
    let found = if lower.starts_with('@') {
        &lower
    } else {
        lower.rsplit(['\\', '/']).next().unwrap_or(&lower)
    };
    let file = [".dll", ".so", ".node", ".pyd"]
        .iter()
        .find_map(|end| found.strip_suffix(end));
    let (name, is_file) = (file.unwrap_or(found), file.is_some());
    let clue = clue.to_lowercase();
    let fits = |name: &str| {
        name.strip_prefix(&*clue).is_some_and(|rest| {
            let version = rest.strip_prefix(['-', '_', '.']).unwrap_or(rest);
            rest.is_empty() || (is_file && version.starts_with(|c: char| c.is_ascii_digit()))
        })
    };
    fits(name) || (is_file && name.strip_prefix("lib").is_some_and(fits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_says_what_a_program_is() {
        let says = |data: &[u8]| said_in_help("bin/Digger.exe", data);
        let named = b"\0other - A thing for other people\0digger - A faster way to dig gardens\nv1";
        assert_eq!(says(named).unwrap(), "A faster way to dig gardens");
        assert_eq!(says(b"\0digger - %s is not {} there\0"), None);
        let twice = b"\x01FLAGA tool to dig small gardensA tool to dig small gardens with care";
        assert_eq!(says(twice).unwrap(), "A tool to dig small gardens");
        let before = b"Print the versionA fast garden digger1.9.1Ann <ann@example.com>";
        assert_eq!(says(before).unwrap(), "A fast garden digger");
        assert_eq!(says(b"\0This needs version 1.9.1 or later\0"), None);
        // Once alone it can be any sentence, and cut off it is no problem.
        assert_eq!(says(b"\0A tool to dig small gardens\0"), None);
        (0..twice.len()).for_each(|end| drop(says(&twice[..end])));
    }

    #[test]
    fn a_rust_program_says_what_it_is() {
        let text = b"tool executableAnn B <ann@example.com>, Joe <joe@example.org>A fast, small terminal clock0.17.0 (94e7c88)";
        assert_eq!(
            said_in_help("tool.exe", text).as_deref(),
            Some("A fast, small terminal clock")
        );
        assert_eq!(
            said_in_help("tool.exe", b"<ann@example.com>, Joe 1.2.3"),
            None
        );
    }

    #[test]
    fn commands_and_options_are_read_with_their_meaning() {
        let mut parts = Parts::default();
        let source = |name, data| Source {
            name,
            kind: super::super::sources::Kind::Completion,
            data,
            inner: Vec::new(),
            foreign: false,
            main: true,
            turn: (0, 0),
        };
        let names = |list: &[Part]| list.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        completion(&source("complete/_x.ps1", b"[CompletionResult]::new('--runs', '--runs', [CompletionResultType]::ParameterName, 'Run it NUM times. More is better.')\n[CompletionResult]::new('list', 'list', [CompletionResultType]::ParameterValue, 'Show all')"), &mut parts);
        completion(&source("complete/x.fish", b"complete -c x -s r -l runs -d 'Other words'\ncomplete -c x -l quiet -d 'Say nothing' -f\ncomplete -c x -l no-quiet -d 'Say nothing'\n"), &mut parts);
        help_text(&source("x.exe", b"\n  -s, --slurp   read everything at once;\n      --old\n\xff Go buildinf:\0main.newKeyAddCommand\0main.deviceIDCmd\0"), &mut parts);
        let own: String = ('a'..='h')
            .map(|c| format!("def {c}(f): [.[] | f];\n"))
            .collect();
        let twice = format!("{own}def a:\n  1;\n");
        small_language(&source("x.exe", twice.as_bytes()), &mut parts);
        assert_eq!(parts.functions.len(), 8);
        assert_eq!(parts.functions[0].name, "a(f)");
        let python = own.replace(';', "");
        let mut none = Parts::default();
        small_language(&source("x.exe", python.as_bytes()), &mut none);
        assert!(none.functions.is_empty());
        tidy_options(&mut parts.options);
        assert_eq!(
            names(&parts.options),
            [
                "--runs: Run it NUM times",
                "--quiet: Say nothing",
                "--slurp: read everything at once"
            ]
        );
        assert_eq!(
            names(&parts.commands),
            ["list: Show all", "key add", "device id"]
        );
        assert_eq!(crate::project::language("app/complete/x.bash"), None);
        assert_eq!(crate::project::language("app/x.bash"), Some("Shell"));
    }

    #[test]
    fn the_help_of_a_go_program_is_read() {
        let mut parts = Parts::default();
        let help = b"99Usage of garden:\n\n\t$ garden -plant\n\tPlant a tree in the first free bed.\n\n\t-deep\n\t    Dig deeper than usual.\n\n\t-tool FILE\n\t    Use another tool.\n\n-alone\nNot an option\n";
        let source = Source {
            name: "garden.exe",
            kind: super::super::sources::Kind::Program { dotnet: false },
            data: help,
            inner: Vec::new(),
            foreign: false,
            main: true,
            turn: (0, 0),
        };
        help_text(&source, &mut parts);
        let names = |list: &[Part]| list.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(&parts.options),
            ["-deep: Dig deeper than usual", "-tool: Use another tool"]
        );
        assert_eq!(
            names(&parts.commands),
            ["garden -plant: Plant a tree in the first free bed"]
        );
    }

    #[test]
    fn an_introduction_is_read_from_a_page_with_tags_and_links() {
        let read = |data: &str| {
            let source = Source {
                name: "README.md",
                kind: super::super::sources::Kind::Readme,
                data: data.as_bytes(),
                inner: Vec::new(),
                foreign: false,
                main: false,
                turn: (0, 0),
            };
            introduction(&source).map(|part| part.name)
        };
        let advert = "I made <a href=\"https://x.example\">Other</a> to save you money.\n";
        let page = "<p align=\"center\"><img src=\"a.png\"></p>\n<!-- one two three four five six -->\n<p>Boxy is a small server for web pages.</p>\n[Sponsored by some big company here](https://x.example)\n";
        assert_eq!(
            read(&format!("{advert}{page}")).as_deref(),
            Some("Boxy is a small server for web pages.")
        );
        // Better a line with a link than none.
        assert_eq!(
            read("Boxy serves [any web page](https://y.example) you have.").as_deref(),
            Some("Boxy serves any web page you have.")
        );
        assert_eq!(read("# Boxy"), None);
    }

    #[test]
    fn the_parts_of_an_apps_own_code_are_found() {
        let go = b"\nmod\texample.com/web/v2\t(devel)\nexample.com/web/v2/modules/http/fileserver.(*FileServer).Serve\0example.com/other/thing.Run\0";
        assert_eq!(Vec::from_iter(own_code(go)), ["http/fileserver"]);
        let rust = br"searchcrates\printer\src\summary.rs/rustc/bdf7/library/std\src\thread\mod.rsC:\x\foo-1.0.0\src\lib.rs src\export\mod.rs";
        assert_eq!(
            Vec::from_iter(own_code(rust)),
            ["export", "printer/summary"]
        );
        let dart = b"package:flutter/src/widgets/text.dart package:send_app/pages/nearby.dart package:send_app/pages/home.dart package:send_core/server.dart package:image/png.dart";
        assert_eq!(
            Vec::from_iter(own_code(dart)),
            ["pages/home", "pages/nearby", "server"]
        );
    }

    #[test]
    fn names_match_with_versions_but_not_by_accident() {
        for (found, clue) in [
            ("avcodec-60.dll", "avcodec"),
            ("libssl-3-x64.dll", "libssl"),
            ("opencv_world4100.dll", "opencv_world"),
            ("@sentry/electron", "@sentry/electron"),
            ("lib/arm64-v8a/libtensorflowlite.so", "tensorflowlite"),
        ] {
            assert!(same_library(found, clue), "{found}");
        }
        assert!(!same_library("image-size", "image"));
        let mousetrap = "github.com/inconshreveable/mousetrap";
        assert!(!same_library(mousetrap, "mousetrap"));
        assert!(same_library("github.com/a/b/v2", "github.com/a/b"));
        assert!(!same_library("github.com/a/bc", "github.com/a/b"));
        assert!(!same_library("zip-stream", "zip"));
        assert!(same_function("Shell_NotifyIconW", "Shell_NotifyIcon"));
        assert!(!same_function("PrintWindowEx", "PrintWindow"));
    }

    #[test]
    fn package_lists_are_read() {
        let mut found = Found::default();
        for (path, data) in [
            (
                "node_modules/@a/b/package.json",
                r#"{"name":"@a/b","version":"1.0.0","license":{"type":"MIT"}}"#,
            ),
            ("node_modules/c/test/package.json", r#"{"name":"no"}"#),
            ("package.json", r#"{"dependencies":{"ws":"^8.1.0"}}"#),
            (
                "App.deps.json",
                r#"{"libraries":{"App/1.0.0":{"type":"project"},"Serilog/4.0.0":{"type":"package"}}}"#,
            ),
            (
                "x.dist-info/METADATA",
                "Name: requests\nVersion: 2.32\nClassifier: License :: OSI Approved :: Apache Software License\n\nName: no\n",
            ),
        ] {
            data_file(path, data.as_bytes(), &mut found);
        }
        let list: Vec<_> = found
            .libraries
            .values()
            .map(|l| {
                let text = |t: &Option<String>| t.clone().unwrap_or("-".into());
                format!("{} {} {}", l.name, text(&l.version), text(&l.license))
            })
            .collect();
        assert_eq!(
            list,
            [
                "@a/b 1.0.0 MIT",
                "requests 2.32 Apache Software License",
                "Serilog 4.0.0 -",
                "ws ^8.1.0 -"
            ]
        );
    }

    #[test]
    fn licences_come_from_notices_and_the_built_in_list() {
        let mut list = HashMap::new();
        notices(
            b"ws 8.1.0 - MIT\r\nx 1.0 - SEE LICENSE IN A\nSome other text - here\n",
            &mut list,
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list["ws"], "MIT");
        assert_eq!(
            usual_license("Rust crate", "serde"),
            Some("MIT OR Apache-2.0")
        );
        assert_eq!(
            usual_license("Go module", "golang.org/x/net"),
            Some("BSD-3-Clause")
        );
        assert_eq!(usual_license("Program library", "serde"), None);
    }

    #[test]
    fn hosts_leave_out_what_every_program_has() {
        let is = |url: &str, wanted: &str| assert_eq!(host(url).as_deref(), Some(wanted));
        is("https://api.Example.com/v1?a=b", "api.example.com");
        is("ws://127.0.0.1:8080/x", "127.0.0.1:8080");
        for none in [
            "http://www.w3.org/2000/svg",
            "https://x",
            "https://${host}/a",
        ] {
            assert_eq!(host(none), None, "{none}");
        }
    }
}
