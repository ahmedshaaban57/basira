//! Packing, listing, testing and unpacking ZIP files. No window code in here.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use walkdir::WalkDir;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// What to do when a file is already there.
#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Existing {
    Replace,
    Skip,
    KeepBoth,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub packed: u64,
    pub is_folder: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub files: u64,
    pub bytes: u64,
    /// One sentence for each file that was left out.
    pub problems: Vec<String>,
}

/// Tells how far the work is, and hears when it must stop.
pub struct Work<'a> {
    pub report: &'a dyn Fn(u64, u64, &str),
    pub stop: &'a AtomicBool,
}

type Result<T> = std::result::Result<T, String>;
const STOPPED: &str = "Stopped. Nothing half-written was left behind.";

fn explain(error: &io::Error) -> String {
    match (error.kind(), error.raw_os_error()) {
        (io::ErrorKind::StorageFull, _) => "The disk is full.".into(),
        (_, Some(32 | 33)) => "Another program is using it.".into(),
        (io::ErrorKind::PermissionDenied, _) => "Windows doesn't allow it.".into(),
        (io::ErrorKind::NotFound, _) => "It isn't there any more.".into(),
        (io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof, _) => "It is damaged.".into(),
        _ => error.to_string(),
    }
}

fn explain_zip(error: ZipError) -> String {
    match error {
        ZipError::Io(e) => explain(&e),
        ZipError::UnsupportedArchive(why) if why.to_ascii_lowercase().contains("password") => {
            "It has a password. Rozma can't open those yet.".into()
        }
        ZipError::UnsupportedArchive(_) => "It was packed in a way Rozma doesn't know.".into(),
        _ => "It is damaged, or it isn't a ZIP file.".into(),
    }
}

/// Copies everything, and stops within a moment when asked to.
fn copy(
    from: &mut impl Read,
    to: &mut impl Write,
    work: &Work,
    (done, total, name): (&mut u64, u64, &str),
) -> io::Result<u64> {
    let mut buffer = vec![0; 256 * 1024];
    let mut copied = 0;
    loop {
        if work.stop.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, STOPPED));
        }
        let read = match from.read(&mut buffer) {
            Ok(0) => return Ok(copied),
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buffer[..read])?;
        copied += read as u64;
        *done += read as u64;
        (work.report)(*done, total, name);
    }
}

fn stopped(work: &Work) -> Result<()> {
    match work.stop.load(Ordering::Relaxed) {
        true => Err(STOPPED.into()),
        false => Ok(()),
    }
}

/// "notes.txt" becomes "notes (2).txt" when the name is taken.
fn free_name(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let (stem, ending) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    let mut free = name.to_owned();
    for number in 2.. {
        if !is_taken(&free) {
            break;
        }
        free = format!("{stem} ({number}){ending}");
    }
    free
}

/// Packs files and folders. The ZIP appears only when it is complete.
pub fn pack(sources: &[PathBuf], target: &Path, work: &Work) -> Result<Summary> {
    let folder = target.parent().ok_or("Choose where to save the ZIP.")?;
    let mut summary = Summary::default();
    // Everything to pack: where it is, its name inside, its size.
    let mut list: Vec<(PathBuf, String, Option<u64>)> = Vec::new();
    let mut tops: Vec<String> = Vec::new();
    for source in sources {
        let name = match source.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => "Drive".into(),
        };
        let top = free_name(&name, |n| tops.iter().any(|t| t.eq_ignore_ascii_case(n)));
        tops.push(top.clone());
        for entry in WalkDir::new(source).sort_by_file_name() {
            stopped(work)?;
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    let path = e.path().unwrap_or(source).display().to_string();
                    let why = e.io_error().map_or("Unreadable.".into(), explain);
                    summary.problems.push(format!("{path}: {why}"));
                    continue;
                }
            };
            let inside = entry.path().strip_prefix(source).unwrap_or(Path::new(""));
            let mut name = top.clone();
            for part in inside.components() {
                name.push('/');
                name.push_str(&part.as_os_str().to_string_lossy());
            }
            if entry.path() == target {
                continue;
            }
            let kind = entry.file_type();
            if kind.is_dir() {
                list.push((entry.into_path(), name, None));
            } else if kind.is_file() {
                let size = entry.metadata().map_or(0, |m| m.len());
                list.push((entry.into_path(), name, Some(size)));
            } else {
                summary
                    .problems
                    .push(format!("{name}: It is a link to another place."));
            }
        }
    }
    if !list.iter().any(|item| item.2.is_some()) && summary.problems.is_empty() && list.is_empty() {
        return Err("Add at least one file or folder first.".into());
    }
    let total: u64 = list.iter().filter_map(|item| item.2).sum();
    let mut done = 0;

    let cannot = |e: io::Error| format!("The ZIP can't be saved there. {}", explain(&e));
    let unfinished = tempfile::Builder::new()
        .prefix(".rozma-")
        .tempfile_in(folder)
        .map_err(cannot)?;
    let mut writer = ZipWriter::new(BufWriter::new(unfinished));
    for (path, name, size) in &list {
        stopped(work)?;
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(size.unwrap_or(0) >= 0xffff_0000);
        let Some(size) = size else {
            writer
                .add_directory(name.as_str(), options)
                .map_err(explain_zip)?;
            continue;
        };
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(e) => {
                summary.problems.push(format!("{name}: {}", explain(&e)));
                done += size;
                continue;
            }
        };
        writer
            .start_file(name.as_str(), options)
            .map_err(explain_zip)?;
        match copy(&mut file, &mut writer, work, (&mut done, total, name)) {
            Ok(bytes) => {
                summary.files += 1;
                summary.bytes += bytes;
            }
            Err(_) if work.stop.load(Ordering::Relaxed) => return Err(STOPPED.into()),
            Err(e) => return Err(format!("{name}: {}", explain(&e))),
        }
    }
    let unfinished = writer.finish().map_err(explain_zip)?;
    let unfinished = unfinished
        .into_inner()
        .map_err(|e| cannot(e.into_error()))?;
    unfinished.as_file().sync_all().map_err(cannot)?;
    unfinished.persist(target).map_err(|e| cannot(e.error))?;
    Ok(summary)
}

fn open(archive: &Path) -> Result<ZipArchive<BufReader<File>>> {
    let file = File::open(archive).map_err(|e| explain(&e))?;
    ZipArchive::new(BufReader::new(file)).map_err(explain_zip)
}

pub fn list(archive: &Path) -> Result<Vec<Entry>> {
    let mut zip = open(archive)?;
    let mut entries = Vec::with_capacity(zip.len());
    for index in 0..zip.len() {
        // "Raw" also shows files with a password.
        let file = zip.by_index_raw(index).map_err(explain_zip)?;
        entries.push(Entry {
            name: file.name().map_err(explain_zip)?.into_owned(),
            size: file.size(),
            packed: file.compressed_size(),
            is_folder: file.is_dir(),
        });
    }
    Ok(entries)
}

/// A name from a ZIP as a path that stays inside the chosen folder. `None` for
/// a name that tries to leave it.
fn safe_path(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    if name.starts_with(['/', '\\']) || name.get(1..3).is_some_and(|c| c == ":\\" || c == ":/") {
        return None;
    }
    for part in name
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
    {
        if part == ".." {
            return None;
        }
        // Windows doesn't allow these, and `a:b` would hide data in file `a`.
        let mut part: String = part
            .chars()
            .map(|c| {
                if c.is_control() || "<>:\"|?*".contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        if part.ends_with(['.', ' ']) {
            part.pop();
            part.push('_');
        }
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        let is_device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.ends_with(|c: char| c.is_ascii_digit()));
        if is_device {
            part.insert(0, '_');
        }
        path.push(part);
    }
    let is_plain = path.components().all(|c| matches!(c, Component::Normal(_)));
    (is_plain && path.components().next().is_some()).then_some(path)
}

/// Where Windows notes that a file came from the internet.
fn origin(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(":Zone.Identifier");
    name.into()
}

/// Unpacks everything into `folder`. Each file appears only when it is complete.
pub fn unpack(archive: &Path, folder: &Path, existing: Existing, work: &Work) -> Result<Summary> {
    let mut zip = open(archive)?;
    let mut summary = Summary::default();
    fs::create_dir_all(folder).map_err(|e| format!("The folder can't be used. {}", explain(&e)))?;
    let root = folder.canonicalize().map_err(|e| explain(&e))?;
    let from_internet = fs::read(origin(archive)).ok();
    let (mut total, mut done) = (0, 0);
    for index in 0..zip.len() {
        total += zip.by_index_raw(index).map_or(0, |f| f.size());
    }
    for index in 0..zip.len() {
        stopped(work)?;
        let name = match zip
            .by_index_raw(index)
            .map(|f| f.name().map(|n| n.into_owned()))
        {
            Ok(Ok(name)) => name,
            _ => {
                summary
                    .problems
                    .push(format!("File {}: Its name is damaged.", index + 1));
                continue;
            }
        };
        let mut problem = |why: String| summary.problems.push(format!("{name}: {why}"));
        let Some(inside) = safe_path(&name) else {
            problem("Left out, because it wants to be written outside the chosen folder.".into());
            continue;
        };
        let mut file = match zip.by_index(index) {
            Ok(file) => file,
            Err(e) => {
                problem(explain_zip(e));
                continue;
            }
        };
        if file.is_symlink() {
            problem("Left out, because it is a link to another place.".into());
            continue;
        }
        let mut target = root.join(inside);
        let parent = match file.is_dir() {
            true => target.clone(),
            false => target.parent().unwrap_or(&root).to_owned(),
        };
        if let Err(e) = fs::create_dir_all(&parent) {
            problem(explain(&e));
            continue;
        }
        // A folder that was already there can be a link to somewhere else.
        if !parent.canonicalize().is_ok_and(|p| p.starts_with(&root)) {
            problem("Left out, because its folder leads to another place.".into());
            continue;
        }
        if file.is_dir() {
            continue;
        }
        if target.symlink_metadata().is_ok() {
            match existing {
                Existing::Replace => {}
                Existing::Skip => {
                    done += file.size();
                    continue;
                }
                Existing::KeepBoth => {
                    let old = target.file_name().unwrap_or_default().to_string_lossy();
                    let new = free_name(&old, |n| parent.join(n).symlink_metadata().is_ok());
                    target.set_file_name(new);
                }
            }
        }
        let written = (|| -> io::Result<u64> {
            let mut unfinished = tempfile::Builder::new()
                .prefix(".rozma-")
                .tempfile_in(&parent)?;
            // Never more than the ZIP promised, so that it can't fill the disk.
            let promised = file.size();
            let mut limited = (&mut file).take(promised.saturating_add(1));
            let bytes = copy(
                &mut limited,
                &mut unfinished,
                work,
                (&mut done, total, &name),
            )?;
            if bytes != promised {
                return Err(io::ErrorKind::InvalidData.into());
            }
            unfinished.persist(&target).map_err(|e| e.error)?;
            if let Some(note) = &from_internet {
                fs::write(origin(&target), note)?;
            }
            Ok(bytes)
        })();
        match written {
            Ok(bytes) => {
                summary.files += 1;
                summary.bytes += bytes;
            }
            Err(_) if work.stop.load(Ordering::Relaxed) => {
                return Err(format!(
                    "Stopped. {} complete file(s) stay in the folder.",
                    summary.files
                ));
            }
            // With a full disk every other file would fail too.
            Err(e) if e.kind() == io::ErrorKind::StorageFull => {
                return Err(format!("{name}: {}", explain(&e)));
            }
            Err(e) => problem(explain(&e)),
        }
    }
    Ok(summary)
}

/// Reads everything without writing anything.
pub fn test(archive: &Path, work: &Work) -> Result<Summary> {
    let mut zip = open(archive)?;
    let mut summary = Summary::default();
    let (mut total, mut done) = (0, 0);
    for index in 0..zip.len() {
        total += zip.by_index_raw(index).map_or(0, |f| f.size());
    }
    for index in 0..zip.len() {
        if zip.by_index_raw(index).is_ok_and(|f| f.is_dir()) {
            continue;
        }
        let mut name = format!("File {}", index + 1);
        let result = zip
            .by_index(index)
            .map_err(explain_zip)
            .and_then(|mut file| {
                name = file.name().map_err(explain_zip)?.into_owned();
                let shown = name.clone();
                copy(&mut file, &mut io::sink(), work, (&mut done, total, &shown))
                    .map_err(|e| explain(&e))
            });
        stopped(work)?;
        match result {
            Ok(bytes) => {
                summary.files += 1;
                summary.bytes += bytes;
            }
            Err(why) => summary.problems.push(format!("{name}: {why}")),
        }
    }
    Ok(summary)
}
