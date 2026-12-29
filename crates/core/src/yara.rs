//! YARA-X scanning with rules the user already has on disk.

use crate::Options;
use crate::report::{SkippedRule, Yara, YaraHit, YaraMatch, YaraStatus};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yara_x::{Compiler, MetaValue, Rules, ScanError, Scanner, SourceCode};

const MAX_HITS_PER_PATTERN: usize = 10;
/// Change this when the cache layout or the compile settings change.
const CACHE_VERSION: &str = "2";
/// Names many public rule sets expect the scanner to fill in.
const GLOBALS: [&str; 5] = ["filename", "filepath", "extension", "filetype", "owner"];

pub struct RuleSet {
    rules: Rules,
    pub count: usize,
    pub from_cache: bool,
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
    pub fn load(dirs: &[PathBuf], cache_dir: Option<&Path>) -> RuleSet {
        let mut skipped = Vec::new();
        let sources = read_sources(dirs, &mut skipped);
        let key = cache_key(&sources);
        if let Some(dir) = cache_dir
            && let Some(mut set) = read_cache(dir, &key)
        {
            skipped.append(&mut set.skipped);
            return RuleSet { skipped, ..set };
        }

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
        if let Some(dir) = cache_dir {
            // The cache only saves time, so a full or read-only disk is not an error.
            let _ = write_cache(dir, &key, &rules, &broken);
        }
        skipped.extend(broken);
        RuleSet {
            count: rules.iter().len(),
            rules,
            from_cache: false,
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

fn cache_key(sources: &[Source]) -> String {
    let mut hash = Sha256::new();
    hash.update(CACHE_VERSION);
    hash.update(crate::version());
    for s in sources {
        for part in [
            s.label.as_bytes(),
            s.path.as_os_str().as_encoded_bytes(),
            &s.bytes,
        ] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn read_cache(dir: &Path, key: &str) -> Option<RuleSet> {
    let skipped = fs::read(dir.join(format!("{key}.json"))).ok()?;
    let rules = fs::read(dir.join(format!("{key}.yarc"))).ok()?;
    let rules = Rules::deserialize(rules).ok()?;
    Some(RuleSet {
        count: rules.iter().len(),
        rules,
        from_cache: true,
        skipped: serde_json::from_slice(&skipped).ok()?,
    })
}

fn write_cache(
    dir: &Path,
    key: &str,
    rules: &Rules,
    skipped: &[SkippedRule],
) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(dir)?;
    // Written under a temporary name first, so a half-written file is never read.
    let save = |name: String, bytes: Vec<u8>| -> std::io::Result<()> {
        let temporary = dir.join(format!("{name}.{}.tmp", std::process::id()));
        fs::write(&temporary, bytes)?;
        fs::rename(&temporary, dir.join(name)).inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
    };
    save(format!("{key}.yarc"), rules.serialize()?)?;
    save(format!("{key}.json"), serde_json::to_vec(skipped)?)?;
    Ok(())
}

pub fn scan(name: &str, data: &[u8], options: &Options) -> Yara {
    let set = match &options.rules {
        Some(set) => Arc::clone(set),
        None if options.rule_dirs.is_empty() => return Yara::default(),
        None => Arc::new(RuleSet::load(
            &options.rule_dirs,
            options.cache_dir.as_deref(),
        )),
    };
    let mut out = Yara {
        rules_loaded: set.count,
        from_cache: set.from_cache,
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
    fn matches_skips_broken_files_and_uses_the_cache() {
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
            cache_dir: Some(dir.path().join("cache")),
            ..Options::default()
        };

        let first = scan("a.txt", b"hay needle hay needle", &options);
        assert_eq!(first.status, YaraStatus::Ok);
        assert_eq!((first.rules_loaded, first.from_cache), (3, false));
        assert_eq!(first.skipped.len(), 2);
        assert!(first.skipped[0].file.ends_with("broken.yar"));
        assert_eq!(first.matches.len(), 2);
        let hit = &first.matches[0];
        assert_eq!((hit.rule.as_str(), hit.file.as_str()), ("Demo", "good.yar"));
        assert_eq!(hit.tags, ["test"]);
        assert_eq!(hit.meta["severity"], 3);
        let offsets: Vec<_> = hit.hits.iter().map(|h| (h.offset, h.length)).collect();
        assert_eq!(offsets, [(4, 6), (15, 6)]);

        let second = scan("a.txt", b"needle", &options);
        assert!(second.from_cache);
        assert_eq!(second.skipped, first.skipped);
        assert_eq!(second.matches.len(), 2);

        // Changing a rule file must not reuse the old cache.
        fs::write(
            rules.join("sub/same.YARA"),
            "rule Other { condition: true }",
        )
        .unwrap();
        let third = scan("a.bin", b"needle", &options);
        assert!(!third.from_cache);
        assert_eq!(third.matches.len(), 1);
    }

    #[test]
    fn a_rule_file_cannot_pull_in_another_file() {
        let dir = tempfile::tempdir().unwrap();
        let hidden = dir.path().join("outside.txt");
        fs::write(&hidden, "rule Hidden { condition: true }").unwrap();
        let rules = dir.path().join("rules");
        fs::create_dir_all(&rules).unwrap();
        let hidden = hidden.display().to_string().replace('\\', "/");
        let text = format!("include \"{hidden}\"\nrule Own {{ condition: true }}");
        fs::write(rules.join("r.yar"), text).unwrap();
        let set = RuleSet::load(&[rules], None);
        assert_eq!((set.count, set.skipped.len()), (1, 1));
    }

    #[test]
    fn a_damaged_cache_is_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("r.yar"), "rule A { condition: true }").unwrap();
        let cache = dir.path().join("cache");
        let dirs = [dir.path().to_owned()];
        RuleSet::load(&dirs, Some(&cache));
        for entry in fs::read_dir(&cache).unwrap() {
            fs::write(entry.unwrap().path(), b"junk").unwrap();
        }
        let set = RuleSet::load(&dirs, Some(&cache));
        assert_eq!((set.count, set.from_cache), (1, false));
        assert!(RuleSet::load(&dirs, Some(&cache)).from_cache);
    }

    #[test]
    fn no_rules_and_missing_folders_are_fine() {
        assert_eq!(
            scan("a", b"x", &Options::default()).status,
            YaraStatus::NoRules
        );
        let options = Options {
            rule_dirs: vec!["Z:/does/not/exist".into()],
            cache_dir: None,
            ..Options::default()
        };
        let out = scan("a", b"x", &options);
        assert_eq!(out.status, YaraStatus::NoRules);
        assert_eq!(out.skipped.len(), 1);
    }
}
