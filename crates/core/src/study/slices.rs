//! Tells the texts of a Rust or Go program apart. Both keep them side by side
//! without a mark between them: `Finds duplicate filesFinds empty folders`. Code
//! points at the start of each one, and that shows where the last one ends.

use memchr::memmem;
use rayon::prelude::*;
use regex::bytes::Regex;
use std::borrow::Cow;
use std::ops::Range;
use std::sync::LazyLock;

struct Section {
    rva: usize,
    at: usize,
    size: usize,
    is_code: bool,
}

/// The start of memory and the sections of a 64-bit Windows program.
fn sections(data: &[u8]) -> Option<(u64, Vec<Section>)> {
    let pe = goblin::pe::PE::parse(data).ok().filter(|pe| pe.is_64)?;
    let sections = pe.sections.iter().filter_map(|s| {
        let at = s.pointer_to_raw_data as usize;
        let size = (s.size_of_raw_data as usize).min(data.len().checked_sub(at)?);
        Some(Section {
            rva: s.virtual_address as usize,
            at,
            size,
            is_code: s.characteristics & 0x2000_0000 != 0,
        })
    });
    Some((pe.image_base, sections.collect()))
}

/// A number of four bytes, as a place or a size.
fn number(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
}

/// Where the code points: each place in the file that a `lea` takes the address of.
fn targets<'a>(
    data: &'a [u8],
    sections: &'a [Section],
    code: Range<usize>,
) -> impl Iterator<Item = usize> + 'a {
    let code = code.start.min(data.len())..code.end.min(data.len());
    let home = sections
        .iter()
        .find(|s| (s.at..s.at + s.size).contains(&code.start));
    let bytes = &data[code.clone()];
    memchr::memchr_iter(0x8d, bytes).filter_map(move |i| {
        let home = home?;
        if i == 0 || bytes[i - 1] & 0xfb != 0x48 || bytes.get(i + 1)? & 0xc7 != 5 {
            return None;
        }
        let far = number(data, code.start + i + 2)? as u32 as i32;
        let next = (home.rva + code.start + i + 6 - home.at) as i64;
        place(sections, usize::try_from(next + i64::from(far)).ok()?)
    })
}

/// The place in the file of an address in memory.
fn place(sections: &[Section], rva: usize) -> Option<usize> {
    let hit = |s: &&Section| rva.checked_sub(s.rva).is_some_and(|o| o < s.size);
    sections.iter().find(hit).map(|s| s.at + (rva - s.rva))
}

/// The texts that the app's own functions use, in a Go program. Go keeps a list
/// of all functions with their full names, which tells them from a library's.
/// Each text starts with a capital letter here, as in programs of other languages.
pub fn own_go_texts(data: &[u8]) -> Option<Vec<u8>> {
    static MODULE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?-u)\nmod\t([^\t\n]{3,200})\t").expect("built-in pattern is valid")
    });
    let (base, sections) = sections(data)?;
    let module = MODULE.captures(data)?[1].to_vec();
    // The list's first bytes, then the sizes of one step and of an address.
    let list = memmem::find(data, b"\xf1\xff\xff\xff\0\0\x01\x08")?;
    let field = |i: usize| -> Option<u64> {
        let at = list + 8 + i * 8;
        Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?))
    };
    let (count, names, table) = (field(0)?, field(3)?, field(7)?);
    let count = usize::try_from(count).ok().filter(|c| *c < 2_000_000)?;
    let names = list.checked_add(usize::try_from(names).ok()?)?;
    let table = list.checked_add(usize::try_from(table).ok()?)?;
    // Newer editions of Go leave out where the code starts.
    let code = sections.iter().find(|s| s.is_code)?;
    let first = match field(2)?.checked_sub(base) {
        Some(rva) => place(&sections, usize::try_from(rva).ok()?)?,
        None => code.at,
    };
    let is_own = |name: &[u8]| {
        name.starts_with(b"main.")
            || name
                .strip_prefix(&*module)
                .is_some_and(|rest| matches!(rest.first(), Some(b'.' | b'/')))
    };
    let mut starts: Vec<usize> = (0..count)
        .into_par_iter()
        .filter_map(|i| {
            let row = table.checked_add(i * 8)?;
            let about = table.checked_add(number(data, row + 4)?)?;
            let name = data.get(names.checked_add(number(data, about + 4)?)?..)?;
            let name = &name[..name.iter().take(300).position(|b| *b == 0)?];
            is_own(name).then_some(())?;
            Some(first + number(data, row)?..first + number(data, row + 8)?)
        })
        .filter(|code| code.start < code.end && code.end <= data.len())
        .flat_map_iter(|code| targets(data, &sections, code))
        .collect();
    starts.par_sort_unstable();
    starts.dedup();
    let edges = edges(data, base, &sections);
    let mut out = Vec::new();
    for start in starts {
        let next = edges.partition_point(|e| *e <= start);
        let end = edges.get(next).copied().unwrap_or(data.len());
        let text = &data[start..end.min(start + 2000)];
        let text = &text[..text
            .iter()
            .position(|b| !is_text(*b) && !matches!(b, b'\n' | b'\t'))
            .unwrap_or(text.len())];
        if text.len() >= 8 && text.contains(&b' ') {
            out.push(text[0].to_ascii_uppercase());
            out.extend(&text[1..]);
            out.push(0);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn is_text(b: u8) -> bool {
    matches!(b, 0x20..=0x7e)
}

/// The program with a zero between texts that stand side by side.
pub fn apart(data: &[u8]) -> Cow<'_, [u8]> {
    let is_glued = [&b"/rustc/"[..], b"index.crates.io", b"\xff Go buildinf:"]
        .iter()
        .any(|mark| memmem::find(data, mark).is_some());
    let Some((base, sections)) = is_glued.then(|| sections(data)).flatten() else {
        return Cow::Borrowed(data);
    };
    let starts = edges(data, base, &sections);
    let mut out = Vec::with_capacity(data.len() + starts.len());
    let mut last = 0;
    for start in starts {
        out.extend(&data[last..start]);
        out.push(0);
        last = start;
    }
    out.extend(&data[last..]);
    Cow::Owned(out)
}

/// Where a text starts right after another one.
fn edges(data: &[u8], base: u64, sections: &[Section]) -> Vec<usize> {
    let place = |rva: usize| place(sections, rva);
    let is_inside = |at: &usize| *at > 0 && is_text(data[*at - 1]) && is_text(data[*at]);
    const STEP: usize = 1024 * 1024;
    let mut starts: Vec<usize> = Vec::new();
    let mut copied: Vec<usize> = Vec::new();
    for section in sections {
        let bytes = &data[section.at..section.at + section.size];
        let parts: Vec<(Vec<usize>, Vec<usize>)> = (0..bytes.len())
            .into_par_iter()
            .step_by(STEP)
            .map(|from| {
                let to = (from + STEP).min(bytes.len());
                let (mut found, mut loads) = (Vec::new(), Vec::new());
                if section.is_code {
                    // `lea`, which takes an address as a distance from the code.
                    for i in memchr::memchr_iter(0x8d, &bytes[from..to]).map(|i| from + i) {
                        let Some(far) = bytes.get(i + 2..i + 6) else {
                            continue;
                        };
                        if i == 0 || bytes[i - 1] & 0xfb != 0x48 || bytes[i + 1] & 0xc7 != 5 {
                            continue;
                        }
                        let far = i32::from_le_bytes(far.try_into().expect("four bytes"));
                        let next = (section.rva + i + 6) as i64;
                        let target = usize::try_from(next + i64::from(far)).ok();
                        found.extend(target.and_then(place).filter(is_inside));
                    }
                    // `movups`, which copies 16 letters at once.
                    for i in memmem::find_iter(&bytes[from..to], b"\x0f\x10") {
                        if bytes.get(from + i + 2).is_none_or(|b| b & 0xc7 != 5) {
                            continue;
                        }
                        let Some(far) = bytes.get(from + i + 3..from + i + 7) else {
                            continue;
                        };
                        let far = i32::from_le_bytes(far.try_into().expect("four bytes"));
                        let next = (section.rva + from + i + 7) as i64;
                        let target = usize::try_from(next + i64::from(far)).ok();
                        loads.extend(target.and_then(place));
                    }
                } else {
                    // Lists of texts hold whole addresses.
                    for value in bytes[from..to].as_chunks::<8>().0 {
                        let value = u64::from_le_bytes(*value);
                        let target = value.checked_sub(base).and_then(|v| v.try_into().ok());
                        found.extend(target.and_then(place).filter(is_inside));
                    }
                }
                (found, loads)
            })
            .collect();
        for (found, loads) in parts {
            starts.extend(found);
            copied.extend(loads);
        }
    }
    // A long text is copied in several steps. Only the first is a start, and it
    // looks like one: a capital letter right after the last word.
    copied.par_sort_unstable();
    let is_first = |at: &usize| {
        at.checked_sub(16)
            .is_none_or(|before| copied.binary_search(&before).is_err())
    };
    let begins = |at: &usize| {
        is_inside(at)
            && data[*at].is_ascii_uppercase()
            && !matches!(
                data[*at - 1],
                b' ' | b'-' | b'(' | b'"' | b'\'' | b'`' | b'/'
            )
    };
    starts.extend(copied.iter().filter(|at| is_first(at) && begins(at)));
    starts.par_sort_unstable();
    starts.dedup();
    starts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfiles::Pe;

    #[test]
    fn texts_side_by_side_are_told_apart() {
        // lea rdx, [rip + 9]: the text that starts at byte 16.
        let mut code = b"\x48\x8d\x15\x09\0\0\0Water it".to_vec();
        code.push(b'.');
        assert_eq!(code.len(), 16);
        code.extend(b"Plant a tree\0/rustc/");
        let text = Pe {
            text: &code,
            ..Pe::default()
        };
        let data = text.build();
        let out = apart(&data);
        assert_eq!(out.len(), data.len() + 1);
        assert!(memmem::find(&out, b"Water it.\0Plant a tree\0").is_some());
        // The same with a copy of 16 letters, and its second step in `Tree`.
        let mut copy = b"\x0f\x10\x05\x0f\0\0\0\x0f\x10\x05\x18\0\0\0".to_vec();
        copy.extend(b"Water itPlant a big old Tree\0/rustc/");
        let text = Pe {
            text: &copy,
            ..Pe::default()
        };
        let out = apart(&text.build()).into_owned();
        assert!(memmem::find(&out, b"Water it\0Plant a big old Tree\0").is_some());
        // Go glues its texts as well.
        code.truncate(28);
        code.extend(b"\0\xff Go buildinf:");
        let text = Pe {
            text: &code,
            ..Pe::default()
        };
        let out = apart(&text.build()).into_owned();
        assert!(memmem::find(&out, b"Water it.\0Plant a tree\0").is_some());
        // Programs in other languages stay as they are.
        code.truncate(28);
        let text = Pe {
            text: &code,
            ..Pe::default()
        };
        assert!(matches!(apart(&text.build()), Cow::Borrowed(_)));
        // Damaged files never crash.
        for end in 0..data.len() {
            let _ = apart(&data[..end]);
        }
        for i in 0..data.len() {
            let mut damaged = data.clone();
            damaged[i] ^= 0xff;
            let _ = apart(&damaged);
        }
    }

    #[test]
    fn a_go_program_shows_which_texts_are_its_own() {
        // Two functions. Each takes the address of one text, 14 and 27 bytes in.
        let mut code = b"\x48\x8d\x05\x07\0\0\0\x48\x8d\x05\x0e\0\0\0".to_vec();
        code.extend(b"water the treebad lock state\0\nmod\texample.com/garden\tv1\t\n\0");
        let mut list = b"\xf1\xff\xff\xff\0\0\x01\x08".to_vec();
        let names = b"example.com/garden/tree.Water\0runtime.lock\0";
        // Counts and places: 2 functions, names after 72 bytes, then the table.
        let table = 72 + names.len() as u64;
        for value in [2, 1, 0, 72, 0, 0, 0, table] {
            list.extend(value.to_le_bytes());
        }
        list.extend(names);
        for value in [0u32, 20, 7, 28, 14] {
            list.extend(value.to_le_bytes());
        }
        for value in [0u32, 0, 7, 30] {
            list.extend(value.to_le_bytes());
        }
        code.extend(list);
        let data = Pe {
            text: &code,
            ..Pe::default()
        }
        .build();
        assert_eq!(own_go_texts(&data).unwrap(), b"Water the tree\0");
        // Damaged files never crash.
        for end in 0..data.len() {
            let _ = own_go_texts(&data[..end]);
        }
        for i in 0..data.len() {
            for flip in [0xff, 0x80, 1] {
                let mut damaged = data.clone();
                damaged[i] ^= flip;
                let _ = own_go_texts(&damaged);
            }
        }
    }
}
