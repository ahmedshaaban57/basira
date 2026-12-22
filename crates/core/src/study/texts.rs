//! Picks the texts that say what an app is for: the words it uses far more often
//! than ordinary programs do, and the sentences that hold those words.

use super::{Part, Topic};
use regex::bytes::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const MAX_WORDS: usize = 60_000;
const MAX_SENTENCES: usize = 60_000;
pub const MOST_TOPICS: usize = 30;
pub const MOST_TEXTS: usize = 45;

/// How rare a word is in ordinary Windows files: 0 is everywhere, 9 is unknown.
/// Made by `scripts/make_words.py`.
static RARITY: LazyLock<HashMap<&str, u8>> = LazyLock::new(|| {
    include_str!("words.txt")
        .lines()
        .filter_map(|line| {
            let (word, rarity) = line.split_once(' ')?;
            Some((word, rarity.parse().ok()?))
        })
        .collect()
});

fn rarity(word: &str) -> u8 {
    RARITY.get(word).copied().unwrap_or(9)
}

/// Whether other programs use this word as well.
pub fn is_ordinary(word: &str) -> bool {
    rarity(stem(&word.to_ascii_lowercase())) < 9
}

fn stem(word: &str) -> &str {
    match word.strip_suffix('s') {
        Some(short) if word.len() > 4 && !short.ends_with('s') => short,
        _ => word,
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_lowercase())
        .filter(|w| (3..=15).contains(&w.len()))
        .map(|w| stem(w).to_owned())
        .collect()
}

/// Whether these words form an English sentence or a command such as a button
/// has. Lists of names, places and time zones fail, and so do other languages.
fn is_language(words: &[String]) -> bool {
    const GLUE: [&str; 26] = [
        "the", "this", "that", "with", "you", "your", "from", "are", "not", "and", "can", "will",
        "when", "for", "cannot", "has", "have", "been", "should", "was", "which", "into", "only",
        "all", "than", "does",
    ];
    const ORDERS: [&str; 44] = [
        "add", "remove", "open", "show", "hide", "create", "set", "select", "copy", "delete",
        "save", "start", "stop", "pause", "skip", "enable", "disable", "download", "upload",
        "play", "record", "export", "import", "search", "find", "choose", "edit", "move", "view",
        "print", "send", "share", "connect", "capture", "scan", "convert", "extract", "compres",
        "install", "update", "sync", "run", "list", "manage",
    ];
    words.iter().any(|w| GLUE.contains(&w.as_str()))
        || words.first().is_some_and(|w| ORDERS.contains(&w.as_str()))
}

/// Names of companies and places have a capital letter on most words.
fn is_title(text: &str) -> bool {
    const COMPANY: [&str; 9] = [
        "ltd",
        "llc",
        "pvt",
        "gmbh",
        "jsc",
        "ltda",
        "university",
        "institute",
        "corporation",
    ];
    if words(text).iter().any(|w| COMPANY.contains(&w.as_str())) {
        return true;
    }
    let long = text.split(' ').filter(|w| w.len() > 3);
    let (capital, all) = long.fold((0, 0), |(capital, all), word| {
        let is_capital = word.starts_with(|c: char| c.is_ascii_uppercase());
        (capital + usize::from(is_capital), all + 1)
    });
    all > 2 && capital * 2 > all
}

/// Words of programming languages and licences. They say nothing about an app.
const NO_TOPIC: [&str; 40] = [
    "nil",
    "goroutine",
    "instanceof",
    "typeof",
    "uintptr",
    "unmarshal",
    "marshal",
    "errno",
    "cgo",
    "gomaxproc",
    "synctest",
    "finalizer",
    "backtrace",
    "codepoint",
    "panic",
    "stdlib",
    "elem",
    "func",
    "struct",
    "notice",
    "licensor",
    "warranty",
    "merchantability",
    "fitness",
    "redistribute",
    "gnu",
    "affero",
    "mpl",
    "damage",
    "implied",
    "trademark",
    "infringement",
    "contributor",
    "contribution",
    "distribute",
    "governing",
    "limitation",
    "liable",
    "hereby",
    "herein",
];

/// What was read so far.
#[derive(Default)]
pub struct Texts {
    counts: HashMap<String, u32>,
    sentences: HashMap<String, String>,
}

impl Texts {
    pub fn merge(&mut self, other: Self) {
        for (word, count) in other.counts {
            self.count(word, count);
        }
        for (sentence, place) in other.sentences {
            self.sentence(sentence, &place);
        }
    }

    fn count(&mut self, word: String, by: u32) {
        if self.counts.len() < MAX_WORDS || self.counts.contains_key(&word) {
            *self.counts.entry(word).or_default() += by;
        }
    }

    fn sentence(&mut self, text: String, place: &str) {
        if self.sentences.len() < MAX_SENTENCES {
            self.sentences.entry(text).or_insert_with(|| place.into());
        }
    }

    /// Reads plain bytes and text with two bytes per letter.
    /// `seen` holds the phrases that were counted already.
    pub fn read(&mut self, data: &[u8], place: &str, seen: &mut HashSet<Vec<u8>>) {
        self.plain(data, place, seen);
        self.plain(&narrow(data), place, seen);
    }

    fn plain(&mut self, data: &[u8], place: &str, seen: &mut HashSet<Vec<u8>>) {
        // Three or more words in a row are language, not code.
        static PHRASE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?-u)[A-Za-z][A-Za-z'-]*(?: [A-Za-z][A-Za-z'-]*[,:;]?){2,40}")
                .expect("built-in pattern is valid")
        });
        static SENTENCE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?-u)[A-Z][A-Za-z'-]*(?:[,;:]? [(]?[A-Za-z0-9][A-Za-z0-9'./%+-]*[)]?){2,26}[.!?:]?",
            )
            .expect("built-in pattern is valid")
        });
        for phrase in PHRASE.find_iter(data) {
            // The same text again says nothing new.
            if seen.contains(phrase.as_bytes()) {
                continue;
            }
            seen.insert(phrase.as_bytes().to_vec());
            let text = String::from_utf8_lossy(phrase.as_bytes());
            let list = words(&text);
            if !is_language(&list) || is_title(&text) {
                continue;
            }
            let unique: HashSet<String> = list.into_iter().collect();
            unique.into_iter().for_each(|word| self.count(word, 1));
        }
        for hit in SENTENCE.find_iter(data) {
            let edge = |b: Option<&u8>| b.is_none_or(|b| !b.is_ascii_alphanumeric());
            let before = hit.start().checked_sub(1).and_then(|i| data.get(i));
            let after = data.get(hit.end());
            let ends = matches!(hit.as_bytes().last(), Some(b'.' | b'!' | b'?' | b':'));
            // Go keeps all texts in one long row, so only a full stop shows an end.
            if !(edge(before) && (ends || edge(after) && after != Some(&b' '))) {
                continue;
            }
            let text = String::from_utf8_lossy(hit.as_bytes()).into_owned();
            if is_telling(&text) && is_language(&words(&text)) && !is_title(&text) {
                self.sentence(text, place);
            }
        }
    }

    /// Words the app uses often although ordinary programs don't.
    pub fn topics(&self) -> Vec<Topic> {
        let mut list: Vec<(f64, &String, u32)> = self
            .counts
            .iter()
            .filter(|(word, count)| {
                **count >= 4 && rarity(word) >= 4 && !NO_TOPIC.contains(&word.as_str())
            })
            .map(|(word, count)| (self.weight(word), word, *count))
            .collect();
        list.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        list.into_iter()
            .take(MOST_TOPICS)
            .map(|(_, word, count)| Topic {
                word: word.clone(),
                count,
            })
            .collect()
    }

    fn weight(&self, word: &str) -> f64 {
        let count = f64::from(self.counts.get(word).copied().unwrap_or(0).max(1));
        let rarity = f64::from(rarity(word)) / 9.0;
        rarity * rarity * count.ln_1p()
    }

    /// Sentences that together cover the topics, the most telling first.
    pub fn choose(&self) -> Vec<Part> {
        let mut list: Vec<(&String, &String, Vec<String>)> = self
            .sentences
            .iter()
            .map(|(text, place)| {
                let mut unique = words(text);
                unique.sort();
                unique.dedup();
                (text, place, unique)
            })
            .collect();
        // One word or name repeated by itself can't fill the list.
        let mut used: HashMap<&str, i32> = HashMap::new();
        let base = |unique: &[String]| -> f64 {
            let sum: f64 = unique.iter().map(|w| self.weight(w)).sum();
            sum / (unique.len() as f64 + 3.0).sqrt()
        };
        list.sort_by_cached_key(|s| (std::cmp::Reverse((base(&s.2) * 1e6) as u64), s.0));
        list.truncate(3000);
        let mut chosen = Vec::new();
        while chosen.len() < MOST_TEXTS {
            let value = |unique: &[String]| -> f64 {
                let sum: f64 = unique
                    .iter()
                    .map(|w| {
                        let times = used.get(w.as_str()).copied().unwrap_or(0);
                        self.weight(w) * 0.55f64.powi(times)
                    })
                    .sum();
                sum / (unique.len() as f64 + 3.0).sqrt()
            };
            let best = list
                .iter()
                .enumerate()
                .map(|(i, s)| (i, value(&s.2)))
                .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
            let Some((index, value)) = best.filter(|b| b.1 > 0.2) else {
                break;
            };
            let _ = value;
            let (text, place, unique) = list.swap_remove(index);
            chosen.push(Part::seen(text, place));
            for word in &unique {
                let key = self.counts.get_key_value(word.as_str());
                if let Some((word, _)) = key {
                    *used.entry(word).or_default() += 1;
                }
            }
        }
        chosen
    }
}

/// Text that isn't a licence, a programmer's note or somebody's name list.
fn is_telling(text: &str) -> bool {
    const NOISE: [&str; 22] = [
        "copyright",
        "license",
        "licence",
        "warrant",
        "redistribut",
        "assert",
        "panic",
        "must not",
        "mutex",
        "deprecated",
        "undefined",
        "null",
        "std::",
        "exception",
        "invalid",
        "unexpected",
        "overflow",
        "out of range",
        "certificate",
        "openssl",
        "internal error",
        "http",
    ];
    if !(16..=170).contains(&text.len()) {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    let letters = text.bytes().filter(u8::is_ascii_lowercase).count();
    letters * 10 >= text.len() * 6 && !NOISE.iter().any(|n| lower.contains(n))
}

/// The two-byte text in a program, as plain bytes with a zero between pieces.
fn narrow(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let good = |i: usize| {
        i + 1 < data.len() && data[i + 1] == 0 && (matches!(data[i], 0x20..=0x7e | b'\n' | b'\t'))
    };
    let mut i = 0;
    while i + 1 < data.len() {
        if !good(i) {
            i += 1;
            continue;
        }
        let start = out.len();
        while good(i) {
            out.push(data[i]);
            i += 2;
        }
        if out.len() - start < 8 {
            out.truncate(start);
        } else {
            out.push(0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_and_sentences_say_what_an_app_is_for() {
        let mut texts = Texts::default();
        let mut data = Vec::new();
        for line in [
            "Add a new torrent from a link",
            "Pause the selected torrents",
            "The torrent has no seeders right now.",
            "Set the ratio limit of this torrent",
            "Open the settings window",
            "Could not open the file",
            "This software comes without any warranty of any kind",
        ] {
            data.extend(line.as_bytes());
            data.push(0);
        }
        data.extend(super::super::evidence::wide(
            "Remove the torrent and its files",
        ));
        texts.read(&data, "app.exe", &mut HashSet::new());
        assert_eq!(texts.topics()[0].word, "torrent");
        assert_eq!(texts.topics()[0].count, 5);
        let chosen = texts.choose();
        assert!(chosen[0].name.to_lowercase().contains("torrent"));
        assert!(chosen.iter().all(|c| !c.name.contains("warranty")));
    }

    #[test]
    fn texts_that_run_together_are_not_mixed_up() {
        let mut texts = Texts::default();
        texts.read(
            b"xxShow the packets of this device.Stop the capture nowfailed",
            "go.exe",
            &mut HashSet::new(),
        );
        let sentences: Vec<_> = texts.sentences.keys().collect();
        assert!(sentences.is_empty(), "{sentences:?}");
        texts.read(
            b"\0Show the packets of this device.\0",
            "go.exe",
            &mut HashSet::new(),
        );
        assert_eq!(texts.sentences.len(), 1);
    }

    #[test]
    fn names_and_other_languages_are_no_topics() {
        let mut texts = Texts::default();
        for line in [
            "Joint Stock Company for Broadband and Telecom",
            "The Helm Broadband Pty Ltd",
            "hora de verano de las islas broadband",
            "Permission is hereby granted for the broadband",
        ] {
            texts.read(line.as_bytes(), "app.exe", &mut HashSet::new());
        }
        assert_eq!(texts.counts.get("broadband"), Some(&1));
        assert!(
            texts
                .sentences
                .keys()
                .all(|s| !s.contains("Ltd") && !s.contains("Stock"))
        );
    }

    #[test]
    fn the_same_licence_in_many_files_counts_once() {
        let mut texts = Texts::default();
        let mut seen = HashSet::new();
        for _ in 0..9 {
            texts.read(b"Show the torrent in this list", "a.js", &mut seen);
        }
        assert_eq!(texts.counts.get("torrent"), Some(&1));
    }
}
