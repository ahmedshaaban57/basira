//! Opens setup files made with NSIS, without running them.
//!
//! Such a file is a small program, then a header with the steps of the setup,
//! then the files. Three layouts are read: everything in one compressed stream,
//! each part compressed by itself, and the newer one (2024) with the stream cut
//! into pieces. What isn't known here, such as NSIS's own bzip2, is left to 7-Zip.

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::Read;

const MARK: &[u8] = b"\xef\xbe\xad\xdeNullsoftInst";
/// The most that is unpacked in memory.
const MAX: usize = 768 * 1024 * 1024;
const MAX_HEADER: usize = 64 * 1024 * 1024;
/// The step that writes a file, and the one that chooses the folder.
const EXTRACT: u32 = 20;
const FOLDER: u32 = 11;

fn number(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
}

fn long(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(8)?)?;
    usize::try_from(u64::from_le_bytes(bytes.try_into().ok()?)).ok()
}

fn piece(data: &[u8], at: usize, size: usize) -> Option<&[u8]> {
    data.get(at..at.checked_add(size)?)
}

fn is_lzma(data: &[u8]) -> bool {
    // Settings that every NSIS uses, then the size of the window, then a zero.
    data.first() == Some(&0x5d)
        && data.get(5) == Some(&0)
        && number(data, 1).is_some_and(|window| window <= 256 * 1024 * 1024)
}

fn read_all(reader: impl Read, limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut out).ok()?;
    (out.len() <= limit).then_some(out)
}

fn expand(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    if !is_lzma(data) {
        return read_all(flate2::read::DeflateDecoder::new(data), limit);
    }
    let window = number(data, 1)?.max(4096) as u32;
    let reader = lzma_rust2::LzmaReader::new(&data[5..], u64::MAX, 3, 0, 2, window, None).ok()?;
    read_all(reader, limit)
}

/// The header, and where the files are.
struct Opened<'a> {
    header: Vec<u8>,
    files: Cow<'a, [u8]>,
    /// How many bytes hold the size of a file.
    wide: bool,
}

fn open_at(data: &[u8], start: usize) -> Option<Opened<'_>> {
    let size = number(data, start + 20)?;
    let rest = data.get(start + 28..)?;
    if size > MAX_HEADER {
        return None;
    }
    // The newer layout: the size of all files, then pieces of up to 2 MB.
    if rest.get(11..).is_some_and(is_lzma) {
        let (mut all, mut at) = (Vec::new(), 8);
        loop {
            let length = piece(rest, at, 3)?;
            let length =
                usize::from(length[0]) | usize::from(length[1]) << 8 | usize::from(length[2]) << 16;
            if length == 0 {
                break;
            }
            let part = piece(rest, at + 3, length).filter(|p| is_lzma(p))?;
            all.append(&mut expand(part, MAX - all.len())?);
            at += 3 + length;
        }
        if long(&all, 0)? != size {
            return None;
        }
        let files = all.split_off(all.len().min(8 + size));
        return Some(Opened {
            header: all.split_off(8),
            files: Cow::Owned(files),
            wide: true,
        });
    }
    // Each part by itself, with its size in front.
    let first = number(rest, 0)?;
    let length = first & 0x7fff_ffff;
    if first >> 31 == 1
        && let Some(part) = piece(rest, 4, length)
        && let Some(header) = expand(part, MAX_HEADER).filter(|h| h.len() == size)
    {
        return Some(Opened {
            header,
            files: Cow::Borrowed(&rest[4 + length..]),
            wide: false,
        });
    }
    let mut all = expand(rest, MAX)?;
    if number(&all, 0)? != size || all.len() < 4 + size {
        return None;
    }
    let files = all.split_off(4 + size);
    Some(Opened {
        header: all.split_off(4),
        files: Cow::Owned(files),
        wide: false,
    })
}

/// A text of the setup. Places such as `$INSTDIR` are codes in it.
fn text(table: &[u8], wide: bool, index: usize) -> Option<String> {
    let step = if wide { 2 } else { 1 };
    let units = table.get(index.checked_mul(step)?..)?.chunks_exact(step);
    let mut units = units.map(|u| match u {
        [a, b] => u16::from_le_bytes([*a, *b]),
        _ => u16::from(u[0]),
    });
    let mut out = Vec::new();
    while let Some(unit) = units.next().filter(|u| *u != 0) {
        if out.len() > 1024 {
            return None;
        }
        if !(1..=4).contains(&unit) {
            out.push(unit);
            continue;
        }
        let (low, high) = match units.next()? {
            code if wide => (code & 0x7f, code >> 8 & 0x7f),
            code => (code & 0x7f, units.next()? & 0x7f),
        };
        let place = match (unit, low | high << 7) {
            (3, 21) => "$INSTDIR",
            (3, 22) => "$OUTDIR",
            (3, 25) => "$TEMP",
            (3, 26) => "$PLUGINSDIR",
            (2, _) => "$SYSTEM",
            _ => "$OTHER",
        };
        out.extend(place.encode_utf16());
    }
    Some(String::from_utf16_lossy(&out).replace('\\', "/"))
}

/// Gives every file of the setup to `each`, with its place in the app's folder.
/// `None` means that this kind of setup file isn't known here.
pub fn open(data: &[u8], mut each: impl FnMut(&str, &[u8])) -> Option<()> {
    let opened = memchr::memmem::find_iter(data, MARK)
        .take(4)
        .filter_map(|at| at.checked_sub(4))
        .find_map(|start| open_at(data, start))?;
    let header = &opened.header;
    // Flags, then the place and the number of: pages, sections, steps, texts.
    let (steps, count) = (number(header, 20)?, number(header, 24)?);
    let (texts, after) = (number(header, 28)?, number(header, 36)?);
    let room = texts.checked_sub(steps)?;
    let width = room.checked_div(count)?;
    if !matches!(width, 28 | 36) || width * count != room {
        return None;
    }
    let table = header.get(texts..after).or(header.get(texts..))?;
    let wide = table.starts_with(&[0, 0]);

    let mut seen = HashSet::new();
    let mut total = 0;
    let mut folder = String::new();
    for step in header.get(steps..texts)?.chunks_exact(width) {
        let value = |index: usize| number(step, index * 4);
        match value(0)? as u32 {
            FOLDER if value(2)? != 0 => {
                folder = text(table, wide, value(1)?)?.replace("$OUTDIR", &folder);
            }
            EXTRACT => {
                let Some(name) = text(table, wide, value(2)?) else {
                    continue;
                };
                let name = match name.starts_with('$') || folder.is_empty() {
                    true => name.replace("$OUTDIR", &folder),
                    false => format!("{folder}/{name}"),
                };
                let name = name.trim_start_matches("$INSTDIR").trim_start_matches('/');
                // The same file for another kind of computer, or used twice.
                if name.is_empty() || !seen.insert(name.to_lowercase()) {
                    continue;
                }
                let at = value(3)?;
                let content = if opened.wide {
                    let size = long(&opened.files, at);
                    size.and_then(|size| piece(&opened.files, at + 8, size))
                        .map(Cow::Borrowed)
                } else {
                    number(&opened.files, at).and_then(|size| {
                        let part = piece(&opened.files, at + 4, size & 0x7fff_ffff)?;
                        match size >> 31 {
                            1 => expand(part, MAX).map(Cow::Owned),
                            _ => Some(Cow::Borrowed(part)),
                        }
                    })
                };
                if let Some(content) = content {
                    total += content.len();
                    if total > 4 * MAX {
                        break;
                    }
                    each(name, &content);
                }
            }
            _ => {}
        }
    }
    (!seen.is_empty()).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(data: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
        let mut out = vec![];
        open(data, |name, content| {
            out.push((name.to_owned(), content.to_vec()))
        })?;
        Some(out)
    }

    /// The same small setup in every layout. `tests/nsis/make.py` made them.
    const ALL: [(&str, &[u8]); 4] = [
        ("pieces", include_bytes!("../tests/nsis/pieces.bin")),
        ("one stream", include_bytes!("../tests/nsis/stream.bin")),
        ("deflate", include_bytes!("../tests/nsis/deflate.bin")),
        ("each part", include_bytes!("../tests/nsis/parts.bin")),
    ];

    #[test]
    fn every_layout_gives_the_same_files() {
        for (layout, data) in ALL {
            let files = files(data).expect(layout);
            let names: Vec<&str> = files.iter().map(|f| &*f.0).collect();
            let expected = ["$PLUGINSDIR/System.dll", "garden.exe", "help/roses.txt"];
            assert_eq!(names, expected, "{layout}");
            assert_eq!(files[1].1, b"MZ water the garden ".repeat(20), "{layout}");
            assert_eq!(files[2].1, b"Roses like the sun.", "{layout}");
        }
    }

    #[test]
    fn a_damaged_setup_never_stops_basira() {
        for (_, data) in ALL {
            for cut in 0..data.len() {
                let _ = files(&data[..cut]);
                for value in [0, 0x7f, 0xff] {
                    let mut copy = data.to_vec();
                    copy[cut] = value;
                    let _ = files(&copy);
                }
            }
        }
        assert!(files(b"MZ no setup").is_none());
    }
}
