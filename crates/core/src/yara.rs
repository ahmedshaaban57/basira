//! YARA-X scanning with rules the user already has on disk.

use crate::Options;
use crate::report::{SkippedRule, Yara, YaraHit, YaraMatch, YaraStatus};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yara_x::{Compiler, MetaValue, Rules, ScanError, Scanner, SourceCode};

const MAX_HITS_PER_PATTERN: usize = 10;
/// Names many public rule sets expect the scanner to fill in.
const GLOBALS: [&str; 5] = ["filename", "filepath", "extension", "filetype", "owner"];

pub struct RuleSet {
    rules: Rules,
    pub count: usize,
    pub skipped: Vec<SkippedRule>,
}

impl std::fmt::Debug for RuleSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RuleSet({} rules)", self.count)
    }
}

struct Source {
    label: String,
    path: PathBuf,
    bytes: Vec<u8>,
}

impl RuleSet {
    /// Compiles every rule under `dirs`. A bad rule file is listed, never fatal.
    ///
    /// The result stays in memory. On disk it would be a file full of malware
    /// text, which Microsoft Defender takes for a threat.
    pub fn load(dirs: &[PathBuf]) -> RuleSet {
        let mut skipped = Vec::new();
        let sources = read_sources(dirs, &mut skipped);

        let mut compiler = Compiler::new();
        // Every rule file is already loaded once; includes would load some twice.
        compiler.enable_includes(false);
        compiler.switch_all_warnings(false);
        for name in GLOBALS {
            compiler
                .define_global(name, "")
                .expect("built-in names are valid");
        }
        let mut broken = Vec::new();
        for source in &sources {
            compiler.new_namespace(&source.label);
            let code = SourceCode::from(source.bytes.as_slice()).with_origin(&source.label);
            let known = compiler.errors().len();
            // Good rules in the same file still load; each bad one is listed.
            if compiler.add_source(code).is_err() {
                broken.extend(compiler.errors()[known..].iter().map(|error| SkippedRule {
                    file: source.path.display().to_string(),
                    error: error.to_string(),
                }));
            }
        }
        let rules = compiler.build();
        skipped.extend(broken);
        RuleSet {
            count: rules.iter().len(),
            rules,
            skipped,
        }
    }
}

fn read_sources(dirs: &[PathBuf], skipped: &mut Vec<SkippedRule>) -> Vec<Source> {
    let mut sources = Vec::new();
    let mut skip = |path: &Path, error: String| {
        skipped.push(SkippedRule {
            file: path.display().to_string(),
            error,
        });
    };
    for dir in dirs {
        for entry in walkdir::WalkDir::new(dir).sort_by_file_name() {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    skip(error.path().unwrap_or(dir), error.to_string());
                    continue;
                }
            };
            let path = entry.path();
            let is_rule = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("yar") || e.eq_ignore_ascii_case("yara"));
            if !entry.file_type().is_file() || !is_rule {
                continue;
            }
            let label = path
                .strip_prefix(dir)
                .ok()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            match fs::read(path) {
                Ok(bytes) => sources.push(Source {
                    label,
                    path: path.to_owned(),
                    bytes,
                }),
                Err(error) => skip(path, error.to_string()),
            }
        }
    }
    // Two folders can hold the same relative name; their rules must stay separate.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for source in &mut sources {
        let n = seen.entry(source.label.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            source.label = format!("{} ({n})", source.label);
        }
    }
    sources
}

pub fn scan(name: &str, data: &[u8], options: &Options) -> Yara {
    let set = match &options.rules {
        Some(set) => Arc::clone(set),
        None if options.rule_dirs.is_empty() => return Yara::default(),
        None => Arc::new(RuleSet::load(&options.rule_dirs)),
    };
    let mut out = Yara {
        rules_loaded: set.count,
        skipped: set.skipped.clone(),
        ..Yara::default()
    };
    if set.count == 0 {
        return out;
    }

    let mut scanner = Scanner::new(&set.rules);
    scanner.set_timeout(options.yara_timeout);
    let extension = match crate::identify::extension(name) {
        e if e.is_empty() => e,
        e => format!(".{e}"),
    };
    for (global, value) in [("filename", name), ("extension", extension.as_str())] {
        // Fails only when no loaded rule uses the name.
        let _ = scanner.set_global(global, value);
    }
    match scanner.scan(data) {
        Ok(results) => {
            out.status = YaraStatus::Ok;
            out.matches = results.matching_rules().map(|r| describe(&r)).collect();
        }
        Err(ScanError::Timeout) => {
            out.status = YaraStatus::Timeout;
            out.error = Some(format!(
                "The rules took longer than {} seconds.",
                options.yara_timeout.as_secs()
            ));
        }
        Err(error) => {
            out.status = YaraStatus::Failed;
            out.error = Some(error.to_string());
        }
    }
    out
}

fn describe(rule: &yara_x::Rule) -> YaraMatch {
    let mut hits = Vec::new();
    for pattern in rule.patterns() {
        for found in pattern.matches().take(MAX_HITS_PER_PATTERN) {
            hits.push(YaraHit {
                pattern: pattern.identifier().to_owned(),
                offset: found.range().start as u64,
                length: found.range().len() as u64,
            });
        }
    }
    let meta = rule.metadata().map(|(key, value)| {
        let value = match value {
            MetaValue::Integer(v) => v.into(),
            MetaValue::Float(v) => v.into(),
            MetaValue::Bool(v) => v.into(),
            MetaValue::String(v) => v.into(),
            MetaValue::Bytes(v) => String::from_utf8_lossy(v).into_owned().into(),
        };
        (key.to_owned(), value)
    });
    YaraMatch {
        rule: rule.identifier().to_owned(),
        file: rule.namespace().to_owned(),
        tags: rule.tags().map(|t| t.identifier().to_owned()).collect(),
        meta: meta.collect(),
        hits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"rule Demo : test { meta: author = "me" severity = 3
        strings: $a = "needle" condition: $a and extension == ".txt" }"#;

    #[test]
    fn matches_and_skips_broken_files() {
        let dir = tempfile::tempdir().unwrap();
        let rules = dir.path().join("rules");
        fs::create_dir_all(rules.join("sub")).unwrap();
        fs::write(rules.join("good.yar"), GOOD).unwrap();
        // The same rule name in another file must not clash.
        fs::write(rules.join("sub/same.YARA"), GOOD).unwrap();
        fs::write(
            rules.join("broken.yar"),
            "rule Bad { condition: nope } rule Fine { condition: false } rule Worse { condition: nah }",
        )
        .unwrap();
        fs::write(rules.join("notes.txt"), "not a rule").unwrap();
        let options = Options {
            rule_dirs: vec![rules.clone()],
            ..Options::default()
        };

        let first = scan("a.txt", b"hay needle hay needle", &options);
        assert_eq!(first.status, YaraStatus::Ok);
        assert_eq!(first.rules_loaded, 3);
        assert_eq!(first.skipped.len(), 2);
        assert!(first.skipped[0].file.ends_with("broken.yar"));
        assert_eq!(first.matches.len(), 2);
        let hit = &first.matches[0];
        assert_eq!((hit.rule.as_str(), hit.file.as_str()), ("Demo", "good.yar"));
        assert_eq!(hit.tags, ["test"]);
        assert_eq!(hit.meta["severity"], 3);
        let offsets: Vec<_> = hit.hits.iter().map(|h| (h.offset, h.length)).collect();
        assert_eq!(offsets, [(4, 6), (15, 6)]);

        // A changed rule file counts at once.
        fs::write(
            rules.join("sub/same.YARA"),
            "rule Other { condition: true }",
        )
        .unwrap();
        let second = scan("a.bin", b"needle", &options);
        assert_eq!(second.matches.len(), 1);
    }

    #[test]
    fn a_rule_file_cannot_pull_in_another_file() {
        // The YARA library itself allows files under the folder Basira runs in.
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let hidden = dir.path().join("outside.txt");
        fs::write(&hidden, "rule Hidden { condition: true }").unwrap();
        let rules = dir.path().join("rules");
        fs::create_dir_all(&rules).unwrap();
        let hidden = hidden.display().to_string().replace('\\', "/");
        let text = format!("include \"{hidden}\"\nrule Own {{ condition: true }}");
        fs::write(rules.join("r.yar"), text).unwrap();
        let set = RuleSet::load(&[rules]);
        assert_eq!((set.count, set.skipped.len()), (1, 1));
    }

    #[test]
    fn no_rules_and_missing_folders_are_fine() {
        assert_eq!(
            scan("a", b"x", &Options::default()).status,
            YaraStatus::NoRules
        );
        let options = Options {
            rule_dirs: vec!["Z:/does/not/exist".into()],
            ..Options::default()
        };
        let out = scan("a", b"x", &options);
        assert_eq!(out.status, YaraStatus::NoRules);
        assert_eq!(out.skipped.len(), 1);
    }
}
