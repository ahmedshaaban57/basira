//! Tells the texts of a Rust program apart. Rust keeps them side by side without
//! a mark between them: `Finds duplicate filesFinds empty folders`. Its code
//! points at the start of each one, and that shows where the last one ends.

use memchr::memmem;
use rayon::prelude::*;
use std::borrow::Cow;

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

/// The program with a zero between texts that stand side by side.
pub fn apart(data: &[u8]) -> Cow<'_, [u8]> {
    let is_rust = [&b"/rustc/"[..], b"index.crates.io"]
        .iter()
        .any(|mark| memmem::find(data, mark).is_some());
    let Some((base, sections)) = is_rust.then(|| sections(data)).flatten() else {
        return Cow::Borrowed(data);
    };
    let place = |rva: usize| {
        let hit = |s: &&Section| rva.checked_sub(s.rva).is_some_and(|o| o < s.size);
        sections.iter().find(hit).map(|s| s.at + (rva - s.rva))
    };
    let is_text = |b: u8| matches!(b, 0x20..=0x7e);
    let is_inside = |at: &usize| *at > 0 && is_text(data[*at - 1]) && is_text(data[*at]);
    const STEP: usize = 1024 * 1024;
    let mut starts: Vec<usize> = Vec::new();
    for section in &sections {
        let bytes = &data[section.at..section.at + section.size];
        let parts: Vec<Vec<usize>> = (0..bytes.len())
            .into_par_iter()
            .step_by(STEP)
            .map(|from| {
                let to = (from + STEP).min(bytes.len());
                let mut found = Vec::new();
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
                } else {
                    // Lists of texts hold whole addresses.
                    for value in bytes[from..to].as_chunks::<8>().0 {
                        let value = u64::from_le_bytes(*value);
                        let target = value.checked_sub(base).and_then(|v| v.try_into().ok());
                        found.extend(target.and_then(place).filter(is_inside));
                    }
                }
                found
            })
            .collect();
        starts.extend(parts.into_iter().flatten());
    }
    starts.par_sort_unstable();
    starts.dedup();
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
}
