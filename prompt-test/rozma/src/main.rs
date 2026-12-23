#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archive;
#[cfg(test)]
mod tests;

use archive::{Entry, Existing, Summary, Work};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Only one job at a time, so a double click can't start it twice.
#[derive(Default)]
struct Job {
    busy: AtomicBool,
    stop: AtomicBool,
}

async fn run(
    app: AppHandle,
    job: impl FnOnce(&Work) -> Result<Summary, String> + Send + 'static,
) -> Result<Summary, String> {
    let work = move || {
        let state = app.state::<Job>();
        if state.busy.swap(true, Ordering::SeqCst) {
            return Err("Rozma is still busy with the last job.".to_owned());
        }
        state.stop.store(false, Ordering::SeqCst);
        let last = Mutex::new(Instant::now());
        let report = |done: u64, total: u64, name: &str| {
            let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
            if last.elapsed() > Duration::from_millis(100) {
                *last = Instant::now();
                let _ = app.emit("progress", (done, total, name));
            }
        };
        let work = Work {
            report: &report,
            stop: &state.stop,
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&work)));
        state.busy.store(false, Ordering::SeqCst);
        result.unwrap_or_else(|_| Err("Something went wrong inside Rozma.".into()))
    };
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pack(app: AppHandle, sources: Vec<PathBuf>, target: PathBuf) -> Result<Summary, String> {
    run(app, move |work| archive::pack(&sources, &target, work)).await
}

#[tauri::command]
async fn unpack(
    app: AppHandle,
    zip: PathBuf,
    folder: PathBuf,
    existing: Existing,
) -> Result<Summary, String> {
    run(app, move |work| {
        archive::unpack(&zip, &folder, existing, work)
    })
    .await
}

#[tauri::command]
async fn test_zip(app: AppHandle, zip: PathBuf) -> Result<Summary, String> {
    run(app, move |work| archive::test(&zip, work)).await
}

#[tauri::command]
async fn list(zip: PathBuf) -> Result<Vec<Entry>, String> {
    let list = move || archive::list(&zip);
    tauri::async_runtime::spawn_blocking(list)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn stop(app: AppHandle) {
    app.state::<Job>().stop.store(true, Ordering::SeqCst);
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Job::default())
        .invoke_handler(tauri::generate_handler![pack, unpack, test_zip, list, stop])
        .on_window_event(|window, event| {
            // Closing the window during work stops it cleanly first.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let job = window.state::<Job>();
                if job.busy.load(Ordering::SeqCst) {
                    job.stop.store(true, Ordering::SeqCst);
                    api.prevent_close();
                    let window = window.clone();
                    std::thread::spawn(move || {
                        while window.state::<Job>().busy.load(Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        let _ = window.destroy();
                    });
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Rozma could not open its window");
}
