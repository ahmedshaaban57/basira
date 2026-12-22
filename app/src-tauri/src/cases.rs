//! Saved cases: `%LOCALAPPDATA%\Basira\cases\<id>`. A file's case holds a
//! read-only copy called `sample.bin`, which nothing here ever opens or runs.

use basira_core::folder::FolderReport;
use basira_core::report::{Level, Report};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
const SAMPLE: &str = "sample.bin";
const CASE: &str = "case.json";
const REPORT: &str = "report.json";

pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    File,
    Folder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checked {
    Match,
    Mismatch,
    /// The site named no checksum.
    NotGiven,
}

/// Where a download came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub url: String,
    pub final_url: String,
    pub checksum: Checked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Case {
    /// The file's SHA-256, or `folder-` and a hash of the folder's path.
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// Where it came from.
    pub source: String,
    pub size: u64,
    /// Seconds since 1970.
    pub added: u64,
    pub status: Status,
    /// What is happening now, for people.
    pub step: Option<String>,
    pub deep: bool,
    pub description: String,
    pub score: Option<u32>,
    pub level: Option<Level>,
    pub error: Option<String>,
    /// Goes up each time a new report is saved.
    pub revision: u32,
    /// Only for downloads.
    #[serde(default)]
    pub origin: Option<Origin>,
}

impl Case {
    fn new(id: String, kind: Kind, name: String, source: String, size: u64) -> Self {
        Self {
            id,
            kind,
            name,
            source,
            size,
            added: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            status: Status::Queued,
            step: None,
            deep: false,
            description: String::new(),
            score: None,
            level: None,
            error: None,
            revision: 0,
            origin: None,
        }
    }
}

/// Everything the screen shows about one case.
#[derive(Debug, Serialize)]
pub struct Details {
    pub case: Case,
    pub report: Option<Report>,
    pub folder: Option<FolderReport>,
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn default_root() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|p| Path::new(&p).join("Basira").join("cases"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Ids come from the screen, so they must never name a path outside the store.
    pub fn folder(&self, id: &str) -> Result<PathBuf> {
        let hash = id.strip_prefix("folder-").unwrap_or(id);
        let valid = hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if valid {
            Ok(self.root.join(id))
        } else {
            Err("There is no such case.".into())
        }
    }

    pub fn sample(&self, id: &str) -> Result<PathBuf> {
        Ok(self.folder(id)?.join(SAMPLE))
    }

    pub fn load(&self, id: &str) -> Result<Case> {
        read_json(&self.folder(id)?.join(CASE))
    }

    pub fn save(&self, case: &Case) -> Result<()> {
        write_json(&self.folder(&case.id)?.join(CASE), case)
    }

    /// Newest first. Damaged cases are left out.
    pub fn list(&self) -> Vec<Case> {
        let mut cases: Vec<Case> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| self.load(entry.file_name().to_str()?).ok())
            .collect();
        cases.sort_by(|a, b| b.added.cmp(&a.added).then_with(|| a.name.cmp(&b.name)));
        cases
    }

    pub fn details(&self, id: &str) -> Result<Details> {
        let case = self.load(id)?;
        let path = self.folder(id)?.join(REPORT);
        let (mut report, mut folder) = (None, None);
        if path.is_file() {
            match case.kind {
                Kind::File => report = Some(read_json(&path)?),
                Kind::Folder => folder = Some(read_json(&path)?),
            }
        }
        Ok(Details {
            case,
            report,
            folder,
        })
    }

    pub fn save_report(&self, case: &mut Case, report: &impl Serialize) -> Result<()> {
        write_json(&self.folder(&case.id)?.join(REPORT), report)?;
        case.revision += 1;
        self.save(case)
    }

    /// Adds a file or a folder. The flag says whether the case is new.
    pub fn add(&self, path: &Path) -> Result<(Case, bool)> {
        let problem = |e: io::Error| format!("Could not read {}: {}", path.display(), explain(&e));
        let meta = fs::metadata(path).map_err(problem)?;
        if meta.is_dir() {
            self.add_folder(path)
        } else if !meta.is_file() {
            Err(format!("{} is not a file or a folder.", path.display()))
        } else if meta.len() > MAX_FILE {
            Err(format!("{} is larger than 2 GB.", path.display()))
        } else if basira_core::folder::is_online_only(&meta) {
            Err(format!(
                "{} is only online, so reading it would download it. In File Explorer, choose \"Always keep on this device\" first.",
                path.display()
            ))
        } else {
            self.add_file(path)
        }
    }

    fn add_folder(&self, path: &Path) -> Result<(Case, bool)> {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let hash = hex(&Sha256::digest(
            path.to_string_lossy().to_lowercase().as_bytes(),
        ));
        let id = format!("folder-{hash}");
        if let Ok(case) = self.load(&id) {
            return Ok((case, false));
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let case = Case::new(id, Kind::Folder, name, path.display().to_string(), 0);
        fs::create_dir_all(self.folder(&case.id)?).map_err(|e| e.to_string())?;
        self.save(&case)?;
        Ok((case, true))
    }

    /// A fresh name for a file that is still arriving.
    pub fn incoming(&self) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        self.root
            .join(format!("incoming-{}-{number}.tmp", std::process::id()))
    }

    fn add_file(&self, path: &Path) -> Result<(Case, bool)> {
        let incoming = self.incoming();
        let result = self.copy_in(path, &incoming);
        // Already moved into its case when everything went well.
        let _ = remove_file(&incoming);
        result
    }

    fn copy_in(&self, path: &Path, incoming: &Path) -> Result<(Case, bool)> {
        let problem = |e: io::Error| format!("Could not copy {}: {}", path.display(), explain(&e));
        let mut from = File::open(path).map_err(problem)?;
        let mut to = File::create_new(incoming).map_err(problem)?;
        let mut hash = Sha256::new();
        let mut size = 0;
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            let n = from.read(&mut buffer).map_err(problem)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > MAX_FILE {
                return Err(format!("{} is larger than 2 GB.", path.display()));
            }
            hash.update(&buffer[..n]);
            to.write_all(&buffer[..n]).map_err(problem)?;
        }
        drop(to);
        let id = hex(&hash.finalize());
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let case = Case::new(id, Kind::File, name, path.display().to_string(), size);
        self.keep(incoming, case)
    }

    /// Turns a finished download into a case. Windows gets the usual mark for
    /// files from the internet, so it stays careful with the copy as well.
    pub fn adopt(
        &self,
        incoming: &Path,
        id: &str,
        name: &str,
        size: u64,
        origin: Origin,
    ) -> Result<(Case, bool)> {
        #[cfg(windows)]
        {
            let mut mark = incoming.as_os_str().to_owned();
            mark.push(":Zone.Identifier");
            fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n")
                .map_err(|e| format!("Could not mark the download: {}", explain(&e)))?;
        }
        let mut case = Case::new(id.into(), Kind::File, name.into(), origin.url.clone(), size);
        case.origin = Some(origin.clone());
        let (mut case, new) = self.keep(incoming, case)?;
        if !new {
            // The same file as before, but this download may carry a warning.
            case.origin = Some(origin);
            self.save(&case)?;
        }
        Ok((case, new))
    }

    fn keep(&self, incoming: &Path, case: Case) -> Result<(Case, bool)> {
        let problem = |e: io::Error| format!("Could not save {}: {}", case.name, explain(&e));
        let sample = self.sample(&case.id)?;
        if let Ok(known) = self.load(&case.id)
            && sample.is_file()
        {
            return Ok((known, false));
        }
        fs::create_dir_all(self.folder(&case.id)?).map_err(problem)?;
        fs::rename(incoming, &sample).map_err(problem)?;
        let mut permissions = fs::metadata(&sample).map_err(problem)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&sample, permissions).map_err(problem)?;
        self.save(&case)?;
        Ok((case, true))
    }

    /// Deletes Basira's own copy and reports. The original stays where it is.
    pub fn remove(&self, id: &str) -> Result<()> {
        let folder = self.folder(id)?;
        let problem = |e: io::Error| format!("Could not remove the case: {}", explain(&e));
        // First, so a case that is only half removed no longer shows up.
        fs::remove_file(folder.join(CASE)).map_err(problem)?;
        let sample = folder.join(SAMPLE);
        if sample.exists() {
            remove_file(&sample).map_err(problem)?;
        }
        fs::remove_dir_all(folder).map_err(problem)
    }
}

/// Windows refuses to delete a read-only file.
#[allow(clippy::permissions_set_readonly_false)]
pub fn remove_file(path: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    if permissions.readonly() {
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions)?;
    }
    fs::remove_file(path)
}

pub fn explain(error: &io::Error) -> String {
    match error.raw_os_error() {
        // ERROR_VIRUS_INFECTED and ERROR_VIRUS_DELETED
        Some(225 | 226) => {
            "your antivirus blocked it. Basira doesn't work around that, so this file can't be studied here.".into()
        }
        // ERROR_SHARING_VIOLATION
        Some(32) => "another program is using it.".into(),
        _ => match error.kind() {
            io::ErrorKind::NotFound => "it doesn't exist.".into(),
            io::ErrorKind::PermissionDenied => "Windows doesn't allow it.".into(),
            _ => error.to_string(),
        },
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = fs::read(path).map_err(|_| "There is no such case.".to_owned())?;
    serde_json::from_slice(&bytes)
        .map_err(|_| "This case is damaged. Remove it and add it again.".to_owned())
}

/// Written beside the old file first, so a crash never leaves half a file.
pub fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let new = path.with_extension("new");
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    fs::write(&new, bytes)
        .and_then(|()| fs::rename(&new, path))
        .map_err(|e| format!("Could not save the case: {}", explain(&e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        (dir, store)
    }

    #[test]
    fn a_file_is_copied_once_read_only_and_can_be_removed() {
        let (dir, store) = store();
        let file = dir.path().join("عينة.txt");
        fs::write(&file, "abc").unwrap();
        let (case, new) = store.add(&file).unwrap();
        assert!(new);
        assert_eq!(
            case.id,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!((case.name.as_str(), case.size), ("عينة.txt", 3));
        let sample = store.sample(&case.id).unwrap();
        assert_eq!(fs::read(&sample).unwrap(), b"abc");
        assert!(fs::metadata(&sample).unwrap().permissions().readonly());

        assert!(!store.add(&file).unwrap().1);
        assert_eq!(store.list().len(), 1);
        // No half-copied files stay behind.
        assert_eq!(fs::read_dir(store.root()).unwrap().count(), 1);

        store.remove(&case.id).unwrap();
        assert_eq!(fs::read_dir(store.root()).unwrap().count(), 0);
        assert!(file.exists());
    }

    #[test]
    fn a_folder_is_not_copied() {
        let (dir, store) = store();
        let app = dir.path().join("App");
        fs::create_dir(&app).unwrap();
        fs::write(app.join("a.txt"), "x").unwrap();
        let (case, _) = store.add(&app).unwrap();
        assert_eq!((case.kind, case.name.as_str()), (Kind::Folder, "App"));
        let saved = fs::read_dir(store.root().join(&case.id)).unwrap().count();
        assert_eq!(saved, 1, "only case.json");
        store.remove(&case.id).unwrap();
        assert!(app.join("a.txt").exists());
    }

    #[test]
    fn ids_cannot_leave_the_store() {
        let (_dir, store) = store();
        for id in [
            "..",
            "../x",
            "",
            "folder-..",
            "C:\\Windows",
            &"A".repeat(64),
        ] {
            assert!(store.load(id).is_err());
            assert!(store.remove(id).is_err());
        }
    }

    #[test]
    fn a_missing_file_gives_a_sentence() {
        let (dir, store) = store();
        let error = store.add(&dir.path().join("gone.exe")).unwrap_err();
        assert!(error.ends_with("it doesn't exist."), "{error}");
    }
}
