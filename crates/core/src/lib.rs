//! Basira's first-look engine. It only ever reads files; it never runs them.

pub mod apk;
pub mod bundle;
pub mod config;
pub mod folder;
pub mod hashes;
pub mod identify;
pub mod installed;
pub mod msi;
mod nsis;
mod packed;
mod petite;
pub mod project;
mod psa;
pub mod report;
mod resources;
pub mod scan;
pub mod score;
pub mod signature;
pub mod strings;
pub mod structure;
pub mod study;
mod tlsh;
pub mod tools;
pub mod unpack;
pub mod upx;
pub mod yara;

#[cfg(test)]
mod golden;
#[cfg(test)]
mod testfiles;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use config::Config;
pub use report::Report;
pub use yara::RuleSet;

/// Version of the JSON report layout.
pub const SCHEMA_VERSION: &str = "basira.report/1";

/// Version of Basira itself.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{0} is not a file. For a folder, use `blueprint` instead of `scan`")]
    NotAFile(PathBuf),
    #[error(transparent)]
    Config(#[from] config::ConfigError),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone)]
pub struct Options {
    /// How much of the file is loaded for structure, strings, TLSH and YARA.
    /// MD5, SHA-1 and SHA-256 always cover the whole file.
    pub max_bytes: u64,
    /// Shortest string to keep, in characters.
    pub min_string_len: usize,
    /// Most strings to keep.
    pub max_strings: usize,
    /// Folders searched for `.yar` and `.yara` files.
    pub rule_dirs: Vec<PathBuf>,
    /// Rules that are already loaded. Set this when scanning many files.
    pub rules: Option<Arc<RuleSet>>,
    pub yara_timeout: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_bytes: 512 * 1024 * 1024,
            min_string_len: 5,
            max_strings: 20_000,
            rule_dirs: Vec::new(),
            rules: None,
            yara_timeout: Duration::from_secs(60),
        }
    }
}

/// Reads a file and describes it.
pub fn analyze_file(path: &Path, options: &Options) -> Result<Report> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    analyze_file_as(path, &name, options)
}

/// The same, for a file that was saved under another name.
pub fn analyze_file_as(path: &Path, name: &str, options: &Options) -> Result<Report> {
    let started = Instant::now();
    let read_error = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    // Checked before opening: opening a pipe or device can block or have effects.
    if !std::fs::metadata(path).map_err(read_error)?.is_file() {
        return Err(Error::NotAFile(path.to_owned()));
    }
    let mut file = File::open(path).map_err(read_error)?;
    let size = file.metadata().map_err(read_error)?.len();

    let mut data = Vec::with_capacity(size.min(options.max_bytes) as usize);
    (&mut file)
        .take(options.max_bytes)
        .read_to_end(&mut data)
        .map_err(read_error)?;

    let whole_file_digests = if size > data.len() as u64 {
        file.seek(SeekFrom::Start(0)).map_err(read_error)?;
        Some(hashes::digest_reader(&mut file).map_err(read_error)?)
    } else {
        None
    };

    let programs = data.starts_with(b"MZ") || data.starts_with(b"\xd0\xcf\x11\xe0");
    let (signature, mut report) = rayon::join(
        || programs.then(|| signature::check(path)).flatten(),
        || analyze(name, &data, size, whole_file_digests, options),
    );
    report.file.path = Some(path.to_string_lossy().into_owned());
    if !report.identity.is_electron
        && report.identity.format.is_pe()
        && path
            .parent()
            .is_some_and(|dir| dir.join("resources").join("app.asar").is_file())
    {
        report.identity.is_electron = true;
        report.identity.built_with.clear();
    }
    // Only programs and installers have such signatures.
    report.signature = signature.filter(|_| {
        report.identity.format.is_pe() || report.identity.format == report::Format::Msi
    });
    judge(&mut report, &data);
    report.elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(report)
}

/// Describes bytes that are already in memory. `name` is used for extension checks.
pub fn analyze_bytes(name: &str, data: &[u8], options: &Options) -> Report {
    let started = Instant::now();
    let loaded = &data[..data.len().min(options.max_bytes as usize)];
    let digests = (loaded.len() < data.len()).then(|| hashes::digest_bytes(data));
    let mut report = analyze(name, loaded, data.len() as u64, digests, options);
    judge(&mut report, loaded);
    report.elapsed_ms = started.elapsed().as_millis() as u64;
    report
}

fn analyze(
    name: &str,
    data: &[u8],
    size: u64,
    whole_file_digests: Option<hashes::Digests>,
    options: &Options,
) -> Report {
    // A program that UPX or Petite made smaller is read as it was before.
    let (packer, opened) = match packed::unpack(data) {
        Some((packer, inside)) => (Some(packer), Some(inside)),
        None => (None, None),
    };
    let inside = opened.as_deref().unwrap_or(data);
    let ((hashes, entropy), (found_strings, (yara, mut structure))) = rayon::join(
        || {
            rayon::join(
                || hashes::hash(data, whole_file_digests),
                || structure::entropy(data),
            )
        },
        || {
            rayon::join(
                || strings::extract(inside, options.min_string_len, options.max_strings),
                || {
                    rayon::join(
                        || yara::scan(name, data, options),
                        || structure::parse(data),
                    )
                },
            )
        },
    );
    let real = opened.as_deref().and_then(structure::parse);
    if let (Some(shown), Some(real)) = (&mut structure, &real) {
        shown.libraries = real.libraries.clone();
        shown.imports = real.imports.clone();
    }
    let mut identity = identify::identify(name, data, structure.as_ref());
    if opened.is_some() {
        identity.built_with = identify::built_with(inside, real.as_ref());
        identity.opened = packer.map(str::to_owned);
    }
    if identity.format.is_pe() && bundle::is_nuitka(data) {
        identity.opened = Some("Nuitka".to_owned());
    }
    if let (None, Some(s), true) = (&opened, &structure, identity.format.is_pe()) {
        let confused = identity.is_dotnet && identify::is_confused(data, s);
        let name = identify::locked(s).or(confused.then_some("ConfuserEx"));
        identity.locked = name.map(str::to_owned);
    }
    // Libraries squeezed into a .NET program are not hidden code.
    if identity.is_dotnet && bundle::costura(name, data).is_some_and(|b| b.holds_something()) {
        identity.opened = Some("Costura".to_owned());
    }
    let apk = (identity.format == report::Format::Apk).then(|| apk::peek(data));

    Report {
        schema_version: SCHEMA_VERSION.to_owned(),
        basira_version: version().to_owned(),
        file: report::FileInfo {
            name: name.to_owned(),
            path: None,
            size,
            analyzed_bytes: data.len() as u64,
            truncated: size > data.len() as u64,
            entropy,
        },
        identity,
        hashes,
        structure,
        signature: None,
        strings: found_strings,
        yara,
        apk,
        tools: Vec::new(),
        score: report::Score::default(),
        notes: Vec::new(),
        elapsed_ms: 0,
    }
}

fn judge(report: &mut Report, data: &[u8]) {
    report.score = score::score(report, data);
    report.notes = score::notes(report);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_schema_are_set() {
        assert_eq!(version(), "0.1.0");
        assert_eq!(SCHEMA_VERSION, "basira.report/1");
    }

    #[test]
    fn a_folder_or_missing_path_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let options = Options::default();
        assert!(matches!(
            analyze_file(dir.path(), &options),
            Err(Error::NotAFile(_))
        ));
        assert!(matches!(
            analyze_file(&dir.path().join("missing"), &options),
            Err(Error::Read { .. })
        ));
    }

    #[test]
    fn hashes_cover_the_whole_file_even_past_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.txt");
        std::fs::write(&path, b"abc").unwrap();
        let options = Options {
            max_bytes: 2,
            ..Options::default()
        };
        let report = analyze_file(&path, &options).unwrap();
        assert!(report.file.truncated);
        assert_eq!(report.file.analyzed_bytes, 2);
        assert_eq!(report.hashes.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(analyze_bytes("x", b"abc", &options).hashes, report.hashes);
    }

    #[test]
    fn an_empty_file_gives_a_report() {
        let report = analyze_bytes("empty.bin", b"", &Options::default());
        assert_eq!(report.file.entropy, 0.0);
        assert_eq!(report.score.value, 0);
    }

    #[test]
    fn the_report_survives_a_json_round_trip() {
        let report = analyze_bytes("a.txt", b"hello http://example.com/x", &Options::default());
        let json = serde_json::to_string(&report).unwrap();
        let back: Report = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
}
