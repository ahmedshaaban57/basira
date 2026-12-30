//! The settings file, `%APPDATA%\Basira\basira.toml`. Every setting is optional.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not read the settings file {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not save the settings file {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("the settings file {path} has a mistake: {source}")]
    Parse {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("the list of features can't be used: {0}")]
    Features(String),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Run the slow tools too, unless the caller says otherwise.
    pub deep: bool,
    /// Folders searched for YARA rules.
    pub rule_folders: Vec<PathBuf>,
    /// Colours of Basira Studio.
    pub theme: Theme,
    pub timeouts: Timeouts,
    pub network: Network,
    /// Called `jarvis` before the first public version.
    #[serde(alias = "jarvis")]
    pub helper: Helper,
    pub tools: ToolPaths,
    #[serde(skip)]
    pub search: Search,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// The same as Windows.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timeouts {
    /// Seconds each tool may take in a normal scan.
    pub normal_seconds: u64,
    /// Seconds each tool may take in deep mode.
    pub deep_seconds: u64,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            normal_seconds: 120,
            deep_seconds: 900,
        }
    }
}

/// How Basira Studio uses the internet. The engine itself never does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Network {
    /// Also allow links that start with http://.
    pub allow_http: bool,
    /// Ask a second time before a download larger than this many MB.
    pub ask_over_mb: u64,
    pub virustotal: Service,
    pub malwarebazaar: Service,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            allow_http: false,
            ask_over_mb: 50,
            virustotal: Service::default(),
            malwarebazaar: Service::default(),
        }
    }
}

/// A lookup service. Off until the user switches it on and saves a key.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Service {
    pub enabled: bool,
    pub key: String,
}

impl std::fmt::Debug for Service {
    /// Keeps the key out of logs and error messages.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Service(enabled: {})", self.enabled)
    }
}

/// Basira Studio's "Ask your own AI" part. Off until the user switches it on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Helper {
    pub enabled: bool,
    /// Where the user's own helper takes questions. Empty means Ollama answers instead.
    pub url: String,
    pub ollama_url: String,
    pub model: String,
}

impl Default for Helper {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            ollama_url: "http://127.0.0.1:11434".into(),
            model: "qwen3.5:9b".into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolPaths {
    pub diec_path: Option<PathBuf>,
    pub capa_path: Option<PathBuf>,
    pub capa_rs_path: Option<PathBuf>,
    /// capa's rules folder. A capa installed with pip has none built in.
    pub capa_rules: Option<PathBuf>,
    /// capa's library signatures folder.
    pub capa_signatures: Option<PathBuf>,
    pub floss_path: Option<PathBuf>,
    pub rea_path: Option<PathBuf>,
    /// REA's private `TEMP`. Ghidra fails when a folder name in it has a dot.
    pub rea_temp: Option<PathBuf>,
    pub kuna_path: Option<PathBuf>,
}

/// Where tools are looked for when the settings file doesn't name them.
#[derive(Debug, Clone, PartialEq)]
pub struct Search {
    pub path: Vec<PathBuf>,
    pub tools_root: PathBuf,
    /// Where Windows installs programs, for tools that are never in PATH.
    pub programs: Option<PathBuf>,
    /// The private `TEMP` folder given to REA when the settings name none.
    pub temp: PathBuf,
}

impl Default for Search {
    fn default() -> Self {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
        Self {
            path: std::env::split_paths(&path).collect(),
            tools_root: PathBuf::from(r"C:\Tools"),
            programs: std::env::var_os("ProgramFiles").map(PathBuf::from),
            temp: base.join("Basira").join("tmp"),
        }
    }
}

impl Config {
    pub fn default_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|p| Path::new(&p).join("Basira").join("basira.toml"))
    }

    /// Loads the user's settings, or the file that `BASIRA_CONFIG` names.
    /// No settings file means default settings.
    pub fn load() -> Result<Self, ConfigError> {
        if let Some(path) = std::env::var_os("BASIRA_CONFIG") {
            return Self::load_named(Path::new(&path));
        }
        Self::default_path().map_or_else(|| Ok(Self::default()), |path| Self::load_from(&path))
    }

    /// Loads a file the user named, so it has to exist.
    pub fn load_named(path: &Path) -> Result<Self, ConfigError> {
        std::fs::metadata(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        Self::load_from(path)
    }

    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(ConfigError::Read {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source: Box::new(source),
        })
    }

    /// The settings file in use: `BASIRA_CONFIG`, or the usual place.
    pub fn active_path() -> Option<PathBuf> {
        std::env::var_os("BASIRA_CONFIG").map_or_else(Self::default_path, |p| Some(p.into()))
    }

    /// Saves the settings. The file is written new, so comments in it are lost;
    /// the previous one stays beside it as `basira.toml.bak`.
    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        let failed = |source| ConfigError::Write {
            path: path.to_owned(),
            source,
        };
        let text = toml::to_string_pretty(self)
            .map_err(|e| failed(std::io::Error::other(e.to_string())))?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        let beside = |ending: &str| {
            let mut name = path.as_os_str().to_owned();
            name.push(ending);
            PathBuf::from(name)
        };
        if path.exists() {
            std::fs::copy(path, beside(".bak")).map_err(failed)?;
        }
        // A full disk must not leave half a settings file behind.
        let new = beside(".new");
        std::fs::write(&new, text).map_err(failed)?;
        std::fs::rename(&new, path).map_err(failed)
    }

    pub fn timeout(&self, deep: bool) -> Duration {
        Duration::from_secs(if deep {
            self.timeouts.deep_seconds
        } else {
            self.timeouts.normal_seconds
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_gives_defaults_and_a_typo_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("basira.toml");
        assert_eq!(Config::load_from(&path).unwrap(), Config::default());
        std::fs::write(&path, "[tools]\ncapa_pth = 'x'\n").unwrap();
        let error = Config::load_from(&path).unwrap_err().to_string();
        assert!(error.contains("capa_pth"), "{error}");
    }

    #[test]
    fn saved_settings_come_back_and_the_old_file_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new folder").join("basira.toml");
        let config = Config {
            deep: true,
            rule_folders: vec![r"C:\rules\بصيرة".into()],
            theme: Theme::Dark,
            tools: ToolPaths {
                kuna_path: Some("k.exe".into()),
                ..ToolPaths::default()
            },
            ..Config::default()
        };
        Config::default().save_to(&path).unwrap();
        config.save_to(&path).unwrap();
        assert_eq!(Config::load_from(&path).unwrap(), config);
        let old = path.with_file_name("basira.toml.bak");
        assert_eq!(Config::load_from(&old).unwrap(), Config::default());
    }

    #[test]
    fn a_settings_file_from_before_still_opens() {
        let config: Config = toml::from_str("[jarvis]\nenabled = true").unwrap();
        assert!(config.helper.enabled);
    }

    #[test]
    fn the_example_file_is_valid() {
        let text = include_str!("../../../basira.example.toml");
        let config: Config = toml::from_str(text).unwrap();
        assert_eq!(config, Config::default());
        // Every commented-out setting must be valid as well.
        let all: String = text
            .lines()
            .map(|line| match line.strip_prefix("# ") {
                Some(rest) if rest.contains(" = ") => format!("{rest}\n"),
                _ => format!("{line}\n"),
            })
            .collect();
        let config: Config = toml::from_str(&all).unwrap();
        assert!(config.tools.kuna_path.is_some() && config.tools.capa_rules.is_some());
    }
}
