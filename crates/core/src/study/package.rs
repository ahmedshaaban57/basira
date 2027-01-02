//! Studies the app inside a package, such as a zipped project or a setup file.

use super::{Study, Subject};
use crate::folder::{self, Card, FolderReport};
use crate::report::Report;
use crate::unpack::{self, Unpacked};
use crate::{Options, analyze_file};
use std::path::{Path, PathBuf};

enum Inside {
    Folder(Box<FolderReport>),
    /// The main part of an Android app that comes in several.
    App(Box<Report>, PathBuf),
}

pub struct Package {
    files: Unpacked,
    inside: Inside,
}

/// Opens what is studied when there is an app inside, and gives the report of
/// the file that holds it. The sentences say what went wrong.
pub fn of(subject: Subject) -> (Option<(Package, Report)>, Vec<String>) {
    let (report, path) = match subject {
        Subject::File(report, path) => (report.clone(), path.to_owned()),
        // A folder with nothing but one package is the same as the package.
        Subject::Folder(folder) => {
            let Some(path) = alone_in(folder) else {
                return Default::default();
            };
            let Ok(report) = analyze_file(&path, &Options::default()) else {
                return Default::default();
            };
            (report, path)
        }
    };
    let (files, problems) = unpack::open(&report, &path);
    let Some(mut files) = files else {
        return (None, problems);
    };
    let inside = look(&files.folder, &report, files.card.take());
    let package = inside.map(|inside| (Package { files, inside }, report));
    (package, problems)
}

fn look(folder: &Path, outer: &Report, card: Option<Card>) -> Option<Inside> {
    let options = Options::default();
    let limits = folder::Limits::default();
    if outer.identity.description.starts_with("Android app in") {
        let files = folder::walk(folder, &limits, &mut Vec::new());
        let parts = files.into_iter().filter(|f| f.relative.ends_with(".apk"));
        let app = parts.max_by_key(|f| (f.relative.ends_with("base.apk"), f.size))?;
        let report = analyze_file(&app.path, &options).ok()?;
        return Some(Inside::App(Box::new(report), app.path));
    }
    let mut report = folder::scan_folder(folder, &options, &limits, &|_, _| {}).ok()?;
    // Then the setup program itself says more.
    if outer.identity.installer.is_some() && report.programs.is_empty() {
        return None;
    }
    report.name = stem(&outer.file.name).to_owned();
    report.card = report.card.take().or(card);
    // The setup program often says what it installs.
    let says = report.card.as_ref().is_some_and(|c| !c.about.is_empty());
    if !says && let Some(about) = about_the_app(outer) {
        let card = report.card.get_or_insert_default();
        (card.about, card.place) = (about, outer.file.name.clone());
    }
    Some(Inside::Folder(Box::new(report)))
}

/// What a setup program says about the app, when that is more than its name.
fn about_the_app(outer: &Report) -> Option<String> {
    let details = &outer.structure.as_ref()?.version_info;
    let texts = ["FileDescription", "Comments"].map(|key| details.get(key));
    let found = texts.into_iter().flatten().map(|t| t.trim()).find(|text| {
        let lower = text.to_lowercase();
        let about_itself = ["setup", "install", "extract", "inno", "nsis"];
        lower.split_whitespace().count() >= 4 && !about_itself.iter().any(|w| lower.contains(w))
    });
    found.map(str::to_owned)
}

/// The only file in a folder, or the whole app among the files that Squirrel
/// makes for a release.
fn alone_in(folder: &FolderReport) -> Option<PathBuf> {
    let list = std::fs::read_dir(&folder.path).ok()?;
    let mut files: Vec<PathBuf> = list.take(20).flatten().map(|e| e.path()).collect();
    let is_called = |file: &PathBuf, end: &str| {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        name.to_lowercase().ends_with(end)
    };
    if files.iter().any(|f| is_called(f, "releases")) {
        files.retain(|f| is_called(f, "-full.nupkg"));
    }
    let [only] = &files[..] else {
        return None;
    };
    only.is_file().then(|| only.clone())
}

/// `tool-1.0.tar.gz` without its endings.
fn stem(name: &str) -> &str {
    let short = name.rsplit_once('.').map_or(name, |n| n.0);
    short.strip_suffix(".tar").unwrap_or(short)
}

impl Package {
    pub fn subject(&self) -> Subject<'_> {
        match &self.inside {
            Inside::Folder(report) => Subject::Folder(report),
            Inside::App(report, path) => Subject::File(report, path),
        }
    }

    /// The study is about the app inside, but its facts name the file.
    pub fn describe(&self, study: &mut Study, outer: &Report) {
        let facts = &mut study.facts;
        let own = super::facts(Subject::File(outer, Path::new("")));
        let what = match &outer.identity.installer {
            Some(kind) => format!("Setup file ({kind})"),
            None => own.description,
        };
        facts.description = format!("{what}. Inside: {}", facts.description);
        (facts.name, facts.size, facts.sha256) = (own.name, own.size, own.sha256);
        for name in own.names {
            if !facts.names.contains(&name) {
                facts.names.push(name);
            }
        }
        facts.names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        if own.score >= facts.score {
            (facts.score, facts.level, facts.reasons) = (own.score, own.level, own.reasons);
        }
        if outer.structure.is_some() {
            facts.signing = own.signing;
        }
        let place = "Basira unpacked this file into a temporary folder, studied the app inside, and deleted the folder again.";
        let notes = self.files.notes.iter().cloned();
        let notes: Vec<String> = std::iter::once(place.to_owned()).chain(notes).collect();
        study.unknowns.splice(0..0, notes);
    }
}
