//! One scan as the command line, Node and Python ask for it.

use crate::{Config, Options, Report, Result, analyze_file_as, tools};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// What a caller may choose. Anything left out comes from the settings file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    /// Run the slow tools too.
    pub deep: Option<bool>,
    /// `false` skips every outside tool.
    pub tools: Option<bool>,
    /// YARA rule folders, used instead of the ones in the settings file.
    pub rules: Option<Vec<PathBuf>>,
    /// Another settings file.
    pub config: Option<PathBuf>,
    /// What the app is for, for the prompt in a blueprint.
    pub about: String,
}

/// A request combined with the settings file.
#[derive(Debug, Clone)]
pub struct Scan {
    pub options: Options,
    pub config: Config,
    pub deep: bool,
    pub tools: bool,
}

impl Request {
    pub fn load_config(&self) -> Result<Config> {
        Ok(match &self.config {
            Some(path) => Config::load_named(path)?,
            None => Config::load()?,
        })
    }

    pub fn prepare(&self) -> Result<Scan> {
        let config = self.load_config()?;
        let options = Options {
            rule_dirs: self
                .rules
                .clone()
                .unwrap_or_else(|| config.rule_folders.clone()),
            ..Options::default()
        };
        Ok(Scan {
            options,
            deep: self.deep.unwrap_or(config.deep),
            tools: self.tools.unwrap_or(true),
            config,
        })
    }
}

impl Scan {
    /// The first look, then the outside tools. `on_first_look` gets the report
    /// before any tool has answered; `on_tool` gets each answer as it arrives.
    pub fn run(
        &self,
        path: &Path,
        on_first_look: impl FnOnce(&Report),
        on_tool: &(dyn Fn(&tools::ToolReport) + Sync),
    ) -> Result<Report> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.run_as(path, &name, on_first_look, on_tool)
    }

    /// The same, for a file that was saved under another name.
    pub fn run_as(
        &self,
        path: &Path,
        name: &str,
        on_first_look: impl FnOnce(&Report),
        on_tool: &(dyn Fn(&tools::ToolReport) + Sync),
    ) -> Result<Report> {
        let started = Instant::now();
        let mut report = analyze_file_as(path, name, &self.options)?;
        on_first_look(&report);
        if self.tools {
            report.tools = tools::run_all(path, &report, &self.config, self.deep, on_tool);
            crate::score::add_capabilities(&mut report);
            report.elapsed_ms = started.elapsed().as_millis() as u64;
        }
        Ok(report)
    }
}

/// The whole scan in one call.
pub fn scan(path: &Path, request: &Request) -> Result<Report> {
    request.prepare()?.run(path, |_| {}, &|_| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_wins_over_the_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("basira.toml");
        std::fs::write(&config, "deep = true\nrule_folders = ['one']\n").unwrap();
        let request = Request {
            config: Some(config),
            ..Request::default()
        };
        let scan = request.prepare().unwrap();
        assert!(scan.deep && scan.tools);
        assert_eq!(scan.options.rule_dirs, [PathBuf::from("one")]);
        let scan = Request {
            deep: Some(false),
            rules: Some(vec!["two".into()]),
            ..request
        }
        .prepare()
        .unwrap();
        assert!(!scan.deep);
        assert_eq!(scan.options.rule_dirs, [PathBuf::from("two")]);
    }

    #[test]
    fn a_named_settings_file_must_exist() {
        let request = Request {
            config: Some("Z:/no/such/basira.toml".into()),
            ..Request::default()
        };
        let error = request.prepare().unwrap_err().to_string();
        assert!(error.contains("basira.toml"), "{error}");
    }
}
