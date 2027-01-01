//! Opens Windows programs that were made smaller with UPX, without running them.
//!
//! UPX keeps a checksum of the program before and after packing. Basira only
//! believes what it unpacked when both fit, so it never guesses.

use std::io::Read;

/// Largest program to unpack.
pub(crate) const MOST: usize = 256 * 1024 * 1024;

fn long(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

pub(crate) fn number(data: &[u8], at: usize) -> Option<usize> {
    long(data, at).map(|n| n as usize)
}

pub(crate) fn word(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]) as usize)
}

/// The checksum that UPX uses (Adler-32).
fn checksum(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for part in data.chunks(5552) {
        for byte in part {
            a += u32::from(*byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

/// Where the parts of a Windows program's header are.
pub(crate) struct Header {
    /// The first byte of `PE\0\0`.
    pub start: usize,
    /// The list of places, such as the one of the borrowed functions.
    pub places: usize,
    pub sections: usize,
    pub count: usize,
    pub is_64: bool,
}

pub(crate) struct Section {
    pub address: usize,
    pub size: usize,
    pub file_size: usize,
    pub file_offset: usize,
}

impl Header {
    pub fn read(data: &[u8], start: usize) -> Option<Self> {
        if data.get(start..start.checked_add(4)?)? != b"PE\0\0" {
            return None;
        }
        let is_64 = match word(data, start + 24)? {
            0x20b => true,
            0x10b => false,
            _ => return None,
        };
        let count = word(data, start + 6)?;
        let sections = start + 24 + word(data, start + 20)?;
        let places = start + 24 + if is_64 { 112 } else { 96 };
        // All 16 places must be there.
        let fits = sections >= places + 128 && (1..=96).contains(&count);
        let all = data.len() >= sections + count * 40;
        (fits && all).then_some(Self {
            start,
            places,
            sections,
            count,
            is_64,
        })
    }

    pub fn section(&self, data: &[u8], index: usize) -> Option<Section> {
        let at = self.sections + index * 40;
        Some(Section {
            size: number(data, at + 8)?,
            address: number(data, at + 12)?,
            file_size: number(data, at + 16)?,
            file_offset: number(data, at + 20)?,
        })
    }
}

/// Where the program wants to be in memory.
pub(crate) fn base(data: &[u8], header: &Header) -> Option<u64> {
    let at = header.start + 24;
    match header.is_64 {
        true => Some(number(data, at + 24)? as u64 | (number(data, at + 28)? as u64) << 32),
        false => Some(number(data, at + 28)? as u64),
    }
}

/// Gives the program as it was before UPX packed it. The code itself can still
/// have UPX's changed jumps, so this is for reading, not for running.
pub fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    if !data.starts_with(b"MZ") {
        return None;
    }
    let outer = Header::read(data, number(data, 60)?)?;
    let first = outer.section(data, 0)?;
    let second = outer.section(data, 1)?;
    // UPX writes its own header at the start of the second section, or just before.
    let from = second.file_offset.checked_sub(64)?;
    let area = data.get(from..data.len().min(from.checked_add(4096)?))?;
    let marks = memchr::memmem::find_iter(area, b"UPX!");
    let inside = marks.take(8).find_map(|at| inflate(data, from + at))?;
    rebuild(data, &outer, &first, &inside)
}

/// Unpacks what follows the header at `at`, if its checksums fit.
fn inflate(data: &[u8], at: usize) -> Option<Vec<u8>> {
    let method = *data.get(at + 6)?;
    let (after, before) = (long(data, at + 8)?, long(data, at + 12)?);
    let (size, packed_size) = (number(data, at + 16)?, number(data, at + 20)?);
    let packed = data.get(at + 32..(at + 32).checked_add(packed_size)?)?;
    if !(512..=MOST).contains(&size) || checksum(packed) != before {
        return None;
    }
    let out = match method {
        2 | 5 | 8 => nrv(packed, size, method)?,
        14 => lzma(packed, size)?,
        _ => return None,
    };
    (out.len() == size && checksum(&out) == after).then_some(out)
}

fn lzma(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    let (first, second) = (u32::from(*packed.first()?), u32::from(*packed.get(1)?));
    let (pb, lp, lc) = (first & 7, second >> 4, second & 15);
    if lc > 8 || lp > 4 || pb > 4 {
        return None;
    }
    let stream = &packed[2..];
    let reader =
        lzma_rust2::LzmaReader::new(stream, size as u64, lc, lp, pb, size as u32, None).ok()?;
    let mut out = Vec::new();
    reader.take(size as u64).read_to_end(&mut out).ok()?;
    Some(out)
}

/// Single bits, taken from 32 at a time, between whole bytes.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    buffer: u32,
    left: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        if self.left == 0 {
            self.buffer = long(self.data, self.at)?;
            self.at += 4;
            self.left = 32;
        }
        self.left -= 1;
        Some(self.buffer >> self.left & 1)
    }

    fn byte(&mut self) -> Option<u8> {
        self.at += 1;
        self.data.get(self.at - 1).copied()
    }

    /// Adds the next bit at the end of a number.
    fn more(&mut self, number: u32) -> Option<u32> {
        number.checked_mul(2)?.checked_add(self.bit()?)
    }

    /// A number whose end is marked by a bit after each of its bits.
    fn long_number(&mut self) -> Option<u32> {
        let mut number = 1;
        loop {
            number = self.more(number)?;
            if self.bit()? == 1 {
                return Some(number);
            }
        }
    }
}

/// The three NRV ways of packing: 2 is NRV2B, 5 is NRV2D, 8 is NRV2E. Each gives
/// single bytes, and orders to repeat `length` bytes from `distance` bytes back.
fn nrv(packed: &[u8], size: usize, method: u8) -> Option<Vec<u8>> {
    let mut bits = Bits {
        data: packed,
        at: 0,
        buffer: 0,
        left: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut last = 1u32;
    loop {
        while bits.bit()? == 1 {
            out.push(bits.byte()?);
            if out.len() > size {
                return None;
            }
        }
        let start = if method == 2 {
            bits.long_number()?
        } else {
            let mut number = 1u32;
            loop {
                number = bits.more(number)?;
                if bits.bit()? == 1 {
                    break number;
                }
                number = bits.more(number.checked_sub(1)?)?;
            }
        };
        let mut length;
        if start == 2 {
            length = bits.bit()?;
        } else {
            let high = start.checked_sub(3)?.checked_mul(256);
            // Too large a number is how the end is written.
            let number = high?.checked_add(u32::from(bits.byte()?))?;
            if number == u32::MAX {
                break;
            }
            if method == 2 {
                length = bits.bit()?;
                last = number + 1;
            } else {
                length = !number & 1;
                last = (number >> 1) + 1;
            }
        }
        length = if method == 8 {
            if length == 1 {
                1 + bits.bit()?
            } else if bits.bit()? == 1 {
                3 + bits.bit()?
            } else {
                bits.long_number()?.checked_add(3)?
            }
        } else {
            match bits.more(length)? {
                0 => bits.long_number()?.checked_add(2)?,
                short => short,
            }
        };
        let far = if method == 2 { 0xd00 } else { 0x500 };
        let length = length as usize + 1 + usize::from(last > far);
        let from = out.len().checked_sub(last as usize)?;
        if out.len() + length > size {
            return None;
        }
        // The two places can overlap, so one byte after the other.
        for at in from..from + length {
            out.push(out[at]);
        }
    }
    Some(out)
}

/// Puts the unpacked parts back behind their own header, as in a normal program.
fn rebuild(data: &[u8], outer: &Header, first: &Section, inside: &[u8]) -> Option<Vec<u8>> {
    let base = first.address;
    let inner = Header::read(inside, number(inside, inside.len().checked_sub(4)?)?)?;
    let headers = inner.sections + inner.count * 40;

    let mut parts: Vec<(Vec<u8>, usize, Vec<u8>)> = Vec::new();
    for index in 0..inner.count {
        let section = inner.section(inside, index)?;
        let at = inner.sections + index * 40;
        let start = section.address.checked_sub(base)?.min(inside.len());
        let size = section.file_size.min(inside.len() - start);
        let bytes = inside[start..start + size].to_vec();
        parts.push((inside[at..at + 40].to_vec(), section.address, bytes));
    }

    // Icons, windows and the like stay outside, in UPX's own last section. Its
    // list also knows the places of those that were packed.
    let resources = (outer.count >= 3)
        .then(|| outer.section(data, outer.count - 1))
        .flatten();
    let borrowed = resources.as_ref().and_then(|last| {
        // The names of the libraries stand in the packed program's own list.
        let list = number(data, outer.places + 8)?.checked_sub(last.address)?;
        let names = data.get(last.file_offset.checked_add(list)?..)?;
        imports(inside, headers, names)
    });
    let mut free = 0;
    if let Some(last) = &resources {
        let end = last
            .file_offset
            .checked_add(last.file_size)?
            .min(data.len());
        let bytes = data.get(last.file_offset..end)?.to_vec();
        let at = outer.sections + (outer.count - 1) * 40;
        parts.push((data[at..at + 40].to_vec(), last.address, bytes));
        free = last.address.checked_add(last.size.max(last.file_size))?;
    }
    let free = free.checked_next_multiple_of(0x1000)?;
    let mut table = (0, 0);
    if let Some(list) = borrowed.filter(|_| free > 0) {
        let bytes = write_imports(&list, free, inner.is_64)?;
        table = (free, bytes.len());
        let mut row = vec![0; 40];
        row[..7].copy_from_slice(b".idata\0");
        row[8..12].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        row[12..16].copy_from_slice(&(free as u32).to_le_bytes());
        row[36..40].copy_from_slice(&0x4000_0040u32.to_le_bytes());
        parts.push((row, free, bytes));
    }

    // The header, moved to byte 64, with the new list of sections after it.
    let mut out = vec![0u8; 64];
    out[..2].copy_from_slice(b"MZ");
    out[60] = 64;
    out.extend_from_slice(&inside[inner.start..inner.sections]);
    let moved = |at: usize| at - inner.start + 64;
    let put = |out: &mut Vec<u8>, at: usize, value: usize| {
        out[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
    };
    out[70..72].copy_from_slice(&(parts.len() as u16).to_le_bytes());
    put(&mut out, moved(inner.places) + 8, table.0);
    put(&mut out, moved(inner.places) + 12, table.1);
    let outer_resources = (
        long(data, outer.places + 16)?,
        long(data, outer.places + 20)?,
    );
    put(
        &mut out,
        moved(inner.places) + 16,
        outer_resources.0 as usize,
    );
    put(
        &mut out,
        moved(inner.places) + 20,
        outer_resources.1 as usize,
    );
    // The signature is of the packed file.
    put(&mut out, moved(inner.places) + 32, 0);
    put(&mut out, moved(inner.places) + 36, 0);
    let mut offset = (out.len() + parts.len() * 40).next_multiple_of(512);
    for (row, _, bytes) in &mut parts {
        row[16..20].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        row[20..24].copy_from_slice(&(offset as u32).to_le_bytes());
        out.extend_from_slice(row);
        offset = (offset + bytes.len()).next_multiple_of(512);
    }
    for (_, _, bytes) in &parts {
        out.resize(out.len().next_multiple_of(512), 0);
        out.extend_from_slice(bytes);
    }
    Some(out)
}

pub(crate) type Borrowed = Vec<(String, Vec<Result<String, u16>>)>;

pub(crate) fn name(data: &[u8], at: usize) -> Option<String> {
    let text = data.get(at..)?;
    let end = memchr::memchr(0, &text[..text.len().min(1024)])?;
    let text = std::str::from_utf8(&text[..end]).ok()?;
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic())).then(|| text.to_owned())
}

/// The borrowed functions, which UPX keeps in its own short list.
fn imports(inside: &[u8], headers: usize, outside: &[u8]) -> Option<Borrowed> {
    let mut at = number(inside, headers)?;
    let mut list = Vec::new();
    while number(inside, at)? != 0 {
        let library = name(outside, number(inside, at)?)?;
        let mut functions = Vec::new();
        at += 8;
        loop {
            match *inside.get(at)? {
                0 => break,
                1 => {
                    let function = name(inside, at + 1)?;
                    at += function.len() + 2;
                    functions.push(Ok(function));
                }
                0xff => {
                    functions.push(Err(word(inside, at + 1)? as u16));
                    at += 3;
                }
                // Points into the list of the packed program instead.
                _ => at += 5,
            }
        }
        at += 1;
        list.push((library, functions));
        if list.len() > 5000 {
            return None;
        }
    }
    Some(list)
}

/// Writes them down the way every Windows program does.
pub(crate) fn write_imports(list: &Borrowed, address: usize, is_64: bool) -> Option<Vec<u8>> {
    let step = if is_64 { 8 } else { 4 };
    let mut out = vec![0u8; (list.len() + 1) * 20];
    for (index, (library, functions)) in list.iter().enumerate() {
        let mut pointers = Vec::new();
        for function in functions {
            pointers.push(match function {
                Ok(function) => {
                    let place = address + out.len();
                    out.extend_from_slice(&[0, 0]);
                    out.extend_from_slice(function.as_bytes());
                    out.push(0);
                    place as u64
                }
                Err(number) => u64::from(*number) | 1 << (step * 8 - 1),
            });
        }
        pointers.push(0);
        let library_at = address + out.len();
        out.extend_from_slice(library.as_bytes());
        out.push(0);
        out.resize(out.len().next_multiple_of(8), 0);
        let table = address + out.len();
        for pointer in pointers {
            out.extend_from_slice(&pointer.to_le_bytes()[..step]);
        }
        for (field, value) in [(0, table), (12, library_at), (16, table)] {
            let value = u32::try_from(value).ok()?;
            let row = index * 20 + field;
            out[row..row + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{Report, StringKind};
    use crate::testfiles::Pe;
    use crate::{Options, analyze_bytes, structure};

    /// Made by the real UPX 5.3.1 from `plain()`, once with each of its ways.
    const PACKED: [(&str, &[u8]); 4] = [
        ("nrv2b", include_bytes!("../tests/upx/nrv2b.bin")),
        ("nrv2d", include_bytes!("../tests/upx/nrv2d.bin")),
        ("nrv2e", include_bytes!("../tests/upx/nrv2e.bin")),
        ("lzma", include_bytes!("../tests/upx/lzma.bin")),
    ];

    fn plain() -> Vec<u8> {
        let mut text = Vec::new();
        for i in 0..900 {
            let line = format!(
                "Pocket Garden plants tree {} in row {}\0",
                i * 7919 % 1000,
                i % 13
            );
            text.extend_from_slice(line.as_bytes());
        }
        let kernel: &[&str] = &[
            "ExitProcess",
            "GetProcAddress",
            "LoadLibraryA",
            "VirtualProtect",
        ];
        let pe = Pe {
            imports: &[
                ("KERNEL32.dll", kernel),
                ("WS2_32.dll", &["connect", "send"]),
            ],
            text: &text,
            ..Pe::default()
        };
        pe.build()
    }

    fn report(data: &[u8]) -> Report {
        analyze_bytes("garden.exe", data, &Options::default())
    }

    #[test]
    fn gives_back_what_upx_packed() {
        let before = structure::parse(&plain()).unwrap();
        for (way, packed) in PACKED {
            let opened = unpack(packed).unwrap_or_else(|| panic!("{way} did not open"));
            let after = structure::parse(&opened).unwrap();
            assert_eq!(after.sections[0].name, ".text", "{way}");
            let bytes = |data: &[u8], s: &crate::report::Section| {
                data[s.file_offset as usize..][..s.file_size as usize].to_vec()
            };
            let (old, new) = (&before.sections[0], &after.sections[0]);
            assert!(bytes(&plain(), old) == bytes(&opened, new), "{way}");
            // UPX itself writes this one library in capitals.
            let names: Vec<String> = after.libraries.iter().map(|l| l.to_lowercase()).collect();
            assert_eq!(names, ["kernel32.dll", "ws2_32.dll"], "{way}");
            let groups =
                |s: &crate::report::Structure| format!("{:?}", s.imports.groups).to_lowercase();
            assert_eq!(groups(&before), groups(&after), "{way}");
        }
    }

    #[test]
    fn the_report_shows_the_real_texts_and_no_points_for_packing() {
        for (way, packed) in PACKED {
            let report = report(packed);
            assert_eq!(report.identity.opened.as_deref(), Some("UPX"), "{way}");
            let texts = &report.strings.items;
            assert!(
                texts
                    .iter()
                    .any(|t| t.text == "Pocket Garden plants tree 919 in row 1")
            );
            let ids: Vec<&str> = report.score.reasons.iter().map(|r| &*r.id).collect();
            for id in ["packed_code", "packer_name", "writable_code", "few_imports"] {
                assert!(!ids.contains(&id), "{way}: {ids:?}");
            }
            assert!(
                report
                    .notes
                    .iter()
                    .any(|n| n.contains("made smaller with UPX"))
            );
            assert!(texts.iter().all(|t| t.kind != StringKind::Command));
        }
        assert_eq!(report(&plain()).identity.opened, None);
    }

    #[test]
    fn one_changed_byte_is_noticed() {
        for (way, packed) in PACKED {
            let good = unpack(packed).unwrap();
            // Every byte of the packed part is covered by UPX's checksum.
            for at in (0x400..packed.len() - 0x200).step_by(7) {
                let mut bad = packed.to_vec();
                bad[at] ^= 0x20;
                if let Some(opened) = unpack(&bad) {
                    let same = |d: &[u8]| structure::parse(d).unwrap().sections[0].entropy;
                    assert_eq!(same(&opened), same(&good), "{way} at {at}");
                }
            }
            // Cut off anywhere, it must not crash.
            for end in (0..packed.len()).step_by(31) {
                let _ = unpack(&packed[..end]);
            }
        }
    }

    #[test]
    fn a_header_that_lies_is_refused() {
        for (_, packed) in PACKED {
            let at = memchr::memmem::find(packed, b"UPX!").unwrap();
            for field in [6, 8, 12, 16, 20] {
                for value in [0u8, 1, 0x7f, 0xff] {
                    let mut bad = packed.to_vec();
                    let place = &mut bad[at + field..at + field + 4];
                    let before = place.to_vec();
                    place.fill(value);
                    assert!(before == vec![value; 4] || unpack(&bad).is_none());
                }
            }
        }
    }

    #[test]
    fn checksum_is_the_known_one() {
        assert_eq!(checksum(b"Wikipedia"), 0x11e6_0398);
    }
}
