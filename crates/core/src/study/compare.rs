//! Puts two studies side by side.

use super::{Certainty, Facts, Library, Study};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: &str = "basira.compare/1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comparison {
    pub schema_version: String,
    pub a: Facts,
    pub b: Facts,
    pub stack: Split<String>,
    pub libraries: Split<Pair>,
    pub features: Vec<FeaturePair>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Split<T> {
    pub both: Vec<T>,
    pub only_a: Vec<T>,
    pub only_b: Vec<T>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub name: String,
    /// Versions, empty when unknown.
    pub a: String,
    pub b: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeaturePair {
    pub id: String,
    pub name: String,
    /// `None` means no clue was found.
    pub a: Option<Certainty>,
    pub b: Option<Certainty>,
}

fn versions(list: &[Library]) -> BTreeMap<String, (String, Vec<&str>)> {
    let mut map: BTreeMap<String, (String, Vec<&str>)> = BTreeMap::new();
    for library in list {
        let entry = map
            .entry(library.name.to_lowercase())
            .or_insert_with(|| (library.name.clone(), Vec::new()));
        entry.1.extend(library.version.as_deref());
    }
    map
}

pub fn compare(a: &Study, b: &Study) -> Comparison {
    let names =
        |study: &Study| -> Vec<String> { study.stack.iter().map(|s| s.name.clone()).collect() };
    let (stack_a, stack_b) = (names(a), names(b));
    let without = |list: &[String], other: &[String]| -> Vec<String> {
        list.iter()
            .filter(|s| !other.contains(s))
            .cloned()
            .collect()
    };
    let stack = Split {
        both: stack_a
            .iter()
            .filter(|s| stack_b.contains(s))
            .cloned()
            .collect(),
        only_a: without(&stack_a, &stack_b),
        only_b: without(&stack_b, &stack_a),
    };

    let mut libraries = Split {
        both: Vec::new(),
        only_a: Vec::new(),
        only_b: Vec::new(),
    };
    let (in_a, mut in_b) = (versions(&a.libraries), versions(&b.libraries));
    for (key, (name, versions)) in in_a {
        let other = in_b.remove(&key);
        let pair = |b: String| Pair {
            name,
            a: versions.join(", "),
            b,
        };
        match other {
            Some((_, others)) => libraries.both.push(pair(others.join(", "))),
            None => libraries.only_a.push(pair(String::new())),
        }
    }
    for (name, versions) in in_b.into_values() {
        libraries.only_b.push(Pair {
            name,
            a: String::new(),
            b: versions.join(", "),
        });
    }

    let mut features: Vec<FeaturePair> = Vec::new();
    for (study, is_a) in [(a, true), (b, false)] {
        for feature in &study.features {
            let index = features
                .iter()
                .position(|f| f.id == feature.id)
                .unwrap_or_else(|| {
                    features.push(FeaturePair {
                        id: feature.id.clone(),
                        name: feature.name.clone(),
                        a: None,
                        b: None,
                    });
                    features.len() - 1
                });
            let side = if is_a {
                &mut features[index].a
            } else {
                &mut features[index].b
            };
            *side = Some(feature.certainty);
        }
    }
    // Shared features first, then the ones that only one of them has.
    features.sort_by_key(|f| match (f.a, f.b) {
        (Some(_), Some(_)) => 0,
        (Some(_), None) => 1,
        _ => 2,
    });
    Comparison {
        schema_version: SCHEMA_VERSION.to_owned(),
        a: a.facts.clone(),
        b: b.facts.clone(),
        stack,
        libraries,
        features,
    }
}
