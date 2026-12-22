//! Basira Studio's Rust side: the commands that the screen can call.

mod cases;
mod jobs;

use basira_core::Config;
use basira_core::tools::{self, ToolReport};
use cases::{Case, Details, Result, Status, Store};
use jobs::Rules;
use serde::Serialize;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

struct Studio {
    store: Store,
    queue: UnboundedSender<String>,
    rules: Arc<Rules>,
    /// Held while the app is open, so a second window knows about the first.
    _lock: Option<File>,
}

impl Studio {
    fn enqueue(&self, mut case: Case, deep: bool) -> Result<Case> {
        case.status = Status::Queued;
        case.deep = deep;
        case.step = None;
        case.error = None;
        self.store.save(&case)?;
        self.queue
            .send(case.id.clone())
            .map_err(|_| "Basira's queue stopped. Close the app and open it again.")?;
        Ok(case)
    }
}

/// Slow work must not run on the threads that serve the screen.
async fn background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn app_version() -> &'static str {
    basira_core::version()
}

#[tauri::command]
async fn list_cases(studio: State<'_, Studio>) -> Result<Vec<Case>> {
    let store = studio.store.clone();
    background(move || Ok(store.list())).await
}

#[tauri::command]
async fn get_case(studio: State<'_, Studio>, id: String) -> Result<Details> {
    let store = studio.store.clone();
    background(move || store.details(&id)).await
}

#[derive(Serialize)]
struct Added {
    cases: Vec<Case>,
    problems: Vec<String>,
}

#[tauri::command]
async fn add_paths(
    app: AppHandle,
    studio: State<'_, Studio>,
    paths: Vec<PathBuf>,
) -> Result<Added> {
    let deep = Config::load().map_err(|e| e.to_string())?.deep;
    let mut added = Added {
        cases: Vec::new(),
        problems: Vec::new(),
    };
    for path in paths {
        let store = studio.store.clone();
        let outcome = match background(move || store.add(&path)).await {
            // The report of a finished case is still there to read.
            Ok((case, false)) if case.status != Status::Failed => Ok(case),
            Ok((case, _)) => studio.enqueue(case, deep),
            Err(problem) => Err(problem),
        };
        match outcome {
            Ok(case) => {
                let _ = app.emit("case", &case);
                added.cases.push(case);
            }
            Err(problem) => added.problems.push(problem),
        }
    }
    Ok(added)
}

#[tauri::command]
async fn rescan(studio: State<'_, Studio>, id: String, deep: bool) -> Result<Case> {
    let case = studio.store.load(&id)?;
    if matches!(case.status, Status::Queued | Status::Running) {
        return Err("This case is already being scanned.".into());
    }
    studio.enqueue(case, deep)
}

#[tauri::command]
async fn remove_case(studio: State<'_, Studio>, id: String) -> Result<()> {
    let store = studio.store.clone();
    background(move || {
        if store.load(&id)?.status == Status::Running {
            return Err("Wait until this scan is finished, then remove it.".into());
        }
        store.remove(&id)
    })
    .await
}

#[derive(Serialize)]
struct Settings {
    path: Option<PathBuf>,
    config: Config,
}

#[tauri::command]
async fn get_settings() -> Result<Settings> {
    Ok(Settings {
        path: Config::active_path(),
        config: Config::load().map_err(|e| e.to_string())?,
    })
}

#[tauri::command]
async fn save_settings(studio: State<'_, Studio>, config: Config) -> Result<()> {
    for folder in &config.rule_folders {
        if !folder.is_dir() {
            return Err(format!("There is no folder {}.", folder.display()));
        }
    }
    if config.timeouts.normal_seconds == 0 || config.timeouts.deep_seconds == 0 {
        return Err("The time limits must be at least 1 second.".into());
    }
    let path = Config::active_path().ok_or("Windows didn't say where settings are kept.")?;
    config.save_to(&path).map_err(|e| e.to_string())?;
    warm_up(studio.rules.clone(), config);
    Ok(())
}

#[tauri::command]
async fn tool_status() -> Result<Vec<ToolReport>> {
    background(|| Ok(tools::status(&Config::load().map_err(|e| e.to_string())?))).await
}

/// Loads the YARA rules early, so the first scan doesn't have to wait for them.
fn warm_up(rules: Arc<Rules>, config: Config) {
    std::thread::spawn(move || rules.get(&config.rule_folders));
}

async fn work(
    app: AppHandle,
    store: Store,
    rules: Arc<Rules>,
    mut queue: UnboundedReceiver<String>,
) {
    while let Some(id) = queue.recv().await {
        let (app, store, rules) = (app.clone(), store.clone(), rules.clone());
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let config = Config::load().map_err(Into::into);
            jobs::run(&store, &id, config, &rules, &|case| {
                let _ = app.emit("case", case);
            });
        })
        .await;
    }
}

/// `None` means another Basira Studio is open.
fn lock_store(root: &Path) -> Option<File> {
    let file = File::create(root.join("studio.lock")).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

/// Scans that were cut off when the app closed can't go on.
fn settle(store: &Store) {
    for mut case in store.list() {
        if matches!(case.status, Status::Queued | Status::Running) {
            case.status = Status::Failed;
            case.step = None;
            case.error = Some("Basira was closed before this scan finished. Scan it again.".into());
            let _ = store.save(&case);
        }
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            let root = Store::default_root().ok_or("LOCALAPPDATA is not set")?;
            let store = Store::new(root)?;
            let lock = lock_store(store.root());
            if lock.is_some() {
                settle(&store);
            }
            let rules = Arc::new(Rules::default());
            if let Ok(config) = Config::load() {
                warm_up(rules.clone(), config);
            }
            let (queue, waiting) = mpsc::unbounded_channel();
            tauri::async_runtime::spawn(work(
                app.handle().clone(),
                store.clone(),
                rules.clone(),
                waiting,
            ));
            app.manage(Studio {
                store,
                queue,
                rules,
                _lock: lock,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            list_cases,
            get_case,
            add_paths,
            rescan,
            remove_case,
            get_settings,
            save_settings,
            tool_status
        ])
        .run(tauri::generate_context!())
        .expect("Basira Studio could not start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_scans_are_marked_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "abc").unwrap();
        let (case, _) = store.add(&file).unwrap();
        let lock = lock_store(store.root());
        assert!(lock.is_some());
        assert!(lock_store(store.root()).is_none(), "one owner at a time");
        settle(&store);
        assert_eq!(store.load(&case.id).unwrap().status, Status::Failed);
    }
}
