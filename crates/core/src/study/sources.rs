//! Finds the parts of an app that are worth reading and hands them out one by
//! one, so a large app never sits in memory as a whole. Read-only.

use crate::folder::{self, FolderReport};
use crate::report::{Format, Report};
use rayon::prelude::*;
use serde_json::Value;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_ALL: u64 = 1024 * 1024 * 1024;
/// Most bytes to unpack from one Android app.
const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A native or .NET program.
    Program { dotnet: bool },
    /// JavaScript, HTML or an Electron archive full of them.
    Web,
    /// Lists and settings, such as `package.json`.
    Data,
    /// Electron's own program, read only to learn its version.
    Runtime,
}

pub struct Source<'a> {
    /// Relative to the app, with `/`.
    pub name: &'a str,
    pub kind: Kind,
    pub data: &'a [u8],
    /// Files inside an Electron archive: name, start and end in `data`.
    pub inner: Vec<(String, usize, usize)>,
}

impl Source<'_> {
    /// The name of the inner file at this place, or of the source itself.
    pub fn name_at(&self, offset: usize) -> String {
        let after = self.inner.partition_point(|f| f.1 <= offset);
        match after.checked_sub(1).map(|i| &self.inner[i]) {
            Some((name, _, end)) if offset < *end => format!("{}/{name}", self.name),
            _ => self.name.to_owned(),
        }
    }
}

type Visit<'a> = &'a (dyn Fn(Source) + Sync);

/// Visits one file. `path` is where its bytes are, which can have another name.
pub fn visit_file(path: &Path, report: &Report, visit: Visit) -> std::io::Result<()> {
    let data = read(path, MAX_FILE)?;
    let name = report.file.name.as_str();
    if report.identity.format == Format::Apk {
        visit_apk(&data, visit);
        return Ok(());
    }
    let kind = match crate::identify::extension(name).as_str() {
        "asar" => Kind::Web,
        "js" | "mjs" | "cjs" | "html" | "htm" => Kind::Web,
        _ => Kind::Program {
            dotnet: report.identity.is_dotnet,
        },
    };
    visit(source(name, kind, &data));
    Ok(())
}

/// Visits the app's own files in a folder. Returns every file name and
/// sentences about what was left out.
pub fn visit_folder(
    report: &FolderReport,
    visit: Visit,
) -> std::io::Result<(Vec<String>, Vec<String>)> {
    let root = Path::new(&report.path);
    std::fs::read_dir(root)?;
    let mut notes = Vec::new();
    let files = folder::walk(root, &folder::Limits::default(), &mut Vec::new());
    let electron = is_electron(report);
    let (mut left, mut skipped) = (MAX_ALL, 0);
    let mut chosen: Vec<(&str, &PathBuf, Kind)> = Vec::new();
    for file in &files {
        let Some(kind) = choose(&file.relative, report, electron) else {
            continue;
        };
        if file.online_only || file.size > MAX_FILE || file.size > left {
            skipped += 1;
            continue;
        }
        left -= file.size;
        chosen.push((&file.relative, &file.path, kind));
    }
    if skipped > 0 {
        notes.push(format!(
            "{skipped} file(s) were too large or only online, so their contents were not read."
        ));
    }
    // A few at a time, because each one is loaded whole.
    for group in chosen.chunks(4) {
        group.par_iter().for_each(|(name, path, kind)| {
            if let Ok(data) = read(path, MAX_FILE) {
                visit(source(name, *kind, &data));
            }
        });
    }
    Ok((files.into_iter().map(|f| f.relative).collect(), notes))
}

pub fn is_electron(report: &FolderReport) -> bool {
    report
        .runtimes
        .iter()
        .any(|r| r.name.starts_with("Electron"))
}

fn choose(relative: &str, report: &FolderReport, electron: bool) -> Option<Kind> {
    let path = relative.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    // Licence texts name hundreds of websites, and an uninstaller is not the app.
    if name.starts_with("licen") || name.starts_with("unins") {
        return None;
    }
    if matches!(name, "package.json" | "app-update.yml")
        || name.ends_with(".deps.json")
        || (name == "metadata" && path.contains(".dist-info/"))
    {
        return Some(Kind::Data);
    }
    if name.ends_with(".asar") {
        return Some(Kind::Web);
    }
    let web = [".js", ".mjs", ".cjs", ".html", ".htm"];
    if web.iter().any(|end| name.ends_with(end)) {
        // Parts made by others say little about this app.
        return (!path.contains("node_modules/")).then_some(Kind::Web);
    }
    let program = report.programs.iter().find(|p| p.path == relative)?;
    // The main program of an Electron app is Electron itself, which can do
    // everything. Reading it would make every feature look present.
    if electron && !path.contains("resources/") && program.size > 50 * 1024 * 1024 {
        return name.ends_with(".exe").then_some(Kind::Runtime);
    }
    (!folder::is_common_library(name)).then_some(Kind::Program {
        dotnet: program.is_dotnet,
    })
}

fn read(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path)?
        .take(max)
        .read_to_end(&mut data)?;
    Ok(data)
}

fn source<'a>(name: &'a str, kind: Kind, data: &'a [u8]) -> Source<'a> {
    let inner = if kind == Kind::Web {
        asar_files(data).unwrap_or_default()
    } else {
        Vec::new()
    };
    Source {
        name,
        kind,
        data,
        inner,
    }
}

/// Reads the list at the start of an Electron archive. The files after it are
/// not compressed.
fn asar_files(data: &[u8]) -> Option<Vec<(String, usize, usize)>> {
    let number = |at: usize| -> Option<usize> {
        let bytes = data.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    };
    if number(0)? != 4 {
        return None;
    }
    let base = number(4)?.checked_add(8)?;
    let list = data.get(16..16usize.checked_add(number(12)?)?)?;
    // serde_json refuses lists that are nested too deeply.
    let list: Value = serde_json::from_slice(list).ok()?;
    let mut files = Vec::new();
    let mut waiting = vec![(String::new(), &list["files"])];
    while let Some((folder, entries)) = waiting.pop() {
        for (name, entry) in entries.as_object().into_iter().flatten() {
            let path = format!("{folder}{name}");
            if entry["files"].is_object() {
                waiting.push((format!("{path}/"), &entry["files"]));
            } else if let (Some(offset), Some(size)) = (
                entry["offset"].as_str().and_then(|o| o.parse().ok()),
                entry["size"].as_u64(),
            ) && let Some(start) = base.checked_add(offset)
                && let Some(end) = start.checked_add(size as usize)
                && end <= data.len()
            {
                files.push((path, start, end));
            }
        }
    }
    files.sort_by_key(|f| f.1);
    Some(files)
}

fn visit_apk(data: &[u8], visit: Visit) {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(data)) else {
        return;
    };
    let mut left = MAX_UNPACKED;
    for index in 0..archive.len() {
        let Ok(file) = archive.by_index(index) else {
            continue;
        };
        let Ok(name) = file.name().map(|n| n.into_owned()) else {
            continue;
        };
        let kind = if name.ends_with(".dex") {
            Kind::Program { dotnet: false }
        } else if name.starts_with("assets/") && (name.ends_with(".js") || name.ends_with(".html"))
        {
            Kind::Web
        } else if name.starts_with("META-INF/") && name.ends_with(".version") {
            Kind::Data
        } else {
            continue;
        };
        let mut content = Vec::new();
        if file.take(left).read_to_end(&mut content).is_err() {
            continue;
        }
        left -= content.len() as u64;
        visit(source(&name, kind, &content));
    }
}

/// An Electron archive for tests: a list, then the files one after another.
#[cfg(test)]
pub fn build_asar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut list = serde_json::json!({ "files": {} });
    let mut content = Vec::new();
    for (path, data) in files {
        let mut place = &mut list;
        for part in path.split('/') {
            place = &mut place["files"][part];
        }
        *place = serde_json::json!({ "size": data.len(), "offset": content.len().to_string() });
        content.extend_from_slice(data);
    }
    let list = list.to_string();
    let padded = list.len().div_ceil(4) * 4;
    let mut out = Vec::new();
    for number in [4, padded + 8, padded + 4, list.len()] {
        out.extend_from_slice(&(number as u32).to_le_bytes());
    }
    out.extend_from_slice(list.as_bytes());
    out.resize(16 + padded, 0);
    out.extend_from_slice(&content);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn electron_archives_name_their_files() {
        let data = build_asar(&[("main.js", b"hello"), ("lib/a.js", b"world")]);
        let source = source("app.asar", Kind::Web, &data);
        let at = memchr::memmem::find(&data, b"world").unwrap();
        assert_eq!(source.name_at(at), "app.asar/lib/a.js");
        assert_eq!(source.name_at(0), "app.asar");
        // Damaged lists are ignored instead of trusted.
        for broken in [
            &data[..20],
            b"\x04\0\0\0\xff\xff\xff\xff\0\0\0\0\xff\xff\xff\xff",
        ] {
            assert!(asar_files(broken).is_none());
        }
    }
}
