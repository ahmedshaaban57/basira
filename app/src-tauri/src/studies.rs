//! Studies of finished cases: features, comparisons and files to keep. This
//! only reads samples and writes text where the user asked for it.

use crate::cases::{Details, Kind, Result, Status, Store, explain, read_json, write_json};
use basira_core::Config;
use basira_core::study::compare::{self, Comparison};
use basira_core::study::features::{self, Definition};
use basira_core::study::{self, Hit, Study, Subject, markdown, steps};
use basira_core::tools::{ToolReport, rea};
use serde::{Deserialize, Serialize};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// A finished case, ready to be read again.
struct Open {
    details: Details,
    sample: PathBuf,
}

impl Open {
    fn new(store: &Store, id: &str) -> Result<Self> {
        let details = store.details(id)?;
        if matches!(details.case.status, Status::Queued | Status::Running) {
            return Err("Wait until the scan is finished.".into());
        }
        let sample = store.sample(id)?;
        match (&details.report, &details.folder) {
            (Some(_), _) if !sample.is_file() => Err(
                "Basira's copy of this file is gone. Your antivirus may have removed it.".into(),
            ),
            (_, Some(folder)) if !Path::new(&folder.path).is_dir() => {
                Err("This folder is no longer there.".into())
            }
            (None, None) => Err("There is no report yet. Scan this case first.".into()),
            _ => Ok(Self { details, sample }),
        }
    }

    fn subject(&self) -> Result<Subject<'_>> {
        match (&self.details.report, &self.details.folder) {
            (Some(report), _) => Ok(Subject::File(report, &self.sample)),
            (_, Some(folder)) => Ok(Subject::Folder(folder)),
            _ => Err("There is no report yet. Scan this case first.".into()),
        }
    }

    /// What REA should open.
    fn path(&self) -> &Path {
        match &self.details.folder {
            Some(folder) => Path::new(&folder.path),
            None => &self.sample,
        }
    }
}

fn definitions() -> Result<Vec<Definition>> {
    features::load(features::own_path().as_deref()).map_err(|e| e.to_string())
}

/// Saved beside the report, because a large app takes a while to read.
#[derive(Serialize, Deserialize)]
struct Saved {
    key: String,
    study: Study,
}

/// Two tabs may ask for the same study at the same time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub fn get(store: &Store, id: &str) -> Result<Study> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let open = Open::new(store, id)?;
    let list = definitions()?;
    let mut hash = DefaultHasher::new();
    format!("{list:?}").hash(&mut hash);
    let case = &open.details.case;
    let key = format!(
        "{} {} {} {:x}",
        study::SCHEMA_VERSION,
        basira_core::version(),
        case.revision,
        hash.finish()
    );
    let path = store.folder(id)?.join("study.json");
    if let Ok(saved) = read_json::<Saved>(&path)
        && saved.key == key
    {
        return Ok(saved.study);
    }
    let study = study::study(open.subject()?, &list, case.deep).map_err(|e| e.to_string())?;
    let saved = Saved { key, study };
    // Without a saved copy it only takes longer next time.
    let _ = write_json(&path, &saved);
    Ok(saved.study)
}

pub fn search(store: &Store, id: &str, text: &str) -> Result<Vec<Hit>> {
    study::search(Open::new(store, id)?.subject()?, text).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct FeatureList {
    /// The user's own list, when there is one.
    own: Option<PathBuf>,
    features: Vec<FeatureName>,
}

#[derive(Serialize)]
struct FeatureName {
    id: String,
    name: String,
}

pub fn feature_list() -> Result<FeatureList> {
    let list = definitions()?;
    Ok(FeatureList {
        own: features::own_path().filter(|p| p.is_file()),
        features: list
            .into_iter()
            .map(|d| FeatureName {
                id: d.id,
                name: d.name,
            })
            .collect(),
    })
}

/// Puts a copy of the built-in list beside the settings, for the user to edit.
pub fn copy_feature_list() -> Result<PathBuf> {
    let path = features::own_path().ok_or("Windows didn't say where settings are kept.")?;
    copy_list_to(&path)?;
    Ok(path)
}

fn copy_list_to(path: &Path) -> Result<()> {
    let problem = |e: io::Error| match e.kind() {
        io::ErrorKind::AlreadyExists => {
            format!("You already have your own list: {}", path.display())
        }
        _ => format!("Could not save {}: {}", path.display(), explain(&e)),
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(problem)?;
    }
    // `create_new` never replaces the user's own work.
    fs::File::create_new(path)
        .and_then(|mut file| file.write_all(features::BUILT_IN.as_bytes()))
        .map_err(problem)
}

/// Asks REA about a feature from the list, or about any text.
pub fn ask_rea(store: &Store, id: &str, what: &str, config: &Config) -> Result<ToolReport> {
    static BUSY: Mutex<()> = Mutex::new(());
    let Ok(_turn) = BUSY.try_lock() else {
        return Err("REA is still working on another question.".into());
    };
    let open = Open::new(store, id)?;
    let words = match definitions()?.iter().find(|d| d.id == what) {
        Some(feature) => study::rea_words(feature),
        None => vec![what.trim().to_owned()],
    };
    if words.iter().all(|w| w.len() < 2) {
        return Err("REA has no words to look for with this feature. Type one yourself.".into());
    }
    // A file's copy never changes, but a folder can.
    let revision = match open.details.case.kind {
        Kind::File => 0,
        Kind::Folder => open.details.case.revision,
    };
    let cache = store.folder(id)?.join(format!("rea-{revision}"));
    if !cache.is_dir() {
        for old in 0..revision {
            let _ = fs::remove_dir_all(cache.with_file_name(format!("rea-{old}")));
        }
        fs::create_dir_all(&cache).map_err(|e| explain(&e))?;
    }
    Ok(study::ask_rea(open.subject()?, &words, &cache, config))
}

pub fn compare(store: &Store, a: &str, b: &str) -> Result<Comparison> {
    Ok(compare::compare(&get(store, a)?, &get(store, b)?))
}

pub fn compare_with_rea(store: &Store, a: &str, b: &str, config: &Config) -> Result<ToolReport> {
    let (a, b) = (Open::new(store, a)?, Open::new(store, b)?);
    Ok(rea::compare_artifacts(a.path(), b.path(), config))
}

/// A folder name that Windows accepts, made from names that anyone chose.
fn folder_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(80)
        .collect();
    format!("{} - Basira", name.trim())
}

/// Saves files in a folder of their own, inside the one the user picked.
fn save_files(into: &Path, name: &str, files: &[(&str, String)]) -> Result<PathBuf> {
    if !into.is_dir() {
        return Err(format!("There is no folder {}.", into.display()));
    }
    let folder = into.join(folder_name(name));
    let problem = |e: io::Error| format!("Could not save in {}: {}", folder.display(), explain(&e));
    fs::create_dir_all(&folder).map_err(problem)?;
    for (name, text) in files {
        fs::write(folder.join(name), text).map_err(problem)?;
    }
    Ok(folder)
}

fn pretty(value: &impl Serialize) -> Result<String> {
    serde_json::to_string_pretty(value).map_err(|e| e.to_string())
}

/// `purpose` is what the user wrote about the app.
pub fn save_report(store: &Store, id: &str, purpose: &str, into: &Path) -> Result<PathBuf> {
    let study = get(store, id)?;
    let details = store.details(id)?;
    let (json, text) = match (&details.report, &details.folder) {
        (Some(report), _) => (pretty(report)?, markdown::report(report)),
        (_, Some(folder)) => (pretty(folder)?, markdown::folder(folder)),
        _ => return Err("There is no report yet. Scan this case first.".into()),
    };
    save_files(
        into,
        &details.case.name,
        &[
            ("report.json", json),
            ("report.md", text),
            ("blueprint.json", pretty(&study)?),
            ("blueprint.md", markdown::blueprint(&study, purpose)),
            ("build-steps.md", steps::markdown(&study, purpose)),
        ],
    )
}

pub fn save_comparison(store: &Store, a: &str, b: &str, into: &Path) -> Result<PathBuf> {
    let result = compare(store, a, b)?;
    save_files(
        into,
        &format!("{} and {}", result.a.name, result.b.name),
        &[
            ("compare.json", pretty(&result)?),
            ("compare.md", markdown::comparison(&result)),
        ],
    )
}

/// Leaves a report and blueprint in Basira's own outbox, in a folder with the
/// other app's name. That app can fetch it there; nothing of it is touched.
pub fn send_to_app(store: &Store, id: &str, app: &str) -> Result<PathBuf> {
    let app = app.trim();
    let is_plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
    if app.is_empty() || app.chars().count() > 40 || !app.chars().all(is_plain) {
        return Err("Write the app's name with letters, numbers, spaces or dashes only.".into());
    }
    let study = get(store, id)?;
    let details = store.details(id)?;
    let report = match (&details.report, &details.folder) {
        (Some(report), _) => serde_json::to_value(report),
        (_, folder) => serde_json::to_value(folder),
    }
    .map_err(|e| e.to_string())?;
    let root = store.root().parent().ok_or("There is no place for it.")?;
    let folder = root.join("outbox").join(app.to_lowercase());
    fs::create_dir_all(&folder).map_err(|e| explain(&e))?;
    let path = folder.join(format!("{id}.json"));
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let content = serde_json::json!({
        "schema_version": "basira.outbox/1",
        "created": created,
        "source": details.case.source,
        "report": report,
        "blueprint": study,
    });
    write_json(&path, &content)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use basira_core::{Options, analyze_file};

    fn case(store: &Store, dir: &Path, name: &str, text: &str) -> String {
        let file = dir.join(name);
        fs::write(&file, text).unwrap();
        let (mut case, _) = store.add(&file).unwrap();
        let mut report =
            analyze_file(&store.sample(&case.id).unwrap(), &Options::default()).unwrap();
        report.file.name = name.into();
        case.status = Status::Done;
        store.save_report(&mut case, &report).unwrap();
        case.id
    }

    #[test]
    fn a_finished_case_can_be_studied_searched_and_saved() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        let a = case(&store, dir.path(), "a.js", "autoUpdater.checkForUpdates()");
        let b = case(&store, dir.path(), "b.js", "new Notification('x')");

        let study = get(&store, &a).unwrap();
        assert!(study.features.iter().any(|f| f.id == "auto_update"));
        let saved = store.folder(&a).unwrap().join("study.json");
        let before = fs::metadata(&saved).unwrap().modified().unwrap();
        get(&store, &a).unwrap();
        let after = fs::metadata(&saved).unwrap().modified().unwrap();
        assert_eq!(before, after, "the saved study is used again");

        assert_eq!(search(&store, &a, "AUTOUPDATER").unwrap().len(), 1);

        let folder = save_report(&store, &a, "It keeps my notes", dir.path()).unwrap();
        let blueprint = fs::read_to_string(folder.join("blueprint.md")).unwrap();
        assert!(blueprint.contains("It keeps my notes"));
        assert_eq!(folder, dir.path().join("a.js - Basira"));
        for name in [
            "report.json",
            "report.md",
            "blueprint.json",
            "blueprint.md",
            "build-steps.md",
        ] {
            assert!(
                fs::metadata(folder.join(name)).unwrap().len() > 100,
                "{name}"
            );
        }
        let folder = save_comparison(&store, &a, &b, dir.path()).unwrap();
        let text = fs::read_to_string(folder.join("compare.md")).unwrap();
        assert!(text.contains("| Auto-update | seen |  |"), "{text}");
        assert!(save_report(&store, &a, "", &dir.path().join("gone")).is_err());
    }

    #[test]
    fn any_app_gets_a_file_in_basiras_own_outbox() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        let id = case(&store, dir.path(), "a.js", "autoUpdater.checkForUpdates()");
        for (name, folder) in [
            ("Notes", "notes"),
            (" My app-2 ", "my app-2"),
            ("تطبيقي", "تطبيقي"),
        ] {
            let path = send_to_app(&store, &id, name).unwrap();
            assert_eq!(path, dir.path().join(format!("outbox/{folder}/{id}.json")));
            let sent: serde_json::Value = read_json(&path).unwrap();
            assert_eq!(sent["report"]["hashes"]["sha256"], id);
            assert_eq!(sent["blueprint"]["schema_version"], "basira.blueprint/2");
        }
        for name in ["", "  ", "..", "a/b", "a\\b", "C:", "x.", &"a".repeat(41)] {
            assert!(send_to_app(&store, &id, name).is_err(), "{name}");
        }
    }

    #[test]
    fn an_unfinished_case_waits() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        let file = dir.path().join("a.txt");
        fs::write(&file, "x").unwrap();
        let (case, _) = store.add(&file).unwrap();
        assert!(get(&store, &case.id).unwrap_err().starts_with("Wait"));
    }

    #[test]
    fn an_own_list_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Basira").join("features.toml");
        copy_list_to(&path).unwrap();
        assert!(features::load(Some(&path)).unwrap().len() >= 30);
        fs::write(&path, "mine").unwrap();
        assert!(copy_list_to(&path).unwrap_err().contains("already"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
    }

    #[test]
    fn folder_names_are_safe() {
        assert_eq!(folder_name("..\\..\\a:b\u{202e}"), ".._.._a_b_ - Basira");
        assert_eq!(folder_name("CON"), "CON - Basira");
    }
}
