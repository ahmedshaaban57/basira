//! The labels of a .NET program: what its buttons, menus and settings say. Its
//! makers keep them in lists of a name and a text, and in compiled screens.

use memchr::memmem;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

/// Most entries to read from one list.
const MOST: usize = 20_000;
const MOST_GROUPS: usize = 14;
const MOST_LABELS: usize = 16;

#[derive(Debug, Default)]
pub struct Labels {
    /// Where the app says what it is.
    pub about: Vec<String>,
    /// Names of its screens, such as `settings/search`.
    pub screens: Vec<String>,
    /// Labels that belong together, as "Sort: Name, Path, Size".
    pub groups: Vec<String>,
}

fn long(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
}

/// A number in steps of 7 bits.
fn seven(data: &[u8], at: &mut usize) -> Option<usize> {
    let mut value = 0;
    for step in 0..5 {
        let byte = *data.get(*at)?;
        *at += 1;
        value |= usize::from(byte & 0x7f) << (step * 7);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn sized<'a>(data: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    let size = seven(data, at)?;
    let bytes = data.get(*at..at.checked_add(size)?)?;
    *at += size;
    Some(bytes)
}

enum Value<'a> {
    Text(&'a str),
    /// The rest of the program from here on.
    Bytes(&'a [u8]),
}

/// One list of resources, which starts at `data[0]`.
fn list(data: &[u8]) -> Option<Vec<(String, Value<'_>)>> {
    let mut at = long(data, 8)?.checked_add(12)?;
    let version = long(data, at)?;
    let (count, kinds) = (long(data, at + 4)?, long(data, at + 8)?);
    if !matches!(version, 1 | 2) || count > MOST || kinds > 1000 {
        return None;
    }
    at += 12;
    let mut names = Vec::new();
    for _ in 0..kinds {
        names.push(sized(data, &mut at)?);
    }
    let places = at.checked_next_multiple_of(8)? + count * 4;
    let start = long(data, places + count * 4)?;
    let base = places + count * 4 + 4;
    let entry = |index: usize| {
        let mut at = base.checked_add(long(data, places + index * 4)?)?;
        let name = sized(data, &mut at)?;
        let name = name.as_chunks::<2>().0.iter();
        let name: Vec<u16> = name.map(|b| u16::from_le_bytes(*b)).collect();
        let mut at = start.checked_add(long(data, at)?)?;
        let kind = seven(data, &mut at)?;
        let is_text = match version {
            1 => names.get(kind)?.starts_with(b"System.String"),
            _ => kind == 1,
        };
        let value = match is_text {
            true => Value::Text(std::str::from_utf8(sized(data, &mut at)?).ok()?),
            false => Value::Bytes(data.get(at..)?),
        };
        Some((String::from_utf16_lossy(&name), value))
    };
    Some((0..count).filter_map(entry).collect())
}

/// "_Open...\tCtrl+O" is shown as "Open".
fn clean(text: &str) -> Option<String> {
    let text = text.split(['\t', '\n']).next()?.replace(['_', '&'], "");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_end_matches(['.', ':', '…']);
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let fits = (3..=48).contains(&text.len()) && letters * 10 >= text.chars().count() * 7;
    (fits && !text.contains(['{', '<', '\\', '/', ',', '=', '_', '.', ';']))
        .then(|| text.to_owned())
}

/// The words in `SortByName`, `sort_by_name` or `sort.by.name`.
fn split(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut was_small = false;
    for letter in name.chars() {
        if !letter.is_alphabetic() {
            words.push(String::new());
        } else if letter.is_uppercase() && was_small || words.is_empty() {
            words.push(letter.to_string());
        } else if let Some(last) = words.last_mut() {
            last.push(letter);
        }
        was_small = letter.is_lowercase();
    }
    words.retain(|w| !w.is_empty());
    words
}

/// The texts written directly into a compiled screen.
fn screen_texts(data: &[u8]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut at = 0;
    while at + 3 < data.len() && found.len() < 200 {
        // What stands before the text, for the three kinds of entry with one.
        let before = match data[at] {
            0x10 => 0,
            0x05 => 2,
            0x24 => 4,
            _ => {
                at += 1;
                continue;
            }
        };
        let read = || {
            let mut next = at + 1;
            let size = seven(data, &mut next)?;
            // The size counts itself, and a text from 128 letters on is no label.
            let end = (at + 1).checked_add(size)?;
            let mut place = at + 2 + before;
            let text = sized(data, &mut place)?;
            (size < 128 && place == end).then_some((std::str::from_utf8(text).ok()?, end))
        };
        let Some((text, end)) = read() else {
            at += 1;
            continue;
        };
        // One word can be a setting, such as a colour. Two are for people.
        let is_word = |t: &str| !t.chars().skip(1).any(char::is_uppercase);
        let label = clean(text).filter(|t| t.contains(' ') || before == 0 && is_word(t));
        let label = label.filter(|t| t.starts_with(char::is_uppercase));
        if let Some(label) = label.filter(|t| !found.contains(t)) {
            found.push(label);
        }
        at = end;
    }
    found
}

/// Whether a screen is a part of the design, such as the look of a button.
fn is_design(path: &str) -> bool {
    const DESIGN: [&str; 12] = [
        "theme",
        "style",
        "template",
        "image",
        "resource",
        "generic",
        "color",
        "brush",
        "icon",
        "font",
        "converter",
        "dictionar",
    ];
    DESIGN.iter().any(|d| path.contains(d)) || path == "app"
}

/// The program without the large lists that it only holds as data, such as an
/// XML file with the menus of other programs. They say nothing about its own.
pub fn without_data(data: &[u8]) -> Option<Vec<u8>> {
    const LARGE: usize = 4096;
    let mut out: Option<Vec<u8>> = None;
    let marks = memmem::find_iter(data, b"\xce\xca\xef\xbe\x01\0\0\0");
    for (_, value) in marks.take(500).filter_map(|at| list(&data[at..])).flatten() {
        let Value::Text(text) = value else { continue };
        let start = text.trim_start_matches(['\u{feff}', ' ', '\r', '\n']);
        if text.len() < LARGE || !start.starts_with("<?xml") {
            continue;
        }
        // Where the text stands in the program.
        let at = text.as_ptr() as usize - data.as_ptr() as usize;
        out.get_or_insert_with(|| data.to_vec())[at..at + text.len()].fill(0);
    }
    out
}

/// The texts of a list of translations (gettext, `.mo`), as the makers wrote
/// them in the program itself. The translations are left out.
pub fn originals(data: &[u8]) -> Option<Vec<&str>> {
    if !data.starts_with(b"\xde\x12\x04\x95") {
        return None;
    }
    let (count, table) = (long(data, 8)?, long(data, 12)?);
    let text = |index: usize| {
        let row = table.checked_add(index * 8)?;
        let (size, at) = (long(data, row)?, long(data, row + 4)?);
        let text = std::str::from_utf8(data.get(at..at.checked_add(size)?)?).ok()?;
        // A word about the place can stand in front, and the plural behind.
        let text = text.rsplit('\u{4}').next()?.split('\0').next()?;
        (!text.is_empty()).then_some(text)
    };
    Some((0..count.min(MOST)).filter_map(text).collect())
}

/// The texts of a JSON file that holds an app's labels in English.
pub fn from_json(data: &[u8]) -> Option<Vec<String>> {
    fn collect(value: serde_json::Value, texts: &mut Vec<String>) {
        use serde_json::Value;
        match value {
            _ if texts.len() >= MOST => {}
            Value::String(text) if !text.is_empty() => texts.push(text),
            Value::Array(list) => list.into_iter().for_each(|v| collect(v, texts)),
            Value::Object(list) => list.into_iter().for_each(|v| collect(v.1, texts)),
            _ => {}
        }
    }
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let mut texts = Vec::new();
    collect(serde_json::from_slice(data).ok()?, &mut texts);
    Some(texts)
}

/// What an app with such a list says about itself and on its buttons.
pub fn from_originals(texts: &[&str]) -> Labels {
    static ABOUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:%s|[A-Z][\w-]*(?: [A-Z][\w-]*){0,2}) (?:is an?|lets you|helps you) [a-z]")
            .expect("built-in pattern is valid")
    });
    let mut labels = Labels::default();
    let says = |t: &&&str| ABOUT.is_match(t) && (5..50).contains(&t.split_whitespace().count());
    labels.about = texts
        .iter()
        .filter(says)
        .take(3)
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let mut seen = HashSet::new();
    let orders: Vec<String> = texts
        .iter()
        .filter(|t| !ABOUT.is_match(t))
        .filter_map(|t| clean(t))
        .filter(|t| t.contains(' ') && seen.insert(t.to_lowercase()))
        .collect();
    // All of a small list, and a part of each region of a long one.
    for part in orders.chunks(orders.len().div_ceil(4).max(MOST_LABELS)) {
        if part.len() >= 3 {
            labels.groups.push(show("Labels", part.to_vec()));
        }
    }
    labels
}

/// A list of labels in one text, with lines such as `OpenWith = ...` under
/// titles such as `[SideBar]`. The names tell it in any language.
fn listed(text: &str) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines().take(MOST).map(str::trim) {
        if let Some(title) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            groups.push((split(title).join(" "), Vec::new()));
        } else if let Some((name, value)) = line.split_once('=')
            && let Some((_, list)) = groups.last_mut()
            && !value.trim().is_empty()
            && !line.starts_with([';', '#'])
        {
            let label = clean(value).filter(|v| v.is_ascii());
            let label = label.or_else(|| clean(&split(name.trim()).join(" ")));
            list.extend(label.filter(|l| l.is_ascii() && !list.contains(l)));
        }
    }
    groups.retain(|g| g.1.len() >= 4 && clean(&g.0).is_some());
    groups
}

pub fn read(data: &[u8]) -> Labels {
    let mut labels = Labels::default();
    let mut groups: BTreeMap<String, Vec<(Vec<String>, String)>> = BTreeMap::new();
    let mut all = BTreeSet::new();
    let mut screens: Vec<String> = Vec::new();
    let mut written: Vec<(usize, String)> = Vec::new();
    let marks = memmem::find_iter(data, b"\xce\xca\xef\xbe\x01\0\0\0");
    for (name, value) in marks.take(500).filter_map(|at| list(&data[at..])).flatten() {
        match value {
            Value::Bytes(bytes) => {
                let lower = name.to_ascii_lowercase();
                let Some(path) = lower.strip_suffix(".baml") else {
                    continue;
                };
                if is_design(path) {
                    continue;
                }
                labels.screens.push(path.to_owned());
                let Some(size) = long(bytes, 0) else {
                    continue;
                };
                let screen = bytes.get(4..size.saturating_add(4).min(bytes.len()));
                let texts = screen_texts(screen.unwrap_or_default());
                if texts.len() >= 2 {
                    screens.push(show(path, texts));
                }
            }
            Value::Text(text) if text.contains("\n[") => {
                let found = listed(text).into_iter();
                written.extend(found.map(|(title, list)| (list.len(), show(&title, list))));
            }
            Value::Text(text) => {
                let (words, lower) = (split(&name), name.to_ascii_lowercase());
                let about = ["about", "app", "product"];
                let says = ["description", "slogan", "tagline"];
                if about.iter().any(|a| lower.starts_with(a))
                    && says.iter().any(|s| lower.ends_with(s))
                    && (4..40).contains(&text.split_whitespace().count())
                {
                    labels.about.push(text.trim().to_owned());
                }
                let first = words.first().map(|w| w.to_lowercase()).unwrap_or_default();
                let trouble = ["error", "exception", "arg", "invalid", "err", "log"];
                if let Some(text) = clean(text).filter(|_| !trouble.contains(&&*first))
                    && all.insert(text.to_lowercase())
                {
                    groups.entry(first).or_default().push((words, text));
                }
            }
        }
    }
    let mut lists = written;
    let mut alone = Vec::new();
    for group in groups.into_values() {
        if group.len() < 3 {
            alone.extend(group.into_iter().map(|g| g.1));
            continue;
        }
        // The words that all names in the group start with.
        let same = |i: usize| group.iter().all(|g| g.0.get(i) == group[0].0.get(i));
        let count = (0..4).take_while(|i| same(*i)).count().max(1);
        let title = group[0].0.iter().take(count).cloned().collect::<Vec<_>>();
        let texts: Vec<String> = group.into_iter().map(|g| g.1).collect();
        lists.push((texts.len(), show(&title.join(" "), texts)));
    }
    if alone.len() >= 3 {
        lists.push((alone.len(), show("Others", alone)));
    }
    lists.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    labels.groups = lists.into_iter().map(|l| l.1).chain(screens).collect();
    labels.groups.truncate(MOST_GROUPS);
    labels.screens.sort();
    labels
}

/// "Title: one, two", spread over the whole list when it is long.
fn show(title: &str, mut texts: Vec<String>) -> String {
    texts.sort_by_key(|t| t.split(' ').count().min(4));
    let step = texts.len().div_ceil(MOST_LABELS).max(1);
    let texts: Vec<String> = texts.into_iter().step_by(step).collect();
    format!("{title}: {}", texts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_in_json_are_read() {
        let data =
            b"\xef\xbb\xbf{\"a\": \"Plant a tree\", \"b\": {\"c\": [\"Water it\", 3, \"\"]}}";
        assert_eq!(from_json(data).unwrap(), ["Plant a tree", "Water it"]);
        assert!(from_json(b"{\"a\": ").is_none());
        // Too many boxes in boxes end with an error, not with a crash.
        assert!(from_json("[".repeat(100_000).as_bytes()).is_none());
    }

    fn short(out: &mut Vec<u8>, bytes: &[u8]) {
        // Seven bits at a time, the last ones without the mark.
        let mut size = bytes.len();
        while size > 127 {
            out.push(size as u8 | 128);
            size >>= 7;
        }
        out.push(size as u8);
        out.extend(bytes);
    }

    /// A list as .NET writes it. A value that starts with a zero isn't a text.
    fn resources(list: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut names, mut places, mut values) = (Vec::new(), Vec::new(), Vec::new());
        for (name, value) in list {
            places.extend((names.len() as u32).to_le_bytes());
            let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            short(&mut names, &wide);
            names.extend((values.len() as u32).to_le_bytes());
            if value.first() == Some(&0) {
                values.push(33);
                values.extend((value.len() as u32 - 1).to_le_bytes());
                values.extend(&value[1..]);
            } else {
                values.push(1);
                short(&mut values, value);
            }
        }
        let mut out = b"\xce\xca\xef\xbe\x01\0\0\0\x04\0\0\0skip".to_vec();
        for number in [2, list.len() as u32, 0] {
            out.extend(number.to_le_bytes());
        }
        out.resize(out.len().next_multiple_of(8), 0);
        out.extend(vec![0; list.len() * 4]);
        out.extend(places);
        let start = out.len() + 4 + names.len();
        out.extend((start as u32).to_le_bytes());
        out.extend([names, values].concat());
        out
    }

    fn sample() -> Vec<u8> {
        let mut screen = b"\0\x0c\0MSBAML".to_vec();
        for text in ["Plant a new tree", "Water all beds"] {
            screen.extend([0x10, text.len() as u8 + 2]);
            short(&mut screen, text.as_bytes());
        }
        let one = resources(&[
            ("AboutDescription", b"Keeps a diary of your garden."),
            ("SortByName", b"_Name"),
            ("SortByDate", b"Date planted..."),
            ("SortBySize", b"Height"),
            ("ErrorNoFile", b"File not found"),
        ]);
        let two = resources(&[
            ("views/garden.baml", &screen),
            ("themes/dark.baml", &screen),
        ]);
        [b"MZ".to_vec(), one, two].concat()
    }

    #[test]
    fn labels_are_grouped_by_their_names() {
        let labels = read(&sample());
        assert_eq!(labels.about, ["Keeps a diary of your garden."]);
        assert_eq!(labels.screens, ["views/garden"]);
        assert_eq!(
            labels.groups,
            [
                "Sort By: Name, Height, Date planted",
                "views/garden: Water all beds, Plant a new tree"
            ]
        );
    }

    /// A list of translations. What stands in the second list isn't read.
    fn translations(texts: &[&str]) -> Vec<u8> {
        let mut out = b"\xde\x12\x04\x95\0\0\0\0".to_vec();
        let rows = 20 + texts.len() * 8;
        for number in [texts.len(), 20, rows] {
            out.extend((number as u32).to_le_bytes());
        }
        let mut at = rows;
        for text in texts {
            out.extend((text.len() as u32).to_le_bytes());
            out.extend((at as u32).to_le_bytes());
            at += text.len() + 1;
        }
        texts.iter().for_each(|t| {
            out.extend(t.as_bytes());
            out.push(0);
        });
        out
    }

    #[test]
    fn the_apps_own_words_come_from_its_translations() {
        let data = translations(&[
            "",
            "%s is a small tool that keeps a diary\nof your garden.",
            "_Water All Beds…",
            "menu\u{4}Plant a _Tree",
            "%d bed\0%d beds",
            "Cut the Roses",
            "Close",
        ]);
        let texts = originals(&data).unwrap();
        assert_eq!(texts.len(), 6);
        let labels = from_originals(&texts);
        assert_eq!(
            labels.about,
            ["%s is a small tool that keeps a diary of your garden."]
        );
        assert_eq!(
            labels.groups,
            ["Labels: Water All Beds, Plant a Tree, Cut the Roses"]
        );
        assert!(originals(b"MZ").is_none());
    }

    #[test]
    fn a_list_in_another_language_is_told_by_its_names() {
        let list = "; 说明\n[SideBar]\nOpenWith = 打开方式\nSendTo = 发送到\nRecycleBin = 回收站\nNew = New item\n\n[Empty]\nA = 1\n";
        let labels = read(&resources(&[("Words", list.as_bytes())]));
        assert_eq!(
            labels.groups,
            ["Side Bar: Open With, Send To, Recycle Bin, New item"]
        );
    }

    #[test]
    fn large_lists_in_a_program_are_not_its_own_words() {
        let xml = format!("<?xml version='1.0'?>{}", "<a t='Peel it'/>".repeat(300));
        let data = resources(&[
            ("Data", xml.as_bytes()),
            ("AppTagline", b"Grows a garden at home."),
        ]);
        let clean = without_data(&data).unwrap();
        assert_eq!(clean.len(), data.len());
        assert!(memmem::find(&data, b"Peel").is_some());
        assert!(memmem::find(&clean, b"Peel").is_none());
        assert_eq!(read(&clean).about, ["Grows a garden at home."]);
        assert!(without_data(&sample()).is_none());
    }

    #[test]
    fn damaged_lists_never_crash() {
        let list = translations(&["Water all beds", "Plant a tree", "Cut the roses"]);
        for at in 0..list.len() {
            originals(&list[..at]);
            for value in [0, 0x7f, 0xff] {
                let mut bad = list.clone();
                bad[at] = value;
                originals(&bad).map(|texts| from_originals(&texts));
            }
        }
        let good = sample();
        for at in 0..good.len() {
            read(&good[..at]);
            for value in [0, 0x7f, 0xff] {
                let mut bad = good.clone();
                bad[at] = value;
                read(&bad);
            }
        }
    }
}
