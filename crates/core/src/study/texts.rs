//! Picks the texts that say what an app is for: the words it uses far more often
//! than ordinary programs do, and the sentences that hold those words.

use super::{Part, Topic};
use crate::strings;
use aho_corasick::AhoCorasick;
use rayon::prelude::*;
use regex::bytes::Regex;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

const MAX_WORDS: usize = 60_000;
const MAX_SENTENCES: usize = 60_000;
pub const MOST_TOPICS: usize = 30;
pub const MOST_TEXTS: usize = 45;
pub const MOST_NAMES: usize = 60;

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

/// Hashes of rows of four words that libraries bring along, in order.
/// Made by `crates/core/examples/make_common.rs`.
static COMMON: &[u8] = include_bytes!("common.bin");

/// Whether a library wrote this phrase, and not the app's own makers.
fn is_from_a_library(words: &[String]) -> bool {
    let (mut known, mut all) = (0, 0);
    for hash in rows_of(words) {
        all += 1;
        known += usize::from(holds(COMMON, hash));
    }
    known * 2 >= all && all > 0
}

/// A number for each row of four words that holds at least one unusual word.
fn rows_of(words: &[String]) -> impl Iterator<Item = u32> {
    let rows = words.windows(4);
    rows.filter(|row| row.iter().any(|w| rarity(w) >= 4))
        .map(|row| fnv(&row.join(" ")))
}

/// All rows in a file, for the example that makes the list.
#[doc(hidden)]
pub fn rows(data: &[u8]) -> HashSet<u32> {
    let mut found = HashSet::new();
    let data = &*super::slices::apart(data);
    for data in [data, &narrow(data)] {
        for phrase in PHRASE.find_iter(data) {
            found.extend(rows_of(&words(&String::from_utf8_lossy(phrase.as_bytes()))));
        }
    }
    found
}

fn fnv(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |value, byte| {
        (value ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// Looks up a number in a sorted list of little-endian numbers.
fn holds(list: &[u8], wanted: u32) -> bool {
    let at = |i: usize| u32::from_le_bytes(list[i * 4..i * 4 + 4].try_into().unwrap_or_default());
    let (mut low, mut high) = (0, list.len() / 4);
    while low < high {
        let middle = low + (high - low) / 2;
        match at(middle).cmp(&wanted) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
        }
    }
    false
}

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

/// Three or more words in a row are language, not code.
static PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?-u)[A-Za-z][A-Za-z'-]*(?: [A-Za-z][A-Za-z'-]*[,:;]?){2,40}")
        .expect("built-in pattern is valid")
});

/// Subjects of libraries that very different apps bring along: error reports,
/// message queues, storage engines, security and graphics. They still count, but
/// only a little, because a tool for exactly that would also name them elsewhere.
const LIBRARY_TALK: [&str; 46] = [
    "sentry",
    "telemetry",
    "opentelemetry",
    "span",
    "lcp",
    "vital",
    "profiling",
    "profiler",
    "librdkafka",
    "kafka",
    "broker",
    "rocksdb",
    "compaction",
    "memtable",
    "sasl",
    "kerberos",
    "oauthbearer",
    "toppar",
    "partition",
    "rebalance",
    "grpc",
    "protobuf",
    "openssl",
    "asn",
    "certificate",
    "cipher",
    "x509",
    "imds",
    "aws",
    "gcp",
    "lambda",
    "tensor",
    "cuda",
    "onnx",
    "shader",
    "glsl",
    "webgpu",
    "swapchain",
    "texture",
    "tokio",
    "runtime",
    "mutex",
    "epoch",
    "backoff",
    "vercel",
    "cloudflare",
];

/// Services that apps send their own errors and numbers to. Their packages bring
/// long texts along, so a text that names one counts for less. In an app of such
/// a service nearly every text does, which leaves their order as it was.
const WATCHERS: [&str; 7] = [
    "datadog",
    "sentry",
    "statsig",
    "opentelemetry",
    "launchdarkly",
    "bugsnag",
    "mixpanel",
];

/// The parts of a file, in blocks of this size, that belong to such a package.
const BLOCK: usize = 32 * 1024;

/// Finer parts, for texts in other languages and for licence agreements.
const PIECE: usize = 4 * 1024;

/// Where a pattern for text fits. Such a pattern never fits on a zero.
fn places(pattern: &Regex, data: &[u8]) -> Vec<Range<usize>> {
    let pieces = strings::pieces(data, &[0]);
    let found: Vec<Vec<Range<usize>>> = pieces
        .par_iter()
        .map(|(start, piece)| {
            let hits = pattern.find_iter(piece);
            hits.map(|hit| start + hit.start()..start + hit.end())
                .collect()
        })
        .collect();
    found.concat()
}

/// How often words stand in each part of this size.
fn count_in(finder: &AhoCorasick, data: &[u8], size: usize) -> HashMap<usize, u32> {
    let pieces = strings::pieces(data, &[0]);
    let found: Vec<Vec<usize>> = pieces
        .par_iter()
        .map(|(start, piece)| {
            let hits = finder.find_iter(*piece);
            hits.map(|hit| (start + hit.start()) / size).collect()
        })
        .collect();
    let mut counts = HashMap::new();
    for part in found.into_iter().flatten() {
        *counts.entry(part).or_default() += 1;
    }
    counts
}

fn finder(words: &[&str]) -> AhoCorasick {
    AhoCorasick::builder()
        .ascii_case_insensitive(true)
        .build(words)
        .expect("built-in words are valid")
}

/// Pieces that say nothing about the app: see `watched_blocks`, the same texts
/// again in other languages, and the agreement that people have to accept.
fn skipped_pieces(data: &[u8], place: &str) -> HashSet<usize> {
    static FOREIGN: LazyLock<AhoCorasick> = LazyLock::new(|| {
        finder(&[
            " ikke ", " som ", " til ", " eller ", " av ", " af ", " och ", " att ", " inte ",
            " het ", " een ", " niet ", " van ", " voor ", " und ", " nicht ", " eine ", " der ",
            " wird ", " vous ", " pour ", " dans ", " les ", " une ", " della ", " sono ", " che ",
            " para ", " una ", " los ", " que ", " por ", " nie ", " jest ", " pentru ", " sau ",
            " este ", " nem ", " hogy ", " bir ", " ve ", " nebo ", " ali ", " tai ", " ei ",
            " dan ", " untuk ", " yang ", " per ", " els ",
        ])
    });
    static ENGLISH: LazyLock<AhoCorasick> = LazyLock::new(|| {
        finder(&[
            " the ", " to ", " of ", " and ", " is ", " with ", " your ", " you ", " this ",
            " not ",
        ])
    });
    static LEGAL: LazyLock<AhoCorasick> = LazyLock::new(|| {
        finder(&[
            "license terms",
            "governs the interpretation",
            "consumer protection law",
            "export laws",
            "this agreement",
            "the software is licensed",
            "reverse engineer",
            "limitation on and exclusion",
            "breach of contract",
            "strict liability",
            "entire agreement",
            "applicable law",
            "arbitration",
            "conflict of laws",
            "end user license",
            "end-user license",
            "consequential damages",
        ])
    });
    let mut pieces: HashSet<usize> = watched_blocks(data, place)
        .into_iter()
        .flat_map(|b| b * (BLOCK / PIECE)..(b + 1) * (BLOCK / PIECE))
        .collect();
    let count = |finder: &AhoCorasick| count_in(finder, data, PIECE);
    let foreign = count(&FOREIGN);
    if !foreign.is_empty() {
        let english = count(&ENGLISH);
        let more = |(piece, n): (usize, u32)| {
            (n >= 3 && n > english.get(&piece).copied().unwrap_or(0)).then_some(piece)
        };
        pieces.extend(foreign.into_iter().filter_map(more));
    }
    let legal = count(&LEGAL).into_iter().filter(|c| c.1 >= 2);
    pieces.extend(legal.map(|c| c.0));
    pieces
}

/// Whether the text was cut because a letter such as `ø` follows.
fn is_cut(data: &[u8], end: usize) -> bool {
    matches!(data.get(end), Some(0xc3..=0xcb | 0xce..=0xdf))
}

fn watched_blocks(data: &[u8], place: &str) -> HashSet<usize> {
    static NAMES: LazyLock<AhoCorasick> = LazyLock::new(|| {
        AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build(WATCHERS)
            .expect("built-in names are valid")
    });
    // The service's own program: here the texts are what it is about.
    if NAMES.is_match(place) {
        return HashSet::new();
    }
    let mut counts = count_in(&NAMES, data, BLOCK);
    counts.retain(|_, count| *count >= 12);
    let mut blocks: HashSet<usize> = counts.into_keys().collect();
    // The standard texts that ask whether ads may follow you, word for word the
    // same in every app and website that shows ads.
    static CONSENT: LazyLock<AhoCorasick> = LazyLock::new(|| {
        AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build([
                "personalised advertising",
                "personalised ads",
                "advertising performance",
                "advertising presented to you",
                "content presented to you",
                "advertising can be presented",
                "legitimate interest",
                "explained in this notice",
                "advertising profile",
            ])
            .expect("built-in texts are valid")
    });
    let counts = count_in(&CONSENT, data, BLOCK);
    blocks.extend(counts.into_iter().filter(|c| c.1 >= 4).map(|c| c.0));
    blocks
}

/// Where a text stands, and whether people were meant to read it there.
#[derive(Clone)]
struct Home {
    place: String,
    is_help: bool,
    is_main: bool,
}

/// What was read so far.
#[derive(Default)]
pub struct Texts {
    counts: HashMap<String, u32>,
    sentences: HashMap<String, Home>,
    /// The part of each file where most buttons or options stand together.
    orders: Vec<(usize, Vec<Part>)>,
}

/// Short texts such as "Export the selected rows". Menus, buttons and the help
/// of a terminal program stand close together, while a library's are far apart.
fn orders(data: &[u8], place: &str, skipped: &HashSet<usize>) -> Vec<(usize, Vec<Part>)> {
    const NEAR: usize = 16 * 1024;
    static ORDER: LazyLock<Regex> = LazyLock::new(|| {
        // In some languages the next text follows without a space.
        Regex::new(concat!(
            r"(?-u)(?:Add|Analy[sz]e|Apply|Browse|Build|Calculate|Capture|Change|Check|Choose|Clean|Clear|Compare|Compress|",
            r"Connect|Convert|Copy|Create|Decode|Delete|Detect|Disable|Discover|Display|Download|Draw|Dump|Edit|",
            r"Enable|Execute|Export|Extract|Filter|Find|Generate|Hide|Import|Insert|Inspect|Install|Join|List|Load|",
            r"Manage|Merge|Monitor|Move|Open|Pause|Play|Print|Publish|Record|Remove|Rename|Replay|Reset|Resume|Run|Save|Scan|",
            r"Search|Select|Send|Set|Share|Show|Skip|Sort|Specify|Start|Stop|Switch|Sync|Train|Uninstall|Update|",
            r"Upload|Use|Verify|View|Watch|Write)(?:e?s)?",
            r"(?: (?:[a-z0-9][a-z0-9'/-]*|[A-Z][a-z]+|[A-Z]{2,6})){2,12}"
        ))
        .expect("built-in pattern is valid")
    });
    let mut seen = HashSet::new();
    let mut found: Vec<(usize, &str)> = places(&ORDER, data)
        .into_par_iter()
        .filter(|hit| {
            let before = hit.start.checked_sub(1).map(|i| data[i]);
            before.is_none_or(|b| b != b' ' && !b.is_ascii_uppercase())
                && !skipped.contains(&(hit.start / PIECE))
                && !is_cut(data, hit.end)
        })
        .filter_map(|hit| Some((hit.start, std::str::from_utf8(&data[hit]).ok()?)))
        .filter(|(_, text)| {
            text.len() <= 90 && is_telling(text) && !is_from_a_library(&words(text))
        })
        .collect();
    found.retain(|(_, text)| seen.insert(*text));
    // A large app has many such places, each about something else.
    let mut places: Vec<(usize, Vec<Part>)> = Vec::new();
    let mut taken: Vec<std::ops::Range<usize>> = Vec::new();
    while places.len() < 5 {
        let (mut best, mut first) = (0..0, 0);
        for last in 0..found.len() {
            if taken.iter().any(|t| t.contains(&last)) {
                first = last + 1;
                continue;
            }
            while found[last].0 - found[first].0 > NEAR {
                first += 1;
            }
            if last + 1 - first > best.len() {
                best = first..last + 1;
            }
        }
        if best.len() < 5 {
            break;
        }
        let list = found[best.clone()].iter();
        places.push((
            best.len(),
            list.map(|(_, t)| Part::seen(t, place)).collect(),
        ));
        taken.push(best);
    }
    places
}

/// Three or more words in a row, in the order of the file.
fn phrases<'a>(data: &'a [u8], skipped: &HashSet<usize>) -> Vec<&'a [u8]> {
    places(&PHRASE, data)
        .into_iter()
        .filter(|p| !skipped.contains(&(p.start / PIECE)) && !is_cut(data, p.end))
        .map(|p| &data[p])
        .collect()
}

/// Whole sentences that say something about the app, in the order of the file.
fn sentences(data: &[u8], skipped: &HashSet<usize>) -> Vec<String> {
    static SENTENCE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?-u)[A-Z][A-Za-z'-]*(?:[,;:]? [(]?[A-Za-z0-9][A-Za-z0-9'./%+-]*[)]?){2,26}[.!?:]?",
        )
        .expect("built-in pattern is valid")
    });
    places(&SENTENCE, data)
        .into_par_iter()
        .filter(|hit| {
            if skipped.contains(&(hit.start / PIECE)) || is_cut(data, hit.end) {
                return false;
            }
            let edge = |b: Option<&u8>| b.is_none_or(|b| !b.is_ascii_alphanumeric());
            let before = hit.start.checked_sub(1).and_then(|i| data.get(i));
            let after = data.get(hit.end);
            let ends = matches!(data[hit.clone()].last(), Some(b'.' | b'!' | b'?' | b':'));
            // Go keeps all texts in one long row, so only a full stop shows an end.
            edge(before) && (ends || edge(after) && after != Some(&b' '))
        })
        .filter_map(|hit| {
            let text = String::from_utf8_lossy(&data[hit]).into_owned();
            let list = words(&text);
            let tells = is_telling(&text)
                && is_language(&list)
                && !is_title(&text)
                && !is_from_a_library(&list);
            tells.then_some(text)
        })
        .collect()
}

impl Texts {
    pub fn merge(&mut self, other: Self) {
        // Sorted, because which ones still fit must not depend on chance.
        let mut counts: Vec<_> = other.counts.into_iter().collect();
        counts.sort_unstable();
        for (word, count) in counts {
            self.count(word, count);
        }
        self.orders.extend(other.orders);
        self.orders.sort_by(|a, b| {
            let place = |o: &(usize, Vec<Part>)| o.1.first().map(|p| p.place.clone());
            b.0.cmp(&a.0).then_with(|| place(a).cmp(&place(b)))
        });
        self.orders.truncate(6);
        let mut sentences: Vec<_> = other.sentences.into_iter().collect();
        sentences.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        for (sentence, place) in sentences {
            self.sentence(sentence, place);
        }
    }

    fn count(&mut self, word: String, by: u32) {
        if self.counts.len() < MAX_WORDS || self.counts.contains_key(&word) {
            *self.counts.entry(word).or_default() += by;
        }
    }

    fn sentence(&mut self, mut text: String, home: Home) {
        // The end of a line of code around the text: `Pick a colour')`.
        let code = text.trim_end_matches([')', ']', ';', ',']);
        if let Some(inner) = code.strip_suffix(['\'', '"'])
            && code.len() < text.len()
            && !inner.contains(['\'', '"'])
        {
            text.truncate(inner.len());
        }
        if self.sentences.len() < MAX_SENTENCES {
            self.sentences.entry(text).or_insert(home);
        }
    }

    /// Reads plain bytes and text with two bytes per letter.
    /// `seen` holds the phrases that were counted already.
    #[cfg(test)]
    pub fn read(&mut self, data: &[u8], place: &str, seen: &mut HashSet<Vec<u8>>) {
        self.read_as(data, place, (false, false), seen);
    }

    /// Reads a program whose own texts are known. Those tell what it is for. Only
    /// its buttons are looked for everywhere, since a window can be a web page inside.
    pub fn read_own(&mut self, own: &[u8], all: &[u8], place: &str, kind: (bool, bool)) {
        self.read_as(own, place, kind, &mut HashSet::new());
        let skipped = skipped_pieces(all, place);
        self.orders.extend(orders(all, place, &skipped));
    }

    /// Help and settings are written for people, so they count for more.
    pub fn read_as(
        &mut self,
        data: &[u8],
        place: &str,
        (is_help, is_main): (bool, bool),
        seen: &mut HashSet<Vec<u8>>,
    ) {
        let home = Home {
            place: place.to_owned(),
            is_help,
            is_main,
        };
        let narrow = narrow(data);
        let look = |data| {
            let skipped = skipped_pieces(data, place);
            let orders = || match is_help {
                true => Vec::new(),
                false => orders(data, place, &skipped),
            };
            let texts = || rayon::join(|| phrases(data, &skipped), || sentences(data, &skipped));
            rayon::join(orders, texts)
        };
        // A large program takes seconds here, so all of it runs at once.
        let (plain, wide) = rayon::join(|| look(data), || look(&narrow));
        for (orders, (phrases, sentences)) in [plain, wide] {
            self.orders.extend(orders);
            self.words(phrases, &home, seen);
            for text in sentences {
                self.sentence(text, home.clone());
            }
        }
    }

    /// Reads the names in a game's code, such as `FindRobberyCommand`. A game
    /// shows little text, but its makers name what is in it.
    pub fn read_names(&mut self, data: &[u8]) {
        static NAME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?-u)[A-Za-z][A-Za-z0-9_]{5,60}").expect("built-in pattern is valid")
        });
        let mut counts: BTreeMap<String, u32> = BTreeMap::new();
        let mut seen = HashSet::new();
        for hit in NAME.find_iter(data) {
            let is_alone = hit.start().checked_sub(1).is_some_and(|i| data[i] == 0)
                && data.get(hit.end()) == Some(&0);
            if !is_alone || !seen.insert(hit.as_bytes()) {
                continue;
            }
            let unique: HashSet<String> = split_name(&String::from_utf8_lossy(hit.as_bytes()))
                .into_iter()
                .collect();
            for word in unique {
                *counts.entry(word).or_default() += 1;
            }
        }
        // One name says little. What the game is about is in many.
        counts.retain(|_, count| *count >= 20);
        counts.into_iter().for_each(|(word, n)| self.count(word, n));
    }

    /// Counts the words of phrases. The same text again says nothing new.
    fn words(&mut self, mut phrases: Vec<&[u8]>, home: &Home, seen: &mut HashSet<Vec<u8>>) {
        let by = match (home.is_help, home.is_main) {
            (true, _) => 4,
            (_, true) => 2,
            _ => 1,
        };
        phrases.retain(|phrase| !seen.contains(*phrase) && seen.insert(phrase.to_vec()));
        let lists: Vec<BTreeSet<String>> = phrases
            .par_iter()
            .filter_map(|phrase| {
                let text = String::from_utf8_lossy(phrase);
                let list = words(&text);
                let tells = is_language(&list) && !is_title(&text) && !is_from_a_library(&list);
                tells.then(|| list.into_iter().collect())
            })
            .collect();
        for word in lists.into_iter().flatten() {
            self.count(word, by);
        }
    }

    /// What its buttons, menus or options say, spread over the best places.
    pub fn orders(&self) -> Vec<Part> {
        let mut chosen: Vec<Part> = Vec::new();
        for ((_, list), most) in self.orders.iter().zip([14, 8, 6, 5, 4, 3]) {
            // `Finds duplicate files` is how a tool describes one of its commands.
            // Those come first, and a long list of others is thinned out.
            let is_command = |part: &&Part| {
                let words: Vec<&str> = part.name.split(' ').collect();
                words.len() <= 5 && words[0].ends_with('s')
            };
            let (commands, others): (Vec<&Part>, Vec<&Part>) = list.iter().partition(is_command);
            let commands = commands.into_iter().take(most);
            let left = most - commands.len();
            let step = others.len().div_ceil(left.max(1)).max(1);
            for part in commands.chain(others.into_iter().step_by(step).take(left)) {
                if !chosen
                    .iter()
                    .any(|c| c.name.eq_ignore_ascii_case(&part.name))
                {
                    chosen.push(part.clone());
                }
            }
        }
        chosen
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
        let talk = match word {
            _ if WATCHERS.contains(&word) => 0.15,
            _ if LIBRARY_TALK.contains(&word) => 0.35,
            _ => 1.0,
        };
        rarity * rarity * count.ln_1p() * talk
    }

    /// Sentences that together cover the topics, the most telling first.
    pub fn choose(&self) -> Vec<Part> {
        let mut list: Vec<(&String, &Home, Vec<String>)> = self
            .sentences
            .iter()
            .map(|(text, home)| {
                let mut unique = words(text);
                unique.sort();
                unique.dedup();
                (text, home, unique)
            })
            .collect();
        // One word or name repeated by itself can't fill the list.
        let mut used: HashMap<&str, i32> = HashMap::new();
        // And one file can't either.
        let mut places: HashMap<&str, i32> = HashMap::new();
        // Error messages mostly belong to libraries.
        let kind = |text: &str, home: &Home| -> f64 {
            const TROUBLE: [&str; 12] = [
                "Fail",
                "FAIL",
                "Cannot",
                "Could not",
                "Can't",
                "Error",
                "ERROR",
                "Warning",
                "WARNING",
                "Unable",
                "Unknown",
                "Not ",
            ];
            let trouble = TROUBLE.iter().any(|t| text.starts_with(t));
            let from = match (home.is_help, home.is_main) {
                (true, _) => 1.6,
                (_, true) => 1.25,
                _ => 1.0,
            };
            let lower = text.to_ascii_lowercase();
            let watched = WATCHERS.iter().any(|w| lower.contains(w));
            let from = if watched { from * 0.3 } else { from };
            from * (if trouble { 0.6 } else { 1.0 })
        };
        let base = |unique: &[String]| -> f64 {
            let sum: f64 = unique.iter().map(|w| self.weight(w)).sum();
            sum / (unique.len() as f64 + 3.0).sqrt()
        };
        list.sort_by_cached_key(|s| {
            (
                std::cmp::Reverse((base(&s.2) * kind(s.0, s.1) * 1e6) as u64),
                s.0,
            )
        });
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
                .map(|(i, s)| {
                    let same = places.get(s.1.place.as_str()).copied().unwrap_or(0);
                    let fresh = 0.96f64.powi(same);
                    (i, value(&s.2) * kind(s.0, s.1) * fresh)
                })
                .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
            let Some((index, value)) = best.filter(|b| b.1 > 0.2) else {
                break;
            };
            let _ = value;
            let (text, home, unique) = list.swap_remove(index);
            chosen.push(Part::seen(text, &home.place));
            *places.entry(&home.place).or_default() += 1;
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

/// The words in `FindRobberyCommand` or `voice_overlay`.
fn split_name(name: &str) -> Vec<String> {
    let mut spaced = String::new();
    let mut small = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() && small {
            spaced.push(' ');
        }
        small = c.is_ascii_lowercase();
        spaced.push(c);
    }
    words(&spaced)
}

fn is_build_mark(text: &str) -> bool {
    let has = |f: fn(&u8) -> bool| text.as_bytes().iter().any(f);
    let is_hex = text.len() >= 8 && text.bytes().all(|b| b.is_ascii_hexdigit());
    // Not a word like `Settings` or `PlayList`: a capital late, or a digit.
    let capitals = text.bytes().filter(u8::is_ascii_uppercase).count();
    let is_mixed = text.len() == 8
        && has(u8::is_ascii_lowercase)
        && capitals > 0
        && (has(u8::is_ascii_digit) || capitals > 2);
    (is_hex && has(u8::is_ascii_digit)) || is_mixed
}

/// The names of files and folders that say most about the app, such as
/// `voice_overlay`. Random names and names that every app has are left out.
pub fn telling_names(paths: &[String]) -> Vec<Part> {
    const DULL: [&str; 40] = [
        "appxmanifest",
        "appxmetadata",
        "appxsignature",
        "appxblockmap",
        "codeintegrity",
        "stub",
        "index",
        "main",
        "app",
        "resource",
        "asset",
        "locale",
        "locales",
        "readme",
        "changelog",
        "license",
        "licence",
        "copying",
        "notice",
        "version",
        "config",
        "setting",
        "default",
        "common",
        "util",
        "utils",
        "helper",
        "package",
        "manifest",
        "unins",
        "uninstall",
        "setup",
        "update",
        "updater",
        "bin",
        "lib",
        "share",
        "include",
        "test",
        "docs",
    ];
    // In how many places a word appears, and every name once.
    let mut counts: HashMap<String, u32> = HashMap::new();
    let mut names: HashMap<String, (&str, usize, Vec<String>)> = HashMap::new();
    for path in paths {
        let parts: Vec<&str> = path.split('/').collect();
        for (depth, part) in parts.iter().enumerate() {
            let is_file = depth + 1 == parts.len();
            let name = match part.rsplit_once('.') {
                Some((stem, _)) if is_file => stem,
                _ => part,
            };
            // Pictures come in many sizes: `logo.scale-200_contrast-black`.
            let sizes = [
                ".targetsize-",
                ".scale-",
                ".contrast-",
                ".theme-",
                ".altform-",
            ];
            let name = match sizes.iter().filter_map(|s| name.find(s)).min() {
                Some(at) if is_file => &name[..at],
                _ => name,
            };
            // Build tools add a mark: `editor-DgG1z_Jc.js`, `main.b51a66c1b5.js`.
            let name = match name.rfind(['-', '.']) {
                Some(at) if is_file && is_build_mark(&name[at + 1..]) => &name[..at],
                _ => name,
            };
            let digits = name.bytes().filter(u8::is_ascii_digit).count();
            let list = split_name(name);
            let dull = list.iter().all(|w| DULL.contains(&w.as_str()));
            if !(3..=40).contains(&name.len()) || digits * 3 > name.len() || dull {
                continue;
            }
            if let Some(known) = names.get_mut(&name.to_lowercase()) {
                known.1 += 1;
                continue;
            }
            list.iter()
                .for_each(|w| *counts.entry(w.clone()).or_default() += 1);
            names.insert(name.to_lowercase(), (path, 1, list));
        }
    }
    let weight = |w: &String| {
        let rarity = f64::from(rarity(w).min(8)) / 8.0;
        rarity * f64::from(counts.get(w).copied().unwrap_or(1)).ln_1p()
    };
    let mut used: HashMap<String, i32> = HashMap::new();
    let mut left: Vec<_> = names.into_iter().collect();
    let base = |n: &(&str, usize, Vec<String>)| -> f64 {
        // A folder that holds many files says more than one file.
        let sum: f64 = n.2.iter().map(weight).sum();
        sum / (n.2.len() as f64 + 1.0).sqrt() * (n.1 as f64 + 1.0).ln_1p().sqrt()
    };
    left.sort_by_cached_key(|n| (std::cmp::Reverse((base(&n.1) * 1e6) as u64), n.0.clone()));
    left.truncate(2000);
    let mut chosen = Vec::new();
    while chosen.len() < MOST_NAMES {
        let value = |n: &(&str, usize, Vec<String>)| {
            let times: i32 = n.2.iter().map(|w| used.get(w).copied().unwrap_or(0)).sum();
            base(n) * 0.6f64.powi(times)
        };
        let best = left
            .iter()
            .enumerate()
            .map(|(i, n)| (i, value(&n.1)))
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        let Some((index, _)) = best.filter(|b| b.1 > 0.0) else {
            break;
        };
        let (name, (path, _, list)) = left.remove(index);
        chosen.push(Part::seen(&name, path));
        for word in list {
            *used.entry(word).or_default() += 1;
        }
    }
    chosen
}

/// Text that isn't a licence, a programmer's note or somebody's name list.
/// Small words that show the language of a text.
fn is_english(text: &str) -> bool {
    const ENGLISH: [&str; 30] = [
        "the", "to", "of", "and", "this", "is", "with", "your", "you", "are", "not", "from", "can",
        "was", "that", "it", "all", "when", "if", "into", "without", "or", "new", "only", "a",
        "an", "has", "be", "by", "out",
    ];
    const OTHER: [&str; 66] = [
        "og", "ikke", "som", "til", "av", "af", "het", "niet", "van", "een", "der", "die", "das",
        "und", "nicht", "ist", "ein", "eine", "wird", "le", "les", "des", "est", "pas", "une",
        "vous", "pour", "dans", "il", "di", "che", "della", "sono", "por", "para", "com", "uma",
        "não", "una", "los", "las", "del", "el", "la", "que", "se", "och", "att", "inte", "är",
        "den", "det", "med", "ei", "zijn", "voor", "op", "er", "nie", "jest", "az", "og", "et",
        "ut", "auf", "mit",
    ];
    let lower = text.to_lowercase();
    let (mut english, mut other) = (0, 0);
    for word in lower.split(|c: char| !c.is_alphabetic()) {
        english += usize::from(ENGLISH.contains(&word));
        other += usize::from(OTHER.contains(&word));
    }
    other == 0 || english > other
}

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
    letters * 10 >= text.len() * 6 && !NOISE.iter().any(|n| lower.contains(n)) && is_english(text)
}

/// The two-byte text in a program, as plain bytes with a zero between pieces.
fn narrow(data: &[u8]) -> Vec<u8> {
    let pieces = strings::pieces(data, strings::NO_TEXT);
    let texts: Vec<Vec<u8>> = pieces.par_iter().map(|p| narrow_piece(p.1)).collect();
    texts.concat()
}

fn narrow_piece(data: &[u8]) -> Vec<u8> {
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
            // Zero ends a text. A letter such as `ø` only cuts it.
            let is_letter =
                i + 1 < data.len() && (data[i + 1] == 0 && data[i] >= 0xc0 || data[i + 1] == 1);
            out.push(if is_letter { 0xc3 } else { 0 });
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
    fn texts_of_libraries_do_not_count() {
        let mut texts = Texts::default();
        let data = b"The provided password is incorrect for this torrent\0\
            The app shows seven purple torrents beside a kitchen\0";
        assert!(!is_from_a_library(&words(
            "seven purple torrents beside a kitchen"
        )));
        // Words of the `zip` crate, which many programs contain.
        let library = "provided password is incorrect";
        assert!(
            rows(b"\0The provided password is incorrect\0").len() < 9,
            "{library}"
        );
        texts.read(data, "app.exe", &mut HashSet::new());
        assert!(texts.sentences.keys().any(|s| s.contains("kitchen")));
    }

    #[test]
    fn telling_names_come_from_the_apps_own_files() {
        let paths = [
            "app/PlaylistEditor.dll",
            "app/images/logo.scale-200_contrast-black.png",
            "app/AppxManifest.xml",
            "app/config/settings.ini",
        ]
        .map(str::to_owned);
        let names: Vec<String> = telling_names(&paths).into_iter().map(|p| p.name).collect();
        assert!(
            names
                .iter()
                .any(|n| n.eq_ignore_ascii_case("PlaylistEditor")),
            "{names:?}"
        );
        assert!(
            names
                .iter()
                .all(|n| !n.contains("scale") && !n.contains("Manifest")),
            "{names:?}"
        );
    }

    #[test]
    fn marks_of_build_tools_are_not_part_of_a_name() {
        for mark in ["DgG1z_Jc", "b51a66c1b5", "6cca6c73cc2c59d9", "CgLEwzMX"] {
            assert!(is_build_mark(mark), "{mark}");
        }
        for word in [
            "Settings", "PlayList", "download", "deadbeef", "editor", "12",
        ] {
            assert!(!is_build_mark(word), "{word}");
        }
    }

    #[test]
    fn texts_of_a_monitoring_package_come_after_the_apps_own() {
        let mut data = Vec::new();
        for text in [
            "Update a specific incident dashboard of your Datadog organization",
            "Send a message to the kitchen when the recipe is ready",
        ] {
            data.extend(text.as_bytes());
            data.push(0);
        }
        let mut texts = Texts::default();
        texts.read(&data, "app.exe", &mut HashSet::new());
        let chosen = texts.choose();
        assert!(chosen[0].name.contains("kitchen"), "{chosen:?}");
    }

    #[test]
    fn a_monitoring_package_inside_an_app_is_left_out() {
        let mut data = b"Send a message to the kitchen when it is ready\0".to_vec();
        data.resize(BLOCK, 0);
        for number in 0..20 {
            data.extend(
                format!("Datadog\0Delete the incident dashboard {number} for good\0").bytes(),
            );
        }
        let read = |place: &str| {
            let mut texts = Texts::default();
            texts.read(&data, place, &mut HashSet::new());
            texts.choose().iter().any(|t| t.name.contains("incident"))
        };
        assert!(!read("main.js"));
        assert!(read("datadog-agent.exe"));
    }

    #[test]
    fn other_languages_and_agreements_are_left_out() {
        let danish =
            "Dato for seneste genstart og installation af den nye router til dette netkort.\0"
                .repeat(60);
        let legal =
            "This agreement and the applicable law cover the router in your state.\0".repeat(60);
        let own = "Choose the router and restart the adaptor for your network.\0";
        let gap = "\0".repeat(PIECE);
        let data = format!("{danish}{gap}{legal}{gap}{own}");
        let mut texts = Texts::default();
        texts.read(data.as_bytes(), "Help.exe", &mut HashSet::new());
        let chosen: Vec<_> = texts.choose().into_iter().map(|t| t.name).collect();
        assert_eq!(
            chosen,
            ["Choose the router and restart the adaptor for your network."]
        );
    }

    #[test]
    fn texts_cut_by_a_foreign_letter_are_left_out() {
        for data in [
            "Select the router for netv\u{e6}rk\0".as_bytes().to_vec(),
            "Select the router for netv\u{e6}rk\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect(),
        ] {
            let mut texts = Texts::default();
            texts.read(&data, "Help.exe", &mut HashSet::new());
            assert!(texts.choose().is_empty());
        }
    }

    #[test]
    fn names_in_a_game_say_what_it_is_about() {
        let mut data = vec![0];
        for i in 0..30u8 {
            let letter = char::from(b'A' + i % 26);
            data.extend(format!("Find{letter}{i}RobberyCommand\0").bytes());
        }
        let mut texts = Texts::default();
        texts.read_names(&data);
        assert!(texts.topics().iter().any(|t| t.word == "robbery"));
    }

    #[test]
    fn texts_that_ask_for_consent_to_ads_are_left_out() {
        let notice = "Personalised advertising based on a legitimate interest is explained in this notice.\0".repeat(4);
        let game = "\0Pick a card from the tableau and move the pyramid cards to the pile.\0";
        let data = format!("{notice}{}{game}", "\0".repeat(BLOCK));
        let mut texts = Texts::default();
        texts.read(data.as_bytes(), "Game.exe", &mut HashSet::new());
        let chosen = texts.choose();
        assert!(chosen.iter().all(|t| !t.name.contains("advertising")));
        assert!(chosen.iter().any(|t| t.name.contains("pyramid")));
    }

    #[test]
    fn menus_are_where_many_orders_stand_together() {
        let mut data = b"Open the last file again\0".to_vec();
        data.extend(vec![0; 40_000]);
        for text in [
            "Add a torrent file",
            "Pause all torrents now",
            "Remove the chosen torrents",
            "Show the torrent folder",
            "Set the upload limit",
            "Create a new torrent",
        ] {
            data.extend(text.as_bytes());
            data.push(0);
        }
        let (count, list) = orders(&data, "app.exe", &HashSet::new()).remove(0);
        assert_eq!((count, list.len()), (6, 6));
        assert!(orders(b"Open the last file again\0", "app.exe", &HashSet::new()).is_empty());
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
