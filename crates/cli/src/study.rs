//! `basira blueprint` and `basira compare`.

use basira_core::scan::Scan;
use basira_core::study::{self, Study, Subject, compare, features, markdown};
use basira_core::{Report, folder};
use serde::Serialize;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub enum Scanned {
    File(Box<Report>),
    Folder(Box<folder::FolderReport>),
}

fn scan(path: &Path, scan: &Scan) -> Result<Scanned> {
    if path.is_dir() {
        let limits = folder::Limits::default();
        let mut report = folder::scan_folder(path, &scan.options, &limits, &|_, _| {})?;
        if scan.deep && scan.tools {
            let answers = study::ask_rea_about_folder(&report, &scan.config);
            report.tools.extend(answers);
        }
        return Ok(Scanned::Folder(Box::new(report)));
    }
    Ok(Scanned::File(Box::new(scan.run(path, |_| {}, &|_| {})?)))
}

fn study(path: &Path, scanned: &Scanned, deep: bool) -> Result<Study> {
    let list = features::load(features::own_path().as_deref())?;
    let subject = match scanned {
        Scanned::File(report) => Subject::File(report, path),
        Scanned::Folder(report) => Subject::Folder(report),
    };
    Ok(study::study(subject, &list, deep)?)
}

fn save(folder: &Path, name: &str, content: &str) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join(name);
    std::fs::write(&path, content)?;
    println!("Saved {}", path.display());
    Ok(())
}

fn pretty(value: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)?)
}

/// Saves the report and the App Blueprint, or prints the blueprint.
pub fn blueprint(path: &Path, settings: &Scan, about: &str, out: Option<PathBuf>) -> Result<()> {
    let scanned = scan(path, settings)?;
    let study = study(path, &scanned, settings.deep)?;
    let Some(out) = out else {
        print!("{}", markdown::blueprint(&study, about));
        return Ok(());
    };
    let (json, text) = match &scanned {
        Scanned::File(report) => (pretty(report)?, markdown::report(report)),
        Scanned::Folder(report) => (pretty(report)?, markdown::folder(report)),
    };
    save(&out, "report.json", &json)?;
    save(&out, "report.md", &text)?;
    save(&out, "blueprint.json", &pretty(&study)?)?;
    save(&out, "blueprint.md", &markdown::blueprint(&study, about))
}

/// Saves a comparison, or prints it.
pub fn compare(a: &Path, b: &Path, settings: &Scan, out: Option<PathBuf>) -> Result<()> {
    let one = |path: &Path| study(path, &scan(path, settings)?, settings.deep);
    let result = compare::compare(&one(a)?, &one(b)?);
    let text = markdown::comparison(&result);
    let Some(out) = out else {
        print!("{text}");
        return Ok(());
    };
    save(&out, "compare.json", &pretty(&result)?)?;
    save(&out, "compare.md", &text)
}
