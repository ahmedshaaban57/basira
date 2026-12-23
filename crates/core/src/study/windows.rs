//! What is on the windows and in the menus that a program carries inside it.

use pelite::Wrap;
use pelite::resources::{Directory, Name};

/// Most windows or menus to read from one program.
const MOST: usize = 60;

/// Reads small numbers and texts, and stops at the end of the data.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

/// A text, or a number that stands for one.
enum Label {
    Text(String),
    Number(u16),
}

impl Reader<'_> {
    fn word(&mut self) -> Option<u16> {
        let bytes = self.data.get(self.at..self.at + 2)?;
        self.at += 2;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn long(&mut self) -> Option<u32> {
        Some(u32::from(self.word()?) | u32::from(self.word()?) << 16)
    }

    fn skip(&mut self, bytes: usize) {
        self.at = self.at.saturating_add(bytes);
    }

    fn align(&mut self) {
        self.at = self.at.next_multiple_of(4);
    }

    fn text(&mut self) -> Option<String> {
        let mut units = Vec::new();
        loop {
            match self.word()? {
                0 => return Some(String::from_utf16_lossy(&units)),
                unit => units.push(unit),
            }
        }
    }

    fn label(&mut self) -> Option<Label> {
        if self.data.get(self.at..self.at + 2)? == [0xff, 0xff] {
            self.skip(2);
            return self.word().map(Label::Number);
        }
        self.text().map(Label::Text)
    }
}

/// "&Open...\tCtrl+O" is shown as "Open".
fn clean(text: &str) -> String {
    let text = text.split('\t').next().unwrap_or_default();
    let text = text
        .replace("&&", "\u{1}")
        .replace('&', "")
        .replace('\u{1}', "&");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.trim_end_matches(['.', ':']).to_owned()
}

/// One window as "Title: what is on it".
fn dialog(data: &[u8]) -> Option<String> {
    let mut r = Reader { data, at: 0 };
    let is_new = data.get(..4)? == [1, 0, 0xff, 0xff];
    let style = if is_new {
        r.skip(12);
        r.long()?
    } else {
        let style = r.long()?;
        r.skip(4);
        style
    };
    let count = r.word()?;
    r.skip(8);
    r.label()?;
    r.label()?;
    let title = clean(&r.text()?);
    if style & 0x40 != 0 {
        r.skip(if is_new { 6 } else { 2 });
        r.text()?;
    }
    let mut shown: Vec<String> = Vec::new();
    for _ in 0..count.min(80) {
        r.align();
        let style = if is_new {
            r.skip(8);
            r.long()?
        } else {
            let style = r.long()?;
            r.skip(4);
            style
        };
        r.skip(if is_new { 12 } else { 10 });
        let class = r.label()?;
        let text = match r.label()? {
            Label::Text(text) => clean(&text),
            Label::Number(_) => String::new(),
        };
        let extra = r.word()?;
        r.skip(extra.into());
        let named = text.chars().filter(|c| c.is_alphabetic()).count() > 1;
        let kind = match class {
            Label::Number(0x80) => match style & 0xf {
                2 | 3 | 5 | 6 => "tick box",
                4 | 9 => "one of several",
                7 => "group",
                _ => "button",
            },
            Label::Number(0x81) => "input",
            Label::Number(0x83) => "list",
            Label::Number(0x85) => "drop-down",
            Label::Number(_) => "",
            Label::Text(class) => match class.to_ascii_lowercase().as_str() {
                "syslistview32" => "table",
                "systreeview32" => "tree",
                "msctls_progress32" => "progress bar",
                "systabcontrol32" => "tabs",
                _ => "",
            },
        };
        let item = match (kind, named) {
            ("input" | "list" | "drop-down" | "table" | "tree" | "progress bar" | "tabs", _) => {
                format!("[{kind}]")
            }
            ("", true) => text,
            (_, true) => format!("{text} ({kind})"),
            _ => continue,
        };
        shown.push(item);
    }
    let title = if title.is_empty() {
        "A window without a title"
    } else {
        &title
    };
    (!shown.is_empty()).then(|| format!("{title}: {}", shown.join(", ")))
}

/// Each menu as "File: Open, Save".
fn menu(data: &[u8]) -> Option<Vec<String>> {
    let mut r = Reader { data, at: 0 };
    let is_new = r.word()? == 1;
    let header = r.word()?;
    r.skip(header.into());
    let mut list: Vec<(String, Vec<String>)> = Vec::new();
    // How many menus are open around this entry, and which of them end here.
    let mut open: Vec<bool> = vec![false];
    for _ in 0..600 {
        let (is_popup, is_last, text);
        if is_new {
            r.align();
            r.skip(12);
            let Some(info) = r.word() else { break };
            (is_popup, is_last) = (info & 1 != 0, info & 0x80 != 0);
            let Some(label) = r.text() else { break };
            text = clean(&label);
            r.align();
            if is_popup {
                r.skip(4);
            }
        } else {
            let Some(flags) = r.word() else { break };
            (is_popup, is_last) = (flags & 0x10 != 0, flags & 0x80 != 0);
            if !is_popup {
                r.skip(2);
            }
            let Some(label) = r.text() else { break };
            text = clean(&label);
        }
        if let Some(end) = open.last_mut() {
            *end = is_last;
        }
        if is_popup && open.len() == 1 {
            list.push((text, Vec::new()));
        } else if !text.is_empty() {
            if list.is_empty() {
                list.push(("Menu".into(), Vec::new()));
            }
            list.last_mut()?.1.push(text);
        }
        if is_popup {
            open.push(false);
            continue;
        }
        while open.last() == Some(&true) {
            open.pop();
        }
        if open.is_empty() {
            break;
        }
    }
    list.retain(|(_, entries)| !entries.is_empty());
    let line = |(name, entries): &(String, Vec<String>)| {
        let name = if name.is_empty() { "Menu" } else { name };
        format!("{name}: {}", entries.join(", "))
    };
    Some(list.iter().map(line).collect())
}

/// The English one, or else the first.
fn in_english<'a>(languages: Directory<'a>) -> Option<&'a [u8]> {
    let is_english = |name: &Name| matches!(name, Name::Id(id) if id & 0x3ff == 9);
    let entry = languages
        .entries()
        .find(|e| e.name().is_ok_and(|n| is_english(&n)))
        .or_else(|| languages.entries().next())?;
    entry.entry().ok()?.data()?.bytes().ok()
}

/// The windows and the menus of a Windows program.
pub fn read(data: &[u8]) -> (Vec<String>, Vec<String>) {
    let all = |kind: u32| -> Option<Vec<&[u8]>> {
        let resources = match pelite::PeFile::from_bytes(data).ok()? {
            Wrap::T32(f) => pelite::pe32::Pe::resources(f),
            Wrap::T64(f) => pelite::pe64::Pe::resources(f),
        };
        let list = resources.ok()?.root().ok()?.get_dir(Name::Id(kind)).ok()?;
        let each = list.entries().take(MOST);
        Some(
            each.filter_map(|e| in_english(e.entry().ok()?.dir()?))
                .collect(),
        )
    };
    let windows = all(5).unwrap_or_default().into_iter().filter_map(dialog);
    let menus = all(4)
        .unwrap_or_default()
        .into_iter()
        .filter_map(menu)
        .flatten();
    (windows.collect(), menus.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(out: &mut Vec<u8>, text: &str) {
        out.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }

    #[test]
    fn a_window_lists_what_is_on_it() {
        let mut data = 0x40u32.to_le_bytes().to_vec();
        data.extend([0; 4]);
        data.extend(3u16.to_le_bytes());
        data.extend([0; 12]);
        text(&mut data, "Add to &Archive");
        data.extend(8u16.to_le_bytes());
        text(&mut data, "MS Shell Dlg");
        for (style, class, label) in [
            (3u32, 0x80u16, "&Delete files after"),
            (0, 0x81, ""),
            (1, 0x80, "OK"),
        ] {
            data.resize(data.len().next_multiple_of(4), 0);
            data.extend(style.to_le_bytes());
            data.extend([0; 14]);
            data.extend([0xff, 0xff]);
            data.extend(class.to_le_bytes());
            text(&mut data, label);
            data.extend([0; 2]);
        }
        assert_eq!(
            dialog(&data).as_deref(),
            Some("Add to Archive: Delete files after (tick box), [input], OK (button)")
        );
        // A damaged one is left out, never a crash.
        for end in 0..data.len() {
            let _ = dialog(&data[..end]);
        }
    }

    #[test]
    fn menus_keep_their_entries() {
        let mut data = vec![0; 4];
        for (flags, id, label) in [
            (0x10u16, false, "&File"),
            (0, true, "&Open...\tCtrl+O"),
            (0x80, true, "E&xit"),
            (0x90, false, "&Help"),
            (0x80, true, "About"),
        ] {
            data.extend(flags.to_le_bytes());
            data.extend(vec![1; if id { 2 } else { 0 }]);
            text(&mut data, label);
        }
        assert_eq!(menu(&data).unwrap(), ["File: Open, Exit", "Help: About"]);
        for end in 0..data.len() {
            let _ = menu(&data[..end]);
        }
    }
}
