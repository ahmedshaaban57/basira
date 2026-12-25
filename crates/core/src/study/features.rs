//! The list of features to look for, from `features.toml`.

use crate::config::ConfigError;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The list that comes with Basira.
pub const BUILT_IN: &str = include_str!("../../../../features.toml");

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub name: String,
    pub about: String,
    pub build: String,
    /// How to see that it works. For the person who builds their own.
    #[serde(default)]
    pub check: String,
    #[serde(default)]
    pub libraries: Vec<String>,
    #[serde(default)]
    pub imports: Vec<String>,
    /// Functions that window toolkits borrow for themselves too, so they only
    /// count as a guess.
    #[serde(default)]
    pub maybe: Vec<String>,
    #[serde(default)]
    pub code: Vec<String>,
    /// Names of packages and functions that compilers leave in a program.
    #[serde(default)]
    pub symbols: Vec<String>,
    #[serde(default)]
    pub dotnet: Vec<String>,
    #[serde(default)]
    pub capa: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub resources: Vec<String>,
    #[serde(default)]
    pub strings: Vec<String>,
    /// Words for REA's own search, which reads web-based apps.
    #[serde(default)]
    pub rea: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeatureFile {
    #[serde(default)]
    feature: Vec<Definition>,
}

/// The user's own list, beside the settings file.
pub fn own_path() -> Option<PathBuf> {
    Some(crate::Config::active_path()?.with_file_name("features.toml"))
}

/// The user's own list when there is one, else the built-in one.
pub fn load(own: Option<&Path>) -> Result<Vec<Definition>, ConfigError> {
    let (path, text) = match own {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => (path, text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                (Path::new("built in"), BUILT_IN.to_owned())
            }
            Err(source) => {
                return Err(ConfigError::Read {
                    path: path.to_owned(),
                    source,
                });
            }
        },
        None => (Path::new("built in"), BUILT_IN.to_owned()),
    };
    let file: FeatureFile =
        toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| ConfigError::Parse {
            path: path.to_owned(),
            source: Box::new(e),
        })?;
    Ok(file.feature)
}

/// Features that make an app what it is.
pub fn is_special(id: &str) -> bool {
    const SPECIAL: [&str; 17] = [
        "web_browser",
        "vpn",
        "torrents",
        "packet_capture",
        "git",
        "debugger",
        "decompiler",
        "citations",
        "web_proxy",
        "game_controllers",
        "containers",
        "feeds",
        "email",
        "calls",
        "maps_location",
        "text_in_images",
        "remote_access",
    ];
    SPECIAL.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_built_in_list_is_complete() {
        let list = load(None).unwrap();
        assert!(list.len() >= 30, "{}", list.len());
        let ids: HashSet<_> = list.iter().map(|f| &f.id).collect();
        assert_eq!(ids.len(), list.len(), "every id is used once");
        for f in &list {
            let clues = [
                &f.libraries,
                &f.imports,
                &f.maybe,
                &f.symbols,
                &f.code,
                &f.dotnet,
                &f.capa,
                &f.permissions,
                &f.files,
                &f.resources,
                &f.strings,
            ];
            assert!(clues.iter().any(|c| !c.is_empty()), "{} has clues", f.id);
            assert!(
                clues.iter().all(|c| c.iter().all(|t| !t.trim().is_empty())),
                "{} has an empty clue",
                f.id
            );
            assert!(f.about.ends_with('.') && !f.build.is_empty());
            assert!(f.check.ends_with('.'), "{} has no check", f.id);
        }
    }

    #[test]
    fn an_own_list_wins_and_mistakes_are_named() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("features.toml");
        assert!(load(Some(&path)).unwrap().len() >= 30);
        std::fs::write(
            &path,
            "[[feature]]\nid='x'\nname='X'\nabout='X.'\nbuild='x'\nstrings=['hello']\n",
        )
        .unwrap();
        assert_eq!(load(Some(&path)).unwrap().len(), 1);
        std::fs::write(&path, "[[feature]]\nid='x'\nlibrary=['a']\n").unwrap();
        assert!(
            load(Some(&path))
                .unwrap_err()
                .to_string()
                .contains("library")
        );
    }
}
