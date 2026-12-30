//! A whole study in one call, for the command line and for other apps.

use super::compare::{self, Comparison};
use super::steps::{self, Step};
use super::{Study, Subject, ask_rea_about_folder, features, markdown, study};
use crate::folder::{self, FolderReport};
use crate::scan::{Request, Scan};
use crate::{Report, Result};
use serde::Serialize;
use std::path::Path;

pub enum Scanned {
    File(Box<Report>),
    Folder(Box<FolderReport>),
}

/// Scans a file, or the folder of an app.
pub fn scan(path: &Path, scan: &Scan) -> Result<Scanned> {
    if !path.is_dir() {
        let report = scan.run(path, |_| {}, &|_| {})?;
        return Ok(Scanned::File(Box::new(report)));
    }
    let limits = folder::Limits::default();
    let mut report = folder::scan_folder(path, &scan.options, &limits, &|_, _| {})?;
    if scan.deep && scan.tools {
        let answers = ask_rea_about_folder(&report, &scan.config);
        report.tools.extend(answers);
    }
    Ok(Scanned::Folder(Box::new(report)))
}

/// Finds out how a scanned app is built.
pub fn study_scanned(path: &Path, scanned: &Scanned, deep: bool) -> Result<Study> {
    let list = features::load(features::own_path().as_deref())?;
    let subject = match scanned {
        Scanned::File(report) => Subject::File(report, path),
        Scanned::Folder(report) => Subject::Folder(report),
    };
    study(subject, &list, deep)
}

/// The blueprint with the text for an AI, as other apps get it.
#[derive(Debug, Serialize)]
pub struct Blueprint {
    #[serde(flatten)]
    pub study: Study,
    pub prompt: String,
    /// The same as messages that ask for one small step each.
    pub steps: Vec<Step>,
}

impl Blueprint {
    pub fn new(study: Study, about: &str) -> Self {
        let steps = steps::steps(&study, about);
        let prompt = markdown::prompt(&study, about);
        Self {
            study,
            prompt,
            steps,
        }
    }
}

pub fn blueprint(path: &Path, request: &Request) -> Result<Blueprint> {
    let settings = request.prepare()?;
    let study = study_scanned(path, &scan(path, &settings)?, settings.deep)?;
    Ok(Blueprint::new(study, &request.about))
}

pub fn compare_paths(a: &Path, b: &Path, settings: &Scan) -> Result<Comparison> {
    let one = |path: &Path| study_scanned(path, &scan(path, settings)?, settings.deep);
    Ok(compare::compare(&one(a)?, &one(b)?))
}
