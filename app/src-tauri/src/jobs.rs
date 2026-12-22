//! Runs the scans, one at a time, and tells the screen about each step.

use crate::cases::{Case, Kind, Result, Status, Store};
use basira_core::folder::{self, Limits};
use basira_core::report::Report;
use basira_core::scan::Scan;
use basira_core::{Config, Options, RuleSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

/// The loaded YARA rules. Loading thousands takes long, so they stay in memory
/// until a rule file or the list of folders changes.
#[derive(Default)]
pub struct Rules(Mutex<Option<(u64, Arc<RuleSet>)>>);

impl Rules {
    pub fn get(&self, folders: &[PathBuf]) -> Option<Arc<RuleSet>> {
        if folders.is_empty() {
            return None;
        }
        let mut saved = lock(&self.0);
        let now = fingerprint(folders);
        if let Some((then, rules)) = saved.as_ref()
            && *then == now
        {
            return Some(rules.clone());
        }
        let rules = Arc::new(RuleSet::load(folders, None));
        *saved = Some((now, rules.clone()));
        Some(rules)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fingerprint(folders: &[PathBuf]) -> u64 {
    let mut hash = DefaultHasher::new();
    for folder in folders {
        folder.hash(&mut hash);
        for entry in walkdir::WalkDir::new(folder)
            .sort_by_file_name()
            .into_iter()
            .flatten()
        {
            entry.path().hash(&mut hash);
            if let Ok(meta) = entry.path().metadata() {
                meta.len().hash(&mut hash);
                let time = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
                time.hash(&mut hash);
            }
        }
    }
    hash.finish()
}

/// Runs one queued case to its end. Problems end up in the case itself.
pub fn run(
    store: &Store,
    id: &str,
    config: basira_core::Result<Config>,
    rules: &Rules,
    changed: &(dyn Fn(&Case) + Sync),
) {
    // It may have been removed while it waited.
    let Ok(mut case) = store.load(id) else { return };
    if case.status != Status::Queued {
        return;
    }
    case.status = Status::Running;
    case.error = None;
    // A damaged file could make a parser panic. That must not stop the queue.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let config = config.map_err(|e| e.to_string())?;
        match case.kind {
            Kind::File => run_file(store, &case, config, rules, changed),
            Kind::Folder => run_folder(store, &case, config, rules, changed),
        }
    }))
    .unwrap_or_else(|_| Err("Basira's own code failed on this file. Nothing was run.".into()));
    // The steps saved their own progress, such as the score.
    let mut case = store.load(id).unwrap_or(case);
    case.step = None;
    match outcome {
        Ok(()) => case.status = Status::Done,
        Err(error) => {
            case.status = Status::Failed;
            case.error = Some(error);
        }
    }
    let _ = store.save(&case);
    changed(&case);
}

/// A case while it is being scanned. Tools finish on their own threads.
struct Live<'a, R> {
    store: &'a Store,
    changed: &'a (dyn Fn(&Case) + Sync),
    state: Mutex<(Case, R)>,
}

impl<R: serde::Serialize> Live<'_, R> {
    fn step(&self, text: String) {
        let mut state = lock(&self.state);
        state.0.step = Some(text);
        let _ = self.store.save(&state.0);
        (self.changed)(&state.0);
    }

    fn update(&self, change: impl FnOnce(&mut Case, &mut R)) -> Result<()> {
        let mut state = lock(&self.state);
        let (case, report) = &mut *state;
        change(case, report);
        self.store.save_report(case, report)?;
        (self.changed)(case);
        Ok(())
    }
}

fn load_rules<R: serde::Serialize>(
    live: &Live<R>,
    config: &Config,
    rules: &Rules,
) -> Option<Arc<RuleSet>> {
    if !config.rule_folders.is_empty() {
        live.step("Loading your YARA rules. This is slow only the first time.".into());
    }
    rules.get(&config.rule_folders)
}

fn run_file(
    store: &Store,
    case: &Case,
    config: Config,
    rules: &Rules,
    changed: &(dyn Fn(&Case) + Sync),
) -> Result<()> {
    let sample = store.sample(&case.id)?;
    if !sample.is_file() {
        return Err(
            "Basira's copy of this file is gone. Your antivirus may have removed it.".into(),
        );
    }
    let live = Live {
        store,
        changed,
        state: Mutex::new((case.clone(), None::<Report>)),
    };
    let scan = Scan {
        options: Options {
            rules: load_rules(&live, &config, rules),
            ..Options::default()
        },
        deep: case.deep,
        tools: true,
        config,
    };
    live.step("First look".into());
    let waiting = if case.deep {
        "Asking the other tools. Deep mode can take many minutes."
    } else {
        "Asking the other tools"
    };
    let report = scan
        .run_as(
            &sample,
            &case.name,
            |report| {
                let _ = live.update(|case, saved| {
                    case.description = report.identity.description.clone();
                    case.score = Some(report.score.value);
                    case.level = Some(report.score.level);
                    case.step = Some(waiting.into());
                    *saved = Some(report.clone());
                });
            },
            &|tool| {
                let _ = live.update(|_, saved| {
                    if let Some(report) = saved {
                        report.tools.push(tool.clone());
                    }
                });
            },
        )
        .map_err(|e| e.to_string())?;
    live.update(|case, saved| {
        // The tools can add to the score of the first look.
        case.score = Some(report.score.value);
        case.level = Some(report.score.level);
        *saved = Some(report);
    })
}

fn run_folder(
    store: &Store,
    case: &Case,
    config: Config,
    rules: &Rules,
    changed: &(dyn Fn(&Case) + Sync),
) -> Result<()> {
    let live = Live {
        store,
        changed,
        state: Mutex::new((case.clone(), folder::FolderReport::default())),
    };
    let options = Options {
        rules: load_rules(&live, &config, rules),
        ..Options::default()
    };
    live.step("Listing the files".into());
    let source = Path::new(&case.source);
    let last = Mutex::new(None);
    let report = folder::scan_folder(source, &options, &Limits::default(), &|done, all| {
        // At most 100 updates, however many programs there are.
        let percent = done * 100 / all.max(1);
        let mut last = lock(&last);
        if *last != Some(percent) {
            *last = Some(percent);
            live.step(format!("Studying programs: {done} of {all}"));
        }
    })
    .map_err(|e| e.to_string())?;
    live.update(|case, saved| {
        let worst = report.programs.first();
        case.size = report.bytes;
        case.score = worst.map(|p| p.score);
        case.level = worst.map(|p| p.level);
        case.description = report
            .runtimes
            .first()
            .map_or_else(|| "Folder without programs".into(), |r| r.name.clone());
        case.step = case.deep.then(|| "Asking REA about the whole app".into());
        *saved = report.clone();
    })?;
    if case.deep {
        let answers = basira_core::study::ask_rea_about_folder(&report, &config);
        live.update(|_, saved| saved.tools.extend(answers))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Every tool is named but missing, so no real program starts.
    fn config() -> Config {
        let gone = || Some(PathBuf::from("Z:/gone.exe"));
        let mut config = Config::default();
        config.tools.diec_path = gone();
        config.tools.capa_path = gone();
        config.tools.floss_path = gone();
        config.tools.rea_path = gone();
        config.tools.kuna_path = gone();
        config
    }

    fn finish(store: &Store, id: &str, config: Config) -> (Case, Vec<Case>) {
        let seen = Mutex::new(Vec::new());
        run(store, id, Ok(config), &Rules::default(), &|case| {
            lock(&seen).push(case.clone());
        });
        (store.load(id).unwrap(), seen.into_inner().unwrap())
    }

    #[test]
    fn a_file_goes_from_queued_to_done_with_live_steps() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        let rules = dir.path().join("rules");
        fs::create_dir(&rules).unwrap();
        fs::write(rules.join("a.yar"), "rule Found { condition: true }").unwrap();
        let file = dir.path().join("report.pdf.txt");
        fs::write(&file, "see http://example.com/page").unwrap();
        let (case, _) = store.add(&file).unwrap();

        let settings = Config {
            rule_folders: vec![rules],
            ..config()
        };
        let (done, seen) = finish(&store, &case.id, settings);
        assert_eq!((done.status, done.step), (Status::Done, None));
        assert!(done.score.is_some() && done.level.is_some());
        assert!(seen.len() >= 4, "live steps reach the screen");
        assert!(
            seen.iter()
                .any(|c| c.status == Status::Running && c.score.is_some()),
            "the score shows before the tools finish"
        );
        let report = store.details(&case.id).unwrap().report.unwrap();
        assert_eq!(report.file.name, "report.pdf.txt");
        assert_eq!(report.yara.matches[0].rule, "Found");
        assert_eq!(report.tools.len(), 1, "text files only go to one tool");
    }

    #[test]
    fn a_folder_gets_a_map() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        let app = dir.path().join("App");
        fs::create_dir(&app).unwrap();
        fs::write(app.join("Qt6Core.dll"), [0; 100]).unwrap();
        let (mut case, _) = store.add(&app).unwrap();
        case.deep = true;
        store.save(&case).unwrap();
        let (done, _) = finish(&store, &case.id, config());
        assert_eq!(done.status, Status::Done, "{:?}", done.error);
        assert_eq!(done.description, "Qt");
        let map = store.details(&case.id).unwrap().folder.unwrap();
        assert_eq!((map.files, map.tools.len()), (1, 1));
    }

    #[test]
    fn a_vanished_copy_fails_with_a_sentence() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        let file = dir.path().join("a.txt");
        fs::write(&file, "abc").unwrap();
        let (case, _) = store.add(&file).unwrap();
        // The same as an antivirus taking it away.
        fs::rename(
            store.sample(&case.id).unwrap(),
            dir.path().join("taken away"),
        )
        .unwrap();
        let (done, _) = finish(&store, &case.id, config());
        assert_eq!(done.status, Status::Failed);
        assert!(done.error.unwrap().contains("antivirus"));
    }

    #[test]
    fn rules_are_loaded_again_only_when_they_change() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.yar"), "rule A { condition: true }").unwrap();
        let folders = [dir.path().to_owned()];
        let rules = Rules::default();
        let first = rules.get(&folders).unwrap();
        assert!(Arc::ptr_eq(&first, &rules.get(&folders).unwrap()));
        fs::write(dir.path().join("b.yar"), "rule B { condition: true }").unwrap();
        assert_eq!(rules.get(&folders).unwrap().count, 2);
        assert!(rules.get(&[]).is_none());
    }
}
