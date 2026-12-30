//! Changes good files at random and studies the results. Whatever a file holds,
//! Basira must answer with a report or a sentence, and in good time.
//!
//! The normal test takes a few seconds. For a long search:
//! `BASIRA_FUZZ_SECONDS=1800 cargo test --release -p basira-core --test broken_files`
//! `BASIRA_FUZZ_SEEDS` may name a folder with more good files to start from.

use basira_core::scan::Request;
use basira_core::study::{markdown, steps, whole};
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Counts the memory in use. A small file must not take a lot of it, and a run
/// that goes wrong must stop itself before the computer has none left.
struct Counter;

static USED: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
const LIMIT: usize = 3 << 30;

// SAFETY: every call goes to the system's allocator unchanged, or fails.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let used = USED.fetch_add(layout.size(), Relaxed) + layout.size();
        if used > LIMIT {
            USED.fetch_sub(layout.size(), Relaxed);
            return std::ptr::null_mut();
        }
        MOST.fetch_max(used, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTER: Counter = Counter;

/// A small random number generator, so that a run can be repeated.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(*name, options).unwrap();
        out.write_all(data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

fn seeds() -> Vec<(String, Vec<u8>)> {
    let manifest =
        br#"{"manifest_version":3,"name":"Notes","version":"1.0","permissions":["storage"]}"#;
    let package = br#"{"name":"notes","version":"1.0.0","dependencies":{"ws":"^8.1.0"},"bin":{"notes":"a.js"}}"#;
    let code =
        b"const { app, Tray } = require('electron');\nfetch('https://api.example.org/v1');\n";
    let python = b"import argparse, sqlite3\nparser = argparse.ArgumentParser(description='Notes')\nparser.add_argument('--find', help='Find a note')\n";
    let own = |name: &str, data: &[u8]| (name.to_owned(), data.to_vec());
    let mut seeds = vec![
        own(
            "notes.crx",
            &zip(&[("manifest.json", manifest), ("a.js", code)]),
        ),
        own(
            "notes.zip",
            &zip(&[
                ("n/package.json", package),
                ("n/a.js", code),
                ("n/a.py", python),
            ]),
        ),
        own(
            "notes.apk",
            &zip(&[
                ("AndroidManifest.xml", b"\x03\0\x08\0"),
                ("classes.dex", b"dex\n035\0"),
            ]),
        ),
        own("notes.js", code),
        own("notes.py", python),
        own("package.json", package),
        own(
            "notes.wasm",
            b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x0a\x04\x01\x02\0\x0b",
        ),
        own(
            "notes.txt",
            "Notes: ملاحظات \u{202e} 📝\n".repeat(50).as_bytes(),
        ),
    ];
    let mut folders = vec![];
    if let Some(root) = std::env::var_os("SystemRoot") {
        let system = Path::new(&root).join("System32");
        folders.extend(["where.exe", "version.dll"].map(|n| system.join(n)));
    }
    if let Some(extra) = std::env::var_os("BASIRA_FUZZ_SEEDS") {
        let list = std::fs::read_dir(extra).unwrap().flatten();
        folders.extend(list.map(|e| e.path()).filter(|p| p.is_file()));
    }
    for path in folders {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        seeds.extend(std::fs::read(&path).map(|data| (name, data)));
    }
    seeds
}

fn change(data: &mut Vec<u8>, random: &mut Random) {
    const ODD: [u32; 6] = [0, 1, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff, 0xffff];
    for _ in 0..=random.below(8) {
        if data.is_empty() {
            return data.push(random.next() as u8);
        }
        // Headers decide most, so half of the changes land near an end.
        let near = random.below(4);
        let at = match near {
            0 | 1 => random.below(data.len().min(1024)),
            2 => data.len() - 1 - random.below(data.len().min(512)),
            _ => random.below(data.len()),
        };
        match random.below(7) {
            0 => data[at] ^= 1 << random.below(8),
            1 => data[at] = random.next() as u8,
            2 | 3 => {
                let odd = ODD[random.below(ODD.len())].to_le_bytes();
                let end = data.len().min(at + 4);
                data[at..end].copy_from_slice(&odd[..end - at]);
            }
            4 => data.truncate(at),
            5 => {
                let end = data.len().min(at + 1 + random.below(300));
                let piece = data[at..end].to_vec();
                let to = random.below(data.len());
                data.splice(to..to, piece);
            }
            _ => {
                let end = data.len().min(at + 1 + random.below(300));
                data.drain(at..end);
            }
        }
    }
}

/// Everything that a person or an app can ask about one file.
fn study(path: &Path) {
    let settings = Request {
        tools: Some(false),
        ..Request::default()
    };
    let settings = settings.prepare().unwrap();
    let Ok(scanned) = whole::scan(path, &settings) else {
        return;
    };
    if let whole::Scanned::File(report) = &scanned {
        assert!(report.score.value <= 100);
        serde_json::to_string(report).unwrap();
        markdown::report(report);
    }
    if let Ok(study) = whole::study_scanned(path, &scanned, false) {
        let text = markdown::blueprint(&study, "") + &steps::markdown(&study, "");
        assert!(!text.contains('\u{202e}'), "a hidden character got through");
    }
}

#[test]
fn changed_files_never_stop_basira() {
    static PANICS: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());
    // Some readers of other people are allowed to panic behind a guard. They
    // are counted here, so that none stays unseen.
    std::panic::set_hook(Box::new(|info| {
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()));
        let mut all = PANICS.lock().unwrap();
        let count = all.entry(place.clone().unwrap_or_default()).or_default();
        *count += 1;
        if *count == 1 {
            // Some faults end the whole program right after this.
            let trace = std::backtrace::Backtrace::capture();
            eprintln!("panic at {place:?}: {info}\n{trace}");
        }
    }));
    let number = |name: &str, usual| {
        let text = std::env::var(name).ok();
        text.and_then(|t| t.parse().ok()).unwrap_or(usual)
    };
    let time = Duration::from_secs(number("BASIRA_FUZZ_SECONDS", 6));
    let start = number("BASIRA_FUZZ_START", 0x1234_5678_9abc_def1);
    let seeds = seeds();
    let dir = tempfile::tempdir().unwrap();
    let begun = Instant::now();
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get().min(6));
    let workers = number("BASIRA_FUZZ_WORKERS", cores as u64) as usize;
    // Up to this much for each file at work, next to the files themselves.
    let enough = USED.load(Relaxed) + workers * (400 << 20);
    let run = |worker: usize| {
        let mut random = Random(start ^ ((worker as u64 + 1) << 32));
        let folder = dir.path().join(worker.to_string());
        std::fs::create_dir_all(&folder).unwrap();
        let (mut count, mut slowest, mut bad) = (0, Duration::ZERO, vec![]);
        while begun.elapsed() < time {
            let (name, good) = &seeds[random.below(seeds.len())];
            let mut data = good.clone();
            change(&mut data, &mut random);
            let path = folder.join(name);
            // An antivirus program may still be looking at the file before.
            let mut tries = 0;
            while let Err(problem) = std::fs::write(&path, &data) {
                tries += 1;
                assert!(tries < 100, "{problem}");
                std::thread::sleep(Duration::from_millis(100));
            }
            MOST.store(USED.load(Relaxed), Relaxed);
            let one = Instant::now();
            let result = catch_unwind(AssertUnwindSafe(|| study(&path)));
            let took = one.elapsed();
            slowest = slowest.max(took);
            count += 1;
            let memory = MOST.load(Relaxed);
            if result.is_err() || took > Duration::from_secs(60) || memory > enough {
                let keep =
                    std::env::temp_dir().join(format!("basira-broken-{worker}-{count}-{name}"));
                std::fs::write(&keep, &data).unwrap();
                let memory = memory >> 20;
                bad.push(format!("{} after {took:?}, {memory} MB", keep.display()));
            }
        }
        println!("worker {worker}: {count} files, slowest {slowest:?}");
        bad
    };
    let bad: Vec<String> = std::thread::scope(|scope| {
        let run = &run;
        let all: Vec<_> = (0..workers).map(|w| scope.spawn(move || run(w))).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let _ = std::panic::take_hook();
    println!("memory still in use: {} MB", USED.load(Relaxed) >> 20);
    println!(
        "panics, with those behind a guard: {:#?}",
        PANICS.lock().unwrap()
    );
    assert!(bad.is_empty(), "{bad:#?}");
}
