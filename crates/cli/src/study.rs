//! `basira blueprint` and `basira compare`.

use crate::print;
use basira_core::scan::Scan;
use basira_core::study::whole::{self, Blueprint, Scanned};
use basira_core::study::{markdown, steps};
use serde::Serialize;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Where an answer goes.
pub enum To {
    Screen,
    Json,
    Folder(PathBuf),
}

impl To {
    pub fn new(json: bool, out: Option<PathBuf>) -> Self {
        match out {
            Some(folder) => Self::Folder(folder),
            None if json => Self::Json,
            None => Self::Screen,
        }
    }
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
pub fn blueprint(path: &Path, settings: &Scan, about: &str, to: To) -> Result<()> {
    let scanned = whole::scan(path, settings)?;
    let study = whole::study_scanned(path, &scanned, settings.deep)?;
    let out = match to {
        To::Folder(out) => out,
        To::Json => return print::json(&Blueprint::new(study, about)),
        To::Screen => {
            print!("{}", markdown::blueprint(&study, about));
            return Ok(());
        }
    };
    let (json, text) = match &scanned {
        Scanned::File(report) => (pretty(report)?, markdown::report(report)),
        Scanned::Folder(report) => (pretty(report)?, markdown::folder(report)),
    };
    save(&out, "report.json", &json)?;
    save(&out, "report.md", &text)?;
    save(&out, "blueprint.json", &pretty(&study)?)?;
    save(&out, "blueprint.md", &markdown::blueprint(&study, about))?;
    save(&out, "build-steps.md", &steps::markdown(&study, about))
}

/// Saves a comparison, or prints it.
pub fn compare(a: &Path, b: &Path, settings: &Scan, to: To) -> Result<()> {
    let result = whole::compare_paths(a, b, settings)?;
    match to {
        To::Json => print::json(&result),
        To::Screen => {
            print!("{}", markdown::comparison(&result));
            Ok(())
        }
        To::Folder(out) => {
            save(&out, "compare.json", &pretty(&result)?)?;
            save(&out, "compare.md", &markdown::comparison(&result))
        }
    }
}
