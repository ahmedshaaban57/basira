//! Opens packages, such as a zipped project, a browser extension or a Linux
//! package, so that the app inside can be studied like an installed one.
//!
//! The files go into a new temporary folder and are deleted afterwards. They
//! are only read, never run.

use crate::config::Config;
use crate::folder;
use crate::identify::{CARRIED, CARRIED_MSI};
use crate::report::{Format, Report};
use crate::tools::{self, ToolReport};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const MAX_FILES: usize = 50_000;
const MAX_BYTES: u64 = 3 * 1024 * 1024 * 1024;
/// Packages in packages, such as the app in a setup file.
const MAX_DEPTH: usize = 3;

pub struct Unpacked {
    /// Deleted together with this.
    _keep: TempDir,
    /// The app's own folder. A package often holds just one.
    pub folder: PathBuf,
    /// What a Linux package says about itself.
    pub card: Option<folder::Card>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Zip,
    Tar,
    Gzip,
    /// The `ar` archive that Debian packages are.
    Ar,
    /// Everything else that 7-Zip can open.
    Seven,
    /// A setup file made with Inno Setup.
    Inno,
    /// A setup file made with NSIS.
    Nsis,
    /// A setup program that only holds a ZIP archive.
    Carried,
    /// A setup program that only starts an MSI package it holds.
    CarriedMsi,
}

/// What a package with this start is called.
pub fn describe(name: &str, data: &[u8]) -> Option<&'static str> {
    let ending = crate::identify::extension(name);
    Some(match kind(data)? {
        Kind::Zip => return None,
        Kind::Tar if ending == "gem" => "Ruby package (gem)",
        Kind::Tar => "Tar archive",
        Kind::Gzip if ending == "crate" => "Rust package (crate)",
        Kind::Gzip if matches!(&*ending, "tgz" | "gz") => "Compressed archive (tar.gz)",
        Kind::Gzip => "Compressed file (gzip)",
        Kind::Ar => "Linux package (DEB)",
        Kind::Inno | Kind::Nsis | Kind::Carried | Kind::CarriedMsi => return None,
        Kind::Seven => match () {
            _ if data.starts_with(b"\xed\xab\xee\xdb") => "Linux package (RPM)",
            _ if is_app_image(data) => "Linux app (AppImage)",
            _ if data.starts_with(b"MSCF") => "Windows cabinet file (CAB)",
            _ if data.starts_with(b"Rar!") => "RAR archive",
            _ if data.starts_with(b"7z") => "7-Zip archive",
            _ if is_disk_image(data) => "macOS disk image (DMG)",
            _ if data.starts_with(b"xar!") => "macOS installer package (PKG)",
            _ => "Compressed archive",
        },
    })
}

fn is_app_image(data: &[u8]) -> bool {
    data.starts_with(b"\x7fELF") && data.get(8..11) == Some(b"AI\x02")
}

/// Its mark is at the end, in the last 512 bytes.
fn is_disk_image(data: &[u8]) -> bool {
    let end = data.len().checked_sub(512);
    end.is_some_and(|at| data[at..].starts_with(b"koly"))
}

fn kind(data: &[u8]) -> Option<Kind> {
    const SEVEN: [&[u8]; 8] = [
        b"7z\xbc\xaf\x27\x1c",
        b"Rar!\x1a\x07",
        b"MSCF\0\0\0\0",
        b"\xfd7zXZ\0",
        b"BZh",
        b"\x28\xb5\x2f\xfd",
        b"\xed\xab\xee\xdb",
        b"xar!",
    ];
    Some(match data {
        // Chrome puts a signature before the ZIP file.
        _ if data.starts_with(b"PK\x03\x04") || data.starts_with(b"Cr24") => Kind::Zip,
        _ if data.starts_with(b"\x1f\x8b") => Kind::Gzip,
        _ if data.starts_with(b"!<arch>\ndebian-binary") => Kind::Ar,
        _ if data.get(257..262) == Some(b"ustar") => Kind::Tar,
        _ if SEVEN.iter().any(|s| data.starts_with(s)) => Kind::Seven,
        _ if is_app_image(data) || is_disk_image(data) => Kind::Seven,
        _ => return None,
    })
}

/// The first and last bytes, which is all that `kind` looks at.
fn edges(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let mut data = Vec::new();
    (&mut file).take(1024).read_to_end(&mut data)?;
    let size = file.metadata()?.len();
    if size > 2048 {
        file.seek(SeekFrom::Start(size - 512))?;
        file.read_to_end(&mut data)?;
    }
    Ok(data)
}

/// Which kind of setup program a file is.
fn setup_kind(path: &Path) -> Option<Kind> {
    let report = crate::analyze_file(path, &crate::Options::default()).ok()?;
    match report.identity.installer.as_deref()? {
        "Inno Setup" => Some(Kind::Inno),
        "NSIS" => Some(Kind::Nsis),
        CARRIED => Some(Kind::Carried),
        CARRIED_MSI => Some(Kind::CarriedMsi),
        _ => None,
    }
}

/// Whether the file is a box around an app. Documents and single archives of
/// Java or Android code are read as they are.
fn is_package(report: &Report) -> bool {
    let i = &report.identity;
    let ending = crate::identify::extension(&report.file.name);
    let is_document = [
        "docx", "xlsx", "pptx", "docm", "xlsm", "odt", "ods", "odp", "epub", "jar", "asar",
    ];
    match i.format {
        _ if is_document.contains(&&*ending) => false,
        Format::Zip | Format::Msi => true,
        Format::Other | Format::Elf => true,
        Format::Pe32 | Format::Pe32Plus => {
            matches!(
                i.installer.as_deref(),
                Some("NSIS" | "Inno Setup" | CARRIED | CARRIED_MSI)
            )
        }
        _ => false,
    }
}

/// Unpacks a scanned file when it is a package. `None` means it isn't one, or
/// that it needs 7-Zip and there is none; a sentence then says so.
pub fn open(report: &Report, path: &Path) -> (Option<Unpacked>, Vec<String>) {
    if !is_package(report) {
        return (None, Vec::new());
    }
    let is_setup = report.identity.installer.is_some();
    let is_inno = report.identity.installer.as_deref() == Some("Inno Setup");
    let kind = match edges(path).ok().and_then(|data| kind(&data)) {
        _ if is_inno => Kind::Inno,
        _ if report.identity.installer.as_deref() == Some(CARRIED) => Kind::Carried,
        _ if report.identity.installer.as_deref() == Some(CARRIED_MSI) => Kind::CarriedMsi,
        _ if is_setup => Kind::Nsis,
        Some(kind) => kind,
        None => return (None, Vec::new()),
    };
    let Ok(keep) = tempfile::Builder::new().prefix("basira-").tempdir() else {
        return (None, vec!["There was no room to unpack this file.".into()]);
    };
    let mut job = Job {
        files: 0,
        bytes: 0,
        left_out: 0,
        card: None,
        notes: Vec::new(),
    };
    // The folder's name helps to find the main program in it.
    let stem = report.file.name.split('.').next().unwrap_or_default();
    let target = keep.path().join(safe(stem).unwrap_or_else(|| "app".into()));
    let done = match report.identity.format {
        Format::Msi => job.msi(path, keep.path(), &target, &[]),
        _ => job.unpack(path, &report.file.name, kind, &target, 0),
    };
    // Without other tools, such a setup file is studied as the program it is.
    let may_ask = report.tools.iter().any(|t: &ToolReport| t.tool == "7zip");
    let done = match done {
        Err(_) if kind == Kind::CarriedMsi => return (None, Vec::new()),
        Err(_) if kind == Kind::Nsis && !may_ask => return (None, Vec::new()),
        Err(_) if kind == Kind::Nsis => job.seven(path, &target).map(|()| job.inner(&target, 0)),
        done => done,
    };
    if let Err(problem) = done {
        let text = format!("Basira could not open what is packed inside: {problem}");
        return (None, vec![text]);
    }
    if job.files == 0 {
        return (None, job.notes);
    }
    if job.left_out > 0 {
        job.notes.push(format!(
            "{} item(s) in the package were left out, because they were damaged, too large, links or had unsafe names.",
            job.left_out
        ));
    }
    // The setup program's own helpers.
    if is_setup {
        let _ = std::fs::remove_dir_all(target.join("$PLUGINSDIR"));
    }
    if kind == Kind::Ar {
        job.read_control(&target);
    }
    let folder = only_folder(target);
    let (notes, card) = (job.notes, job.card);
    let unpacked = Unpacked {
        _keep: keep,
        folder,
        card,
        notes,
    };
    (Some(unpacked), Vec::new())
}

/// Goes down as long as there is just one folder and nothing else.
fn only_folder(mut folder: PathBuf) -> PathBuf {
    for _ in 0..4 {
        let Ok(list) = std::fs::read_dir(&folder) else {
            break;
        };
        let list: Vec<PathBuf> = list.flatten().map(|e| e.path()).collect();
        match &list[..] {
            [only] if only.is_dir() => folder = only.clone(),
            _ => break,
        }
    }
    folder
}

struct Job {
    files: usize,
    bytes: u64,
    left_out: usize,
    card: Option<folder::Card>,
    notes: Vec<String>,
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl Job {
    fn unpack(
        &mut self,
        path: &Path,
        name: &str,
        kind: Kind,
        into: &Path,
        depth: usize,
    ) -> Result<(), String> {
        std::fs::create_dir_all(into).map_err(text)?;
        let file = || File::open(path).map(BufReader::new).map_err(text);
        match kind {
            Kind::Zip => self.zip(file()?, into)?,
            Kind::Tar => self.tar(file()?, into)?,
            Kind::Ar => self.ar(file()?, into)?,
            Kind::Gzip => {
                // Without looking inside, nothing says whether it holds a tar archive.
                let mut stream = flate2::read::MultiGzDecoder::new(file()?);
                let mut head = Vec::new();
                (&mut stream)
                    .take(512)
                    .read_to_end(&mut head)
                    .map_err(text)?;
                let is_tar = head.get(257..262) == Some(b"ustar");
                let all = io::Cursor::new(head).chain(stream);
                if is_tar {
                    self.tar(all, into)?;
                } else {
                    let stem = name.strip_suffix(".gz").unwrap_or(name);
                    let stem = stem.rsplit('/').next().unwrap_or(stem);
                    self.save(all, stem, into);
                }
            }
            Kind::Seven => self.seven(path, into)?,
            Kind::Inno => self.inno(path, into)?,
            Kind::Nsis => self.nsis(path, into)?,
            Kind::Carried => {
                let data = std::fs::read(path).map_err(text)?;
                let end = crate::structure::parse(&data).and_then(|s| Some(s.overlay?.offset));
                let appended = end.and_then(|at| data.get(at as usize..));
                let zip = crate::identify::carried_zip(&data, appended.unwrap_or_default());
                self.zip(io::Cursor::new(zip.ok_or("the archive is damaged")?), into)?;
                self.pro_setup(into);
            }
            Kind::CarriedMsi => self.carried_msi(path, into)?,
        }
        let mut start = Vec::new();
        file()?.take(4).read_to_end(&mut start).map_err(text)?;
        if start == RPM {
            self.rpm(file()?, into)?;
        }
        if depth < MAX_DEPTH {
            self.inner(into, depth);
        }
        Ok(())
    }

    /// Packages that only wrap the next one: the data of Linux packages, and
    /// the app in setup files made by electron-builder.
    fn inner(&mut self, folder: &Path, depth: usize) {
        let limits = folder::Limits::default();
        let files = folder::walk(folder, &limits, &mut Vec::new());
        // A project's own test files stay as they are.
        let few = files.len() <= 3;
        let alone = files.len() == 1;
        for file in files {
            let lower = file.relative.to_ascii_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            let setup = (alone && name.ends_with(".exe"))
                .then(|| setup_kind(&file.path))
                .flatten();
            let wraps = setup.is_some()
                || alone
                    && [".zip", ".7z", ".gz", ".tgz"]
                        .iter()
                        .any(|e| name.ends_with(e))
                || name.ends_with("-full.nupkg")
                || lower.starts_with("$pluginsdir/app-")
                || matches!(name, "payload~" | "payload")
                || name.starts_with("data.tar")
                || few && name.starts_with("control.tar")
                || few && (name.ends_with(".tar") || name.ends_with(".cpio"))
                || few && (name.ends_with(".hfs") || name.ends_with(".apfs"))
                || few && (name.ends_with(".msix") || name.ends_with(".appx"));
            // Opening a new file makes the virus scanner read it, which is slow.
            if !wraps {
                continue;
            }
            let Some(kind) = setup
                .or_else(|| kind(&edges(&file.path).ok()?))
                .or_else(|| few.then_some(Kind::Seven))
            else {
                continue;
            };
            let into = folder.join(format!("{}-files", name.trim_start_matches('$')));
            if self
                .unpack(&file.path, name, kind, &into, depth + 1)
                .is_ok()
                && std::fs::read_dir(&into).is_ok_and(|mut l| l.next().is_some())
            {
                let _ = std::fs::remove_file(&file.path);
            }
        }
    }

    fn save(&mut self, mut data: impl Read, name: &str, into: &Path) {
        let path = match safe(name) {
            Some(path) if self.files < MAX_FILES && self.bytes < MAX_BYTES => into.join(path),
            _ => {
                self.left_out += 1;
                return;
            }
        };
        let room = MAX_BYTES.saturating_sub(self.bytes);
        let mut write = || -> io::Result<u64> {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            // `create_new` keeps the first of two files with the same name.
            let mut file = BufWriter::new(File::create_new(&path)?);
            let size = io::copy(&mut (&mut data).take(room), &mut file)?;
            file.flush()?;
            Ok(size)
        };
        match write() {
            Ok(size) => {
                self.files += 1;
                self.bytes += size;
            }
            Err(_) => self.left_out += 1,
        }
    }

    fn zip(&mut self, file: impl Read + Seek, into: &Path) -> Result<(), String> {
        let mut archive = zip::ZipArchive::new(file).map_err(text)?;
        for index in 0..archive.len() {
            let Ok(entry) = archive.by_index(index) else {
                self.left_out += 1;
                continue;
            };
            let Ok(name) = entry.name().map(|n| n.into_owned()) else {
                self.left_out += 1;
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            if entry.is_symlink() {
                self.left_out += 1;
                continue;
            }
            self.save(entry, &name, into);
        }
        Ok(())
    }

    fn tar(&mut self, mut stream: impl Read, into: &Path) -> Result<(), String> {
        let mut long: Option<String> = None;
        loop {
            let mut head = [0; 512];
            if stream.read_exact(&mut head).is_err() || head.iter().all(|b| *b == 0) {
                break;
            }
            let until_zero = |bytes: &[u8]| {
                let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
                String::from_utf8_lossy(&bytes[..end]).into_owned()
            };
            let size = octal(&head[124..136]).ok_or("the archive is damaged")?;
            let padding = size.next_multiple_of(512) - size;
            let mut content = (&mut stream).take(size);
            match head[156] {
                // Names over 100 letters come in a block of their own.
                b'L' | b'x' => {
                    let mut data = Vec::new();
                    (&mut content)
                        .take(1024 * 1024)
                        .read_to_end(&mut data)
                        .map_err(text)?;
                    long = match head[156] {
                        b'L' => Some(until_zero(&data)),
                        _ => pax_path(&data).or(long),
                    };
                }
                b'0' | 0 | b'7' => {
                    let start = until_zero(&head[345..500]);
                    let name = until_zero(&head[..100]);
                    let name = long.take().unwrap_or(match &*start {
                        "" => name,
                        // GNU's own kind of archive keeps other things there.
                        _ if &head[257..263] != b"ustar\0" => name,
                        start => format!("{start}/{name}"),
                    });
                    self.save(&mut content, &name, into);
                }
                b'1' | b'2' => {
                    long = None;
                    self.left_out += 1;
                }
                b'g' => {}
                _ => long = None,
            }
            // Whatever wasn't read, so that the next head is in its place.
            io::copy(&mut content, &mut io::sink()).map_err(text)?;
            io::copy(&mut (&mut stream).take(padding), &mut io::sink()).map_err(text)?;
        }
        Ok(())
    }

    fn ar(&mut self, mut stream: impl Read, into: &Path) -> Result<(), String> {
        let mut mark = [0; 8];
        stream.read_exact(&mut mark).map_err(text)?;
        let mut head = [0; 60];
        while stream.read_exact(&mut head).is_ok() {
            let field = |part: &[u8]| String::from_utf8_lossy(part).trim().to_owned();
            let name = field(&head[..16]);
            let size: u64 = field(&head[48..58])
                .parse()
                .map_err(|_| "the package is damaged")?;
            let mut content = (&mut stream).take(size);
            self.save(&mut content, name.trim_end_matches('/'), into);
            io::copy(&mut content, &mut io::sink()).map_err(text)?;
            io::copy(&mut (&mut stream).take(size % 2), &mut io::sink()).map_err(text)?;
        }
        Ok(())
    }

    fn seven(&mut self, path: &Path, into: &Path) -> Result<(), String> {
        let config = Config::load().unwrap_or_default();
        tools::unpack(
            path,
            into,
            MAX_BYTES.saturating_sub(self.bytes),
            false,
            &config,
        )?;
        // 7-Zip can make links, and nothing here may point elsewhere.
        for entry in walkdir::WalkDir::new(into).into_iter().flatten() {
            if entry.file_type().is_symlink() {
                let _ = std::fs::remove_file(entry.path());
                self.left_out += 1;
            } else if entry.file_type().is_file() {
                self.files += 1;
                self.bytes += entry.metadata().map_or(0, |m| m.len());
            }
        }
        Ok(())
    }
}

/// Where a file of an Inno Setup package belongs. `{app}` is the app's folder;
/// the other places, such as `{sys}`, become folders inside it.
fn inno_place(destination: &str) -> String {
    let path = destination.replace('\\', "/");
    let Some((place, rest)) = path.strip_prefix('{').and_then(|p| p.split_once('}')) else {
        return path;
    };
    let rest = rest.trim_start_matches('/');
    match place {
        "app" => rest.to_owned(),
        _ => format!("{place}/{rest}"),
    }
}

impl Job {
    fn nsis(&mut self, path: &Path, into: &Path) -> Result<(), String> {
        const MAX: u64 = 1024 * 1024 * 1024;
        let size = std::fs::metadata(path).map_err(text)?.len();
        if size > MAX {
            return Err("the setup file is too large".into());
        }
        let data = std::fs::read(path).map_err(text)?;
        let mut app = false;
        let done = crate::nsis::open(&data, |name, content| {
            app |= !name.starts_with("$PLUGINSDIR/") || name.starts_with("$PLUGINSDIR/app-");
            self.save(content, name, into);
        });
        match done {
            Some(()) if app => Ok(()),
            _ => Err("this kind of setup file is not known".into()),
        }
    }

    /// Inno Setup keeps its files in a way of its own, which 7-Zip can't read.
    fn inno(&mut self, path: &Path, into: &Path) -> Result<(), String> {
        // A damaged file may upset the reader, and then only this step fails.
        let read = std::panic::AssertUnwindSafe(|| self.inno_files(path, into));
        std::panic::catch_unwind(read).unwrap_or_else(|_| Err("the setup file is damaged".into()))
    }

    fn inno_files(&mut self, path: &Path, into: &Path) -> Result<(), String> {
        let mut setup = inno::Inno::open(path).map_err(text)?;
        let header = setup.header();
        if let Some(name) = header.app_name() {
            self.card = Some(folder::Card {
                name: name.to_owned(),
                about: header.app_comments().unwrap_or_default().to_owned(),
                place: "the setup file's own description".into(),
            });
        }
        let is_helper =
            |f: &inno::entry::File| f.destination().is_none_or(|d| d.starts_with("{tmp}"));
        let any = setup.file_entries().iter().any(|f| !is_helper(f));
        let mut files = setup.streaming_files(|e| !any || !is_helper(e.file()));
        while let Some(next) = files.next() {
            let (entry, data) = match next {
                Ok(next) => next,
                Err(problem) if self.files == 0 => return Err(text(problem)),
                // Files are packed together, so the ones after a damaged one are lost too.
                Err(_) => {
                    self.left_out += 1 + files.len();
                    break;
                }
            };
            let name = inno_place(entry.file().destination().unwrap_or_default());
            self.save(data, &name, into);
        }
        Ok(())
    }
}

/// What stands between two marks of a small XML file.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    Some(rest[..rest.find(end)?].trim())
}

impl Job {
    /// Setups made with proSetup keep the app in packages of their own, next to
    /// a text that says what it is. Only the app's files stay.
    fn pro_setup(&mut self, into: &Path) {
        let Ok(about) = std::fs::read_to_string(into.join("setup.xml")) else {
            return;
        };
        let Some(app) = between(&about, "<application>", "</application>") else {
            return;
        };
        let mut packages: Vec<PathBuf> = walkdir::WalkDir::new(into)
            .into_iter()
            .flatten()
            .map(walkdir::DirEntry::into_path)
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("psa")))
            .collect();
        // The first of two files with the same name stays.
        packages.sort_by_key(|p| (p.file_stem().is_none_or(|s| s != "main"), p.clone()));
        let before = self.files;
        for package in &packages {
            let data = std::fs::read(package).unwrap_or_default();
            let opened = crate::psa::open(&data, |name, content| self.save(content, name, into));
            match opened {
                Some(()) => _ = std::fs::remove_file(package),
                None => self.left_out += 1,
            }
        }
        if self.files == before {
            return;
        }
        let field = |name: &str| {
            let text = between(app, &format!("<{name}>"), &format!("</{name}>"));
            text.unwrap_or_default().to_owned()
        };
        self.card = Some(folder::Card {
            name: field("name"),
            about: field("longname"),
            place: "the setup file's own description".into(),
        });
        // The setup program's own parts.
        for name in ["setup.exe", "setup.pci", "setup.xml"] {
            let _ = std::fs::remove_file(into.join(name));
        }
        let texts = std::fs::read_dir(into.join("lang")).into_iter().flatten();
        for file in texts.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if name.starts_with("setup_") && name.ends_with(".xml") {
                let _ = std::fs::remove_file(file.path());
            }
        }
        // Folders that are empty now.
        for name in ["lang", "data"] {
            let _ = std::fs::remove_dir(into.join(name));
        }
    }
}

const RPM: &[u8] = b"\xed\xab\xee\xdb";

/// The part of an RPM package that lists its files.
#[derive(Default)]
struct RpmHeader {
    names: Vec<String>,
    sizes: Vec<u64>,
    modes: Vec<u16>,
    card: folder::Card,
}

fn rpm_header(mut file: impl Read) -> Option<RpmHeader> {
    let mut read = |size: usize| -> Option<Vec<u8>> {
        let mut data = Vec::new();
        (&mut file).take(size as u64).read_to_end(&mut data).ok()?;
        (data.len() == size && size < 64 * 1024 * 1024).then_some(data)
    };
    read(96)?;
    let mut part = |pad: bool| {
        let start = read(16)?;
        let number = |at: usize| Some(u32::from_be_bytes(start[at..at + 4].try_into().ok()?));
        let (count, size) = (number(8)? as usize, number(12)? as usize);
        if !start.starts_with(b"\x8e\xad\xe8") || count > 100_000 {
            return None;
        }
        let index = read(count * 16)?;
        let data = read(size)?;
        if pad {
            read((8 - size % 8) % 8)?;
        }
        Some((index, data))
    };
    part(true)?;
    let (index, data) = part(false)?;
    // Where a field starts and how many values it has.
    let field = |tag: u32| {
        let mut rows = index.as_chunks::<16>().0.iter();
        let row = rows.find(|r| r[..4] == tag.to_be_bytes())?;
        let number =
            |at: usize| u32::from_be_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
        Some((data.get(number(8) as usize..)?, number(12) as usize))
    };
    let texts = |tag| {
        let (data, count) = field(tag).unwrap_or_default();
        let texts = data.split(|b| *b == 0).take(count);
        texts
            .map(|t| String::from_utf8_lossy(t).into_owned())
            .collect::<Vec<_>>()
    };
    let numbers = |tag, width: usize| {
        let (data, count) = field(tag).unwrap_or_default();
        let values = data.chunks_exact(width).take(count);
        values
            .map(|v| v.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
            .collect::<Vec<u64>>()
    };
    let folders = texts(1118);
    let of = numbers(1116, 4);
    let names = texts(1117).into_iter().zip(of).map(|(name, folder)| {
        let folder = folders.get(folder as usize).map_or("", |f| f.as_str());
        format!("{}{name}", folder.trim_start_matches('/'))
    });
    let sizes = numbers(1028, 4);
    Some(RpmHeader {
        names: names.collect(),
        sizes: match sizes.is_empty() {
            true => numbers(5008, 8),
            false => sizes,
        },
        modes: numbers(1030, 2).into_iter().map(|m| m as u16).collect(),
        card: folder::Card {
            name: texts(1000).pop().unwrap_or_default(),
            about: texts(1004).into_iter().next().unwrap_or_default(),
            place: "the package's own description".into(),
        },
    })
}

impl Job {
    /// New RPM packages hold a short kind of archive that only makes sense with
    /// the list of files in the package's header. 7-Zip leaves it as it is.
    fn rpm(&mut self, file: impl Read, into: &Path) -> Result<(), String> {
        let Some(header) = rpm_header(file) else {
            return Ok(());
        };
        self.card = Some(header.card);
        let list = std::fs::read_dir(into).map_err(text)?.flatten();
        let Some(packed) = list.map(|e| e.path()).find(|p| {
            let mut start = Vec::new();
            let read = File::open(p).and_then(|f| f.take(6).read_to_end(&mut start));
            read.is_ok() && start == b"07070X"
        }) else {
            return Ok(());
        };
        let mut data = BufReader::new(File::open(&packed).map_err(text)?);
        let mut head = [0; 16];
        while data.read_exact(&mut head).is_ok() && head.starts_with(b"07070X") {
            let number = std::str::from_utf8(&head[6..14]).ok();
            let number = number.and_then(|n| usize::from_str_radix(n, 16).ok());
            let Some((name, size, mode)) = number.and_then(|n| {
                let mode = header.modes.get(n)?;
                Some((header.names.get(n)?, *header.sizes.get(n)?, *mode))
            }) else {
                return Err("its list of files is damaged.".into());
            };
            let is_folder = mode & 0o170000 == 0o040000;
            let size = if is_folder { 0 } else { size };
            let mut content = (&mut data).take(size);
            if mode & 0o170000 == 0o100000 {
                self.save(&mut content, name, into);
            } else if !is_folder {
                self.left_out += 1;
            }
            let _ = io::copy(&mut content, &mut io::sink());
            let _ = io::copy(&mut (&mut data).take((4 - size % 4) % 4), &mut io::sink());
        }
        drop(data);
        let _ = std::fs::remove_file(packed);
        Ok(())
    }

    /// Debian packages describe themselves in a small archive of their own.
    fn read_control(&mut self, target: &Path) {
        for entry in std::fs::read_dir(target).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "debian-binary" {
                let _ = std::fs::remove_file(entry.path());
            }
            if !name.starts_with("control.tar") || !entry.path().is_dir() {
                continue;
            }
            // Behind some kinds of compression there is one more folder.
            let mut files = walkdir::WalkDir::new(entry.path()).into_iter().flatten();
            let file = files.find(|e| e.file_name() == "control");
            if let Some(text) = file.and_then(|e| std::fs::read_to_string(e.path()).ok()) {
                let get = |key: &str| {
                    let found = text.lines().find_map(|l| l.strip_prefix(key));
                    found.unwrap_or_default().trim().to_owned()
                };
                self.card = Some(folder::Card {
                    name: get("Package:"),
                    about: get("Description:"),
                    place: "the package's own description".into(),
                });
            }
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

impl Job {
    /// An MSI package holds tables and archives. The files in the archives get
    /// the names and folders that the tables give them.
    /// `more` are archives from outside the package.
    fn msi(
        &mut self,
        path: &Path,
        room: &Path,
        target: &Path,
        more: &[&[u8]],
    ) -> Result<(), String> {
        let (raw, packed) = (room.join("raw"), room.join("packed"));
        std::fs::create_dir_all(&packed).map_err(text)?;
        let config = Config::load().unwrap_or_default();
        tools::unpack(path, &raw, MAX_BYTES, true, &config)?;
        for (number, archive) in more.iter().enumerate() {
            std::fs::write(raw.join(format!("more-{number}.cab")), archive).map_err(text)?;
        }
        let contents = crate::msi::read(&raw).unwrap_or_default();
        let mut found = std::collections::HashMap::new();
        let archives = std::fs::read_dir(&raw).map_err(text)?.flatten();
        for (number, archive) in archives.enumerate() {
            let start = edges(&archive.path()).unwrap_or_default();
            let into = packed.join(number.to_string());
            if !start.starts_with(b"MSCF") {
                continue;
            }
            if self.seven(&archive.path(), &into).is_err() {
                self.left_out += 1;
            }
            for file in std::fs::read_dir(into).into_iter().flatten().flatten() {
                found.insert(file.file_name(), file.path());
            }
        }
        // Counted again below, by their real names.
        self.files = 0;
        for (code, name) in &contents.files {
            let Some(from) = found.get(std::ffi::OsStr::new(code)) else {
                continue;
            };
            let Some(to) = safe(name).map(|n| target.join(n)) else {
                self.left_out += 1;
                continue;
            };
            if place(from, &to) {
                self.files += 1;
            } else {
                self.left_out += 1;
            }
        }
        if self.files == 0 && !contents.files.is_empty() {
            self.notes.push(format!(
                "This package lists {} files, but doesn't hold them. Windows keeps such a short copy after an installation, or the files come in archives next to it. The first ones are: {}.",
                contents.files.len(),
                contents.files.iter().take(8).map(|f| &*f.1).collect::<Vec<_>>().join(", ")
            ));
        }
        self.card = Some(folder::Card {
            name: contents.product,
            about: contents.about,
            place: "the package's own description".into(),
        });
        let _ = std::fs::remove_dir_all(raw);
        let _ = std::fs::remove_dir_all(packed);
        Ok(())
    }
}

impl Job {
    /// Setup programs often hold one MSI package for each kind of processor.
    /// The app is the one that gives the most files.
    fn carried_msi(&mut self, path: &Path, into: &Path) -> Result<(), String> {
        let data = std::fs::read(path).map_err(text)?;
        let end = crate::structure::parse(&data).and_then(|s| Some(s.overlay?.offset));
        let appended = end.and_then(|at| data.get(at as usize..));
        let appended = appended.unwrap_or_default();
        let archives = crate::identify::carried_cabinets(&data, appended);
        let room = tempfile::Builder::new().prefix("basira-").tempdir();
        let room = room.map_err(text)?;
        let mut best: Option<(Job, PathBuf)> = None;
        let packages = crate::identify::carried_msi(&data, appended);
        for (number, package) in packages.iter().take(8).enumerate() {
            let own = room.path().join(number.to_string());
            std::fs::create_dir_all(&own).map_err(text)?;
            let (file, files) = (own.join("setup.msi"), own.join("files"));
            std::fs::write(&file, package).map_err(text)?;
            let mut job = Job {
                files: 0,
                bytes: self.bytes,
                left_out: 0,
                card: None,
                notes: Vec::new(),
            };
            // One that can't be opened says nothing about the others.
            let done = job.msi(&file, &own, &files, &archives).is_ok();
            // All of them together may not fill the disk.
            self.bytes = job.bytes;
            if done && job.files > best.as_ref().map_or(0, |b| b.0.files) {
                best = Some((job, files));
            }
        }
        let (mut job, files) = best.ok_or("the package holds no files")?;
        for file in folder::walk(&files, &folder::Limits::default(), &mut Vec::new()) {
            if let Some(name) = safe(&file.relative) {
                place(&file.path, &into.join(name));
            }
        }
        job.bytes = self.bytes;
        *self = job;
        Ok(())
    }
}

/// Moves a file to its real name, but never over another one.
fn place(from: &Path, to: &Path) -> bool {
    let folder = to
        .parent()
        .is_some_and(|p| std::fs::create_dir_all(p).is_ok());
    folder && !to.exists() && std::fs::rename(from, to).is_ok()
}

fn octal(field: &[u8]) -> Option<u64> {
    // Sizes over 8 GB are written another way, and are too large anyway.
    let text = std::str::from_utf8(field).ok()?;
    let text = text.trim_matches(['\0', ' ']);
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

/// The path in a list of lines such as `27 path=folder/file`.
fn pax_path(data: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.lines().filter_map(|l| l.split_once(' '));
    lines.find_map(|(_, rest)| rest.strip_prefix("path=").map(str::to_owned))
}

/// A path that stays inside the folder and that Windows can write.
fn safe(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in name.split(['/', '\\']) {
        let part = match part {
            "" | "." => continue,
            ".." => return None,
            part => part.trim_end_matches(['.', ' ']),
        };
        let stem = part.split('.').next().unwrap_or(part).to_ascii_lowercase();
        let device = matches!(&*stem, "con" | "prn" | "aux" | "nul")
            || stem.len() == 4
                && (stem.starts_with("com") || stem.starts_with("lpt"))
                && stem.ends_with(|c: char| c.is_ascii_digit());
        let bad = |c: char| c.is_control() || r#"<>:"|?*"#.contains(c);
        if part.is_empty() || device || part.contains(bad) || part.len() > 200 {
            return None;
        }
        path.push(part);
    }
    (path.components().count() > 0).then_some(path)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{Options, analyze_file};

    /// A tar archive with these files.
    pub fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, data) in files {
            let mut head = [0u8; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            let size = format!("{:011o}", data.len());
            head[124..135].copy_from_slice(size.as_bytes());
            head[156] = b'0';
            head[257..263].copy_from_slice(b"ustar\0");
            out.extend(head);
            out.extend(*data);
            out.resize(out.len().next_multiple_of(512), 0);
        }
        out.resize(out.len() + 1024, 0);
        out
    }

    pub fn gzip(data: &[u8]) -> Vec<u8> {
        let mut out = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        out.write_all(data).unwrap();
        out.finish().unwrap()
    }

    fn deb(data: &[u8]) -> Vec<u8> {
        let mut out = b"!<arch>\n".to_vec();
        for (name, data) in [("debian-binary", &b"2.0\n"[..]), ("data.tar.gz", data)] {
            let head = format!(
                "{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
                0,
                0,
                0,
                100644,
                data.len()
            );
            out.extend(head.as_bytes());
            out.extend(data);
            if data.len() % 2 == 1 {
                out.push(b'\n');
            }
        }
        out
    }

    fn open_bytes(name: &str, data: &[u8]) -> Option<Unpacked> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, data).unwrap();
        let report = analyze_file(&path, &Options::default()).unwrap();
        open(&report, &path).0
    }

    #[test]
    fn tar_and_linux_packages_are_opened() {
        let files: &[(&str, &[u8])] = &[("tool-1.0/src/main.rs", b"fn main"), ("tool-1.0/a", b"")];
        let archive = gzip(&tar(files));
        for (name, data) in [("tool.tar.gz", archive.clone()), ("tool.tar", tar(files))] {
            let found = open_bytes(name, &data).unwrap();
            assert!(found.folder.ends_with("tool-1.0"), "{name}");
            let text = std::fs::read(found.folder.join("src/main.rs")).unwrap();
            assert_eq!(text, b"fn main");
            let place = found.folder.clone();
            drop(found);
            assert!(!place.exists(), "nothing stays behind");
        }
        let found = open_bytes("tool.deb", &deb(&archive)).unwrap();
        let inside = found.folder.join("src/main.rs");
        assert!(inside.is_file());
    }

    #[test]
    fn a_setup_program_that_holds_a_zip_is_opened() {
        let zipped = |name: &str| {
            let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            let plain = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            zip.start_file(name, plain).unwrap();
            zip.write_all(&[7; 200_000]).unwrap();
            zip.finish().unwrap().into_inner()
        };
        let Some(windows) = std::env::var_os("SystemRoot") else {
            return;
        };
        let program = std::fs::read(Path::new(&windows).join("System32/where.exe")).unwrap();
        let setup = |name| [program.clone(), zipped(name)].concat();
        let found = open_bytes("setup.exe", &setup("garden/garden.dll")).unwrap();
        assert!(found.folder.join("garden.dll").is_file());
        // Pictures in a program are not an app.
        assert!(open_bytes("setup.exe", &setup("garden/rose.png")).is_none());
        assert!(open_bytes("where.exe", &program).is_none());
    }

    #[test]
    fn packages_of_prosetup_are_opened() {
        let Some(windows) = std::env::var_os("SystemRoot") else {
            return;
        };
        let program = std::fs::read(Path::new(&windows).join("System32/where.exe")).unwrap();
        let about = "<proSetupConfig><application><name>Garden</name>\n\
            <longname>Garden - a planner for plants</longname></application>";
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let files: [(&str, &[u8]); 5] = [
            ("setup.exe", &[7; 200_000]),
            ("setup.xml", about.as_bytes()),
            ("garden.dll", b"shared"),
            ("lang/setup_de.xml", b"<x/>"),
            ("data/main.psa", &crate::psa::tests::package()),
        ];
        for (name, data) in files {
            zip.start_file(name, plain).unwrap();
            zip.write_all(data).unwrap();
        }
        let setup = [program, zip.finish().unwrap().into_inner()].concat();
        let found = open_bytes("setup.exe", &setup).unwrap();
        assert_eq!(found.card.unwrap().about, "Garden - a planner for plants");
        let list = std::fs::read_dir(&found.folder).unwrap().flatten();
        let mut names: Vec<_> = list.map(|e| e.file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["garden.dll", "more", "readme.txt"]);
    }

    #[test]
    fn a_package_that_is_alone_in_another_is_opened() {
        let zip = |files: &[(&str, &[u8])]| {
            let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            for (name, data) in files {
                let options = zip::write::SimpleFileOptions::default();
                zip.start_file(*name, options).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let app = zip(&[("garden.exe", b"MZ"), ("roses.txt", b"red")]);
        let outer = gzip(&tar(&[("build/Debug.zip", &app)]));
        let holds = |folder: &Path, name: &str| {
            let files = walkdir::WalkDir::new(folder).into_iter().flatten();
            files.filter(|f| f.file_name() == name).count() == 1
        };
        let found = open_bytes("build.tar.gz", &outer).unwrap();
        assert!(holds(&found.folder, "garden.exe"));
        assert!(!holds(&found.folder, "Debug.zip"));
        // Beside other files it is one of them.
        let outer = gzip(&tar(&[("a/Debug.zip", &app), ("a/readme.txt", b"hello")]));
        let found = open_bytes("build.tar.gz", &outer).unwrap();
        assert!(holds(&found.folder, "Debug.zip"));
        // Squirrel keeps the app in such a package, beside its own files.
        let outer = zip(&[("Update.exe", b"MZ"), ("garden-1.0-full.nupkg", &app)]);
        let found = open_bytes("setup.zip", &outer).unwrap();
        assert!(holds(&found.folder, "garden.exe"));
    }

    #[test]
    fn only_real_packages_are_opened() {
        let elf = crate::testfiles::elf();
        let mac = crate::testfiles::mach_o();
        let zip = b"PK\x03\x04 and so on".as_slice();
        for (name, data, expected) in [
            ("a.zip", zip, true),
            ("a.docx", zip, false),
            ("a.AppImage", elf.as_slice(), true),
            ("a.ps1", b"Write-Host hello", false),
            ("a.txt", b"Only some words.", false),
            ("a", mac.as_slice(), false),
        ] {
            let report = crate::analyze_bytes(name, data, &Options::default());
            assert_eq!(is_package(&report), expected, "{name}");
        }
    }

    #[test]
    fn disk_images_are_known_by_their_end() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.dmg");
        let mut data = vec![1; 5000];
        data.extend(b"koly");
        data.resize(5512, 0);
        std::fs::write(&path, &data).unwrap();
        assert_eq!(edges(&path).unwrap().len(), 1024 + 512);
        assert!(matches!(kind(&edges(&path).unwrap()), Some(Kind::Seven)));
    }

    #[test]
    fn a_file_never_takes_the_place_of_another() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("one"), "1").unwrap();
        std::fs::write(at("two"), "2").unwrap();
        assert!(place(&at("one"), &at("app/bin/tool")));
        assert!(!at("one").exists());
        assert!(!place(&at("two"), &at("app/bin/tool")));
        assert_eq!(std::fs::read(at("app/bin/tool")).unwrap(), b"1");
        assert!(!place(&at("missing"), &at("other")));
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        for bad in [
            "../x",
            "a/../../x",
            "C:/x",
            "a:b",
            "nul.txt",
            "COM1",
            "",
            "a/\u{7}",
        ] {
            assert_eq!(safe(bad), None, "{bad}");
        }
        // A path from the root starts in the folder instead.
        assert_eq!(safe("/etc/x").unwrap(), Path::new("etc/x"));
        assert_eq!(safe(r"a\b.").unwrap(), Path::new("a/b"));
        let evil: &[(&str, &[u8])] = &[("../evil.txt", b"x"), ("good.txt", b"x"), ("b.txt", b"")];
        let found = open_bytes("x.tar", &tar(evil)).unwrap();
        assert_eq!(std::fs::read_dir(&found.folder).unwrap().count(), 2);
        assert!(found.notes[0].starts_with("1 item"), "{:?}", found.notes);
    }

    #[test]
    fn an_inner_archive_goes_only_when_its_files_came_out() {
        let bad = tar(&[("../x", b"x")]);
        let good = tar(&[("x", b"x")]);
        for (inner, stays) in [(bad, true), (good, false)] {
            let found = open_bytes("x.tar", &tar(&[("data.tar", &inner), ("a.txt", b"a")]));
            let folder = found.as_ref().unwrap().folder.clone();
            assert_eq!(folder.join("data.tar").exists(), stays);
            assert_eq!(folder.join("data.tar-files/x").exists(), !stays);
        }
    }

    #[test]
    fn damaged_packages_are_no_problem() {
        let good = gzip(&tar(&[("a.txt", b"hello")]));
        for data in [
            &good[..20],
            b"PK\x03\x04garbage",
            b"!<arch>\ndebian-binary   xx",
        ] {
            assert!(open_bytes("x.bin", data).is_none());
        }
        assert!(open_bytes("notes.txt", b"just a text").is_none());
    }

    /// One header part of an RPM package: a tag, its type, its count, its data.
    fn rpm_part(fields: &[(u32, u32, u32, &[u8])]) -> Vec<u8> {
        let (mut index, mut data) = (Vec::new(), Vec::<u8>::new());
        for (tag, kind, count, value) in fields {
            for number in [*tag, *kind, data.len() as u32, *count] {
                index.extend(number.to_be_bytes());
            }
            data.extend(*value);
        }
        let mut part = b"\x8e\xad\xe8\x01\0\0\0\0".to_vec();
        part.extend((fields.len() as u32).to_be_bytes());
        part.extend((data.len() as u32).to_be_bytes());
        part.extend(index);
        part.extend(data);
        part
    }

    #[test]
    fn reads_the_newest_kind_of_rpm() {
        let mut package = RPM.to_vec();
        package.resize(96, 0);
        let mut signature = rpm_part(&[(1, 6, 1, b"abc\0")]);
        signature.resize(signature.len() + 4, 0);
        package.extend(signature);
        package.extend(rpm_part(&[
            (1000, 6, 1, b"tidy\0"),
            (1004, 9, 1, b"Sorts files\0"),
            (1028, 4, 3, &[0, 0, 0, 5, 0, 0, 0, 3, 0, 0, 0, 2]),
            (1030, 3, 3, &[0x81, 0xa4, 0xa1, 0xff, 0x81, 0xa4]),
            (1116, 4, 3, &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
            (1117, 8, 3, b"tidy\0link\0evil\0"),
            (1118, 8, 2, b"/usr/bin/\0/../\0"),
        ]));
        let folder = tempfile::tempdir().unwrap();
        let packed =
            b"07070X00000000\0\0hello\0\0\x0007070X00000001\0\0abc\x0007070X00000002\0\0no\0\x0007070100";
        std::fs::write(folder.path().join("tidy.cpio"), packed).unwrap();
        let mut job = Job {
            files: 0,
            bytes: 0,
            left_out: 0,
            card: None,
            notes: Vec::new(),
        };
        job.rpm(&package[..], folder.path()).unwrap();
        let program = std::fs::read(folder.path().join("usr/bin/tidy")).unwrap();
        assert_eq!(program, b"hello");
        let card = job.card.unwrap();
        assert_eq!((&*card.name, &*card.about), ("tidy", "Sorts files"));
        // The link and the name that points outside are left out.
        assert_eq!((job.files, job.left_out), (1, 2));
        assert!(!folder.path().join("tidy.cpio").exists());
        // Damaged packages are no reason to stop.
        for end in 0..package.len() {
            let _ = rpm_header(&package[..end]);
        }
    }

    #[test]
    fn files_of_inno_setup_get_their_place() {
        for (from, to) in [
            (r"{app}\bin\notes.exe", "bin/notes.exe"),
            (r"{sys}\notes.dll", "sys/notes.dll"),
            ("plain.txt", "plain.txt"),
            ("{app}", ""),
        ] {
            assert_eq!(inno_place(from), to);
        }
        assert_eq!(safe(&inno_place(r"{app}\..\..\evil.exe")), None);
    }

    #[test]
    fn a_damaged_inno_setup_file_gives_a_sentence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("setup.exe");
        let mut data = crate::testfiles::Pe {
            text: b"Inno Setup Setup Data (6.4.0)",
            overlay: &[0x5a; 4000],
            ..Default::default()
        }
        .build();
        for size in [data.len(), data.len() - 1500] {
            data.truncate(size);
            std::fs::write(&path, &data).unwrap();
            let report = analyze_file(&path, &Options::default()).unwrap();
            assert_eq!(report.identity.installer.as_deref(), Some("Inno Setup"));
            let (files, problems) = open(&report, &path);
            assert!(files.is_none());
            assert!(
                problems[0].starts_with("Basira could not open"),
                "{problems:?}"
            );
        }
    }
}
