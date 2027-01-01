//! Opens Windows programs that were made smaller with Petite, without running
//! them.
//!
//! A program packed with Petite starts with a short piece of code. It unpacks a
//! second piece, which holds the list of the packed parts, the places of the
//! borrowed functions, and where the program really begins. Basira reads those
//! places out of the two pieces. Each part must end exactly where the list says,
//! as Petite itself checks it, else nothing is believed.

use crate::upx::{Borrowed, Header, MOST, name, number, word, write_imports};

/// Petite's way of packing: single bytes, and orders to repeat earlier ones.
fn inflate(data: &[u8], start: usize, size: usize) -> Option<Vec<u8>> {
    struct Bits<'a> {
        data: &'a [u8],
        at: usize,
        buffer: u32,
    }
    impl Bits<'_> {
        fn bit(&mut self) -> Option<u32> {
            let top = self.buffer >> 31;
            self.buffer <<= 1;
            if self.buffer != 0 {
                return Some(top);
            }
            let next = number(self.data, self.at)? as u32;
            self.at += 4;
            self.buffer = next << 1 | 1;
            Some(next >> 31)
        }
        /// A number from 2 up, with a bit after each digit that says "go on".
        fn count(&mut self) -> Option<u32> {
            let mut value = 1u32;
            loop {
                value = value.checked_mul(2)? | self.bit()?;
                if self.bit()? == 0 {
                    return Some(value);
                }
            }
        }
    }
    let (digits, near, far) = match size >= 0x10000 {
        true => (8, 0x500, 0x7d00),
        false => (5, 0x3a0, 0x3fa0),
    };
    let mut bits = Bits {
        data,
        at: start,
        buffer: 0,
    };
    let mut out = Vec::with_capacity(size);
    let mut distance = 1usize;
    // The first is always a single byte.
    let mut single = true;
    while out.len() < size {
        if single {
            let left = size - out.len();
            out.push(data.get(bits.at)? ^ left as u8);
            bits.at += 1;
            if out.len() == size {
                break;
            }
        }
        single = bits.bit()? == 0;
        if single {
            continue;
        }
        let mut extra = 0;
        if let Some(mut value) = bits.count()?.checked_sub(3) {
            for _ in 0..digits {
                value = value.checked_mul(2)? | bits.bit()?;
            }
            distance = value as usize + 1;
            extra = 1 + usize::from(distance > near) + usize::from(distance > far);
        }
        let mut length = (bits.bit()? * 2 + bits.bit()?) as usize;
        if length == 0 {
            length = bits.count()? as usize + 2;
        }
        length += extra;
        let from = out.len().checked_sub(distance)?;
        if length > size - out.len() {
            return None;
        }
        for index in from..from + length {
            out.push(out[index]);
        }
    }
    Some(out)
}

/// The number that stands between `before` and `after` in a piece of code.
fn between(code: &[u8], before: &[u8], after: &[u8]) -> Option<usize> {
    memchr::memmem::find_iter(code, before)
        .map(|at| at + before.len())
        .find(|at| code.get(at + 4..).is_some_and(|c| c.starts_with(after)))
        .and_then(|at| number(code, at))
}

fn put(image: &mut [u8], at: usize, bytes: &[u8]) -> Option<()> {
    image
        .get_mut(at..at.checked_add(bytes.len())?)?
        .copy_from_slice(bytes);
    Some(())
}

/// Packing also makes the targets of jumps absolute, which packs better.
fn restore_jumps(code: &mut [u8]) {
    let Some(end) = code.len().checked_sub(6) else {
        return;
    };
    let mut at = 0;
    while at < end {
        let skip = match code[at..at + 3] {
            [0xe8 | 0xe9, 1, _] => 1,
            [0x0f, 0x80..=0x8f, 1] => 2,
            _ => {
                at += 1;
                continue;
            }
        };
        at += skip;
        let Some(place) = code.get_mut(at..at + 4) else {
            return;
        };
        let target = u32::from_be_bytes([0, place[1], place[2], place[3]]);
        at += 4;
        place.copy_from_slice(&target.wrapping_sub(at as u32).to_le_bytes());
    }
}

struct Part {
    address: usize,
    size: usize,
    /// What may be done with it in memory, in Windows' own numbers.
    rights: u8,
}

/// Gives the program as it was before Petite packed it, for reading.
pub fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    if !data.starts_with(b"MZ") {
        return None;
    }
    let outer = Header::read(data, number(data, 60)?)?;
    let sections: Vec<_> = (0..outer.count)
        .map(|i| outer.section(data, i))
        .collect::<Option<_>>()?;
    let own = (0..outer.count).find(|i| {
        let at = outer.sections + i * 40;
        data[at..at + 8] == *b"petite\0\0" || data[at..at + 8] == *b".petite\0"
    })?;
    // Petite's own borrowed functions, which the other names are counted from.
    let table = number(data, outer.places + 96)?;
    if table < sections[own].address {
        return None;
    }

    // The program as Windows would put it into memory.
    let size = number(data, outer.start + 80)?;
    // A tiny file that claims to be huge is a trap.
    let most = MOST.min(data.len().saturating_mul(100));
    if !(0x1000..=most).contains(&size) {
        return None;
    }
    let mut packed = vec![0u8; size];
    let head = outer.sections + outer.count * 40;
    put(&mut packed, 0, &data[..head])?;
    for s in &sections {
        let start = s.file_offset.min(data.len());
        let end = (start + s.file_size).min(data.len());
        let room = size.checked_sub(s.address)?;
        put(&mut packed, s.address, &data[start..end.min(start + room)])?;
    }

    // The first piece says where the second one is and how long it gets.
    let entry = number(data, outer.start + 40)?;
    let first = packed.get(entry..(entry + 160).min(size))?;
    let (length, from) = if outer.is_64 {
        let from = between(first, b"\x48\x8d\xb5", b"\x48\x8b\xf8")?;
        (between(first, b"\x49\xc7\xc2", b"\x48\x8d\xb5")?, from)
    } else {
        let from = between(first, b"\x8d\xb5", b"\x8b\xf8")?;
        (between(first, b"\xbb", b"\x8d\xb5")?, from)
    };
    if !(64..0x10000).contains(&length) {
        return None;
    }
    let second = inflate(&packed, from, length)?;
    let list = between(
        &second,
        b"\xba",
        if outer.is_64 {
            b"\x48\x03"
        } else {
            b"\x03\x54"
        },
    )?;
    let real_entry = between(&second, b"\xb0\xe9\xaa\xb8", b"\xab")?;
    let real_entry = (entry as u32 + 5).wrapping_add(real_entry as u32) as usize;

    let mut image = packed.clone();
    let mut parts = Vec::new();
    let mut total = 0;
    let mut at = list;
    while number(&second, at)? != 0 {
        let field = |index: usize| number(&second, at + index * 4);
        let (from, size, address, room) = (field(0)?, field(1)?, field(2)?, field(3)?);
        let (has_jumps, room) = (room & 1 == 1, room >> 1);
        if parts.len() >= 96 || size > room || address.checked_add(room)? > image.len() {
            return None;
        }
        total += room;
        if total > image.len() {
            return None;
        }
        if size > 0 {
            let mut bytes = inflate(&packed, from, size)?;
            if has_jumps {
                restore_jumps(&mut bytes);
            }
            put(&mut image, address, &bytes)?;
        }
        image[address + size..address + room].fill(0);
        parts.push(Part {
            address,
            size: room,
            rights: *second.get(at + 20)?,
        });
        at += 21;
    }
    if parts.is_empty() || parts.iter().all(|p| !contains(p, real_entry)) {
        return None;
    }
    let borrowed = between(&second, b"\x8d\xb5", b"\x83\x3e")
        .and_then(|list| imports(&image, list, table, outer.is_64));
    if let Some(list) = between(
        &second,
        b"\x8d\x8d",
        if outer.is_64 {
            b"\x48\x8b"
        } else {
            b"\x8b\xf9"
        },
    ) {
        relocate(&mut image, list, &outer);
    }
    parts.sort_by_key(|p| p.address);
    write(data, &outer, &image, &parts, borrowed, real_entry)
}

fn contains(part: &Part, address: usize) -> bool {
    (part.address..part.address + part.size).contains(&address)
}

/// Pairs of places: the functions borrowed from a library, and its name, which
/// is counted from `table`.
fn imports(image: &[u8], mut at: usize, table: usize, is_64: bool) -> Option<Borrowed> {
    let mut list = Borrowed::new();
    while number(image, at)? != 0 {
        let mut place = number(image, at)?;
        let library = name(image, table.checked_add(number(image, at + 4)?)?)?;
        let mut functions = Vec::new();
        loop {
            let low = number(image, place)?;
            let (top, step) = match is_64 {
                true => (number(image, place + 4)?, 8),
                false => (low, 4),
            };
            if low == 0 && top == 0 {
                break;
            }
            functions.push(match top >> 31 {
                1 => Err(word(image, place)? as u16),
                _ => Ok(name(image, low)?),
            });
            place += step;
            if functions.len() > 20_000 {
                return None;
            }
        }
        list.push((library, functions));
        at += 8;
        if list.len() > 5000 {
            return None;
        }
    }
    Some(list)
}

/// Puts the real addresses back. The list holds the steps from one to the next.
fn relocate(image: &mut [u8], mut at: usize, outer: &Header) -> Option<()> {
    let base = crate::upx::base(image, outer)?;
    let mut place = 0usize;
    loop {
        let step = number(image, at)?;
        if step == 0 {
            return Some(());
        }
        let (step, length) = match step & 0xff {
            0 => (step >> 8, 4),
            step => (step, 1),
        };
        at += length;
        place = place.checked_add(step)?;
        if outer.is_64 {
            let bytes: [u8; 8] = image.get(place..place + 8)?.try_into().ok()?;
            let value = u64::from_be_bytes(bytes).wrapping_add(base);
            put(image, place, &value.to_le_bytes())?;
        } else {
            let bytes: [u8; 4] = image.get(place..place + 4)?.try_into().ok()?;
            let value = u32::from_be_bytes(bytes).wrapping_add(base as u32);
            put(image, place, &value.to_le_bytes())?;
        }
    }
}

/// Writes a normal program: the packed parts as sections of their own, and the
/// other sections as they were.
fn write(
    data: &[u8],
    outer: &Header,
    image: &[u8],
    parts: &[Part],
    borrowed: Option<Borrowed>,
    entry: usize,
) -> Option<Vec<u8>> {
    let mut rows: Vec<([u8; 8], usize, Vec<u8>, u32)> = Vec::new();
    for part in parts {
        let (title, flags) = match part.rights {
            0x10..=0x80 => (*b".text\0\0\0", 0x6000_0020),
            4 | 8 => (*b".data\0\0\0", 0xc000_0040),
            _ => (*b".rdata\0\0", 0x4000_0040),
        };
        let bytes = image.get(part.address..part.address + part.size)?;
        let end = bytes.iter().rposition(|b| *b != 0).map_or(0, |at| at + 1);
        rows.push((title, part.address, bytes[..end].to_vec(), flags));
    }
    for index in 0..outer.count {
        let section = outer.section(data, index)?;
        let at = outer.sections + index * 40;
        // The section that held the packed parts is theirs now. Another one can
        // have a part at its end.
        if parts.iter().any(|p| contains(p, section.address)) {
            continue;
        }
        let next = parts.iter().map(|p| p.address);
        let next = next.filter(|a| *a > section.address).min();
        let end = (section.address + section.size.max(section.file_size))
            .min(image.len())
            .min(next.unwrap_or(image.len()));
        let bytes = image.get(section.address..end)?.to_vec();
        let flags = number(data, at + 36)? as u32;
        rows.push((
            data[at..at + 8].try_into().ok()?,
            section.address,
            bytes,
            flags,
        ));
    }
    let mut table = (0, 0);
    if let Some(list) = borrowed {
        let free = image.len().checked_next_multiple_of(0x1000)?;
        let bytes = write_imports(&list, free, outer.is_64)?;
        table = (free, bytes.len());
        rows.push((*b".idata\0\0", free, bytes, 0x4000_0040));
    }
    rows.sort_by_key(|r| r.1);

    let mut out = vec![0u8; 64];
    out[..2].copy_from_slice(b"MZ");
    out[60] = 64;
    out.extend_from_slice(&data[outer.start..outer.sections]);
    out[70..72].copy_from_slice(&(rows.len() as u16).to_le_bytes());
    let long = |value: usize| (value as u32).to_le_bytes();
    put(&mut out, 64 + 40, &long(entry))?;
    let places = outer.places - outer.start + 64;
    put(&mut out, places + 8, &long(table.0))?;
    put(&mut out, places + 12, &long(table.1))?;
    // The signature is of the packed file, and Petite's lists of borrowed
    // functions and of addresses are its own.
    for index in [4, 5, 12] {
        put(&mut out, places + index * 8, &[0; 8])?;
    }
    let mut offset = (out.len() + rows.len() * 40).next_multiple_of(512);
    for (title, address, bytes, flags) in &rows {
        let mut row = [0u8; 40];
        row[..8].copy_from_slice(title);
        for (place, value) in [
            (8, bytes.len()),
            (12, *address),
            (16, bytes.len()),
            (20, offset),
            (36, *flags as usize),
        ] {
            row[place..place + 4].copy_from_slice(&long(value));
        }
        out.extend_from_slice(&row);
        offset = (offset + bytes.len()).next_multiple_of(512);
    }
    for (_, _, bytes, _) in &rows {
        out.resize(out.len().next_multiple_of(512), 0);
        out.extend_from_slice(bytes);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, analyze_bytes};

    /// Packs the way Petite does. The real packer isn't free, so the format was
    /// learned from four real programs, and this writes the same one.
    struct Packer {
        out: Vec<u8>,
        word: usize,
        used: u32,
    }

    impl Packer {
        fn bit(&mut self, bit: u32) {
            if self.used == 32 {
                self.word = self.out.len();
                self.out.extend_from_slice(&[0; 4]);
                self.used = 0;
            }
            let place = &mut self.out[self.word + 3 - self.used as usize / 8];
            *place |= (bit as u8) << (7 - self.used % 8);
            self.used += 1;
        }

        fn count(&mut self, value: u32) {
            for place in (0..value.ilog2()).rev() {
                self.bit(value >> place & 1);
                self.bit(u32::from(place > 0));
            }
        }
    }

    fn pack(plain: &[u8]) -> Vec<u8> {
        let (digits, near, far) = match plain.len() >= 0x10000 {
            true => (8, 0x500, 0x7d00),
            false => (5, 0x3a0, 0x3fa0),
        };
        let mut p = Packer {
            out: Vec::new(),
            word: 0,
            used: 32,
        };
        let (mut at, mut last) = (0, 1);
        let mut seen = std::collections::HashMap::new();
        while at < plain.len() {
            let here = plain.get(at..at + 6);
            let from = here.and_then(|key| seen.insert(key, at));
            let length = from.map_or(0, |from| {
                let pairs = plain[at..].iter().zip(&plain[from..]);
                pairs.take_while(|(a, b)| a == b).count()
            });
            if at > 0 {
                p.bit(u32::from(length > 0));
            }
            let Some(from) = from else {
                p.out.push(plain[at] ^ (plain.len() - at) as u8);
                at += 1;
                continue;
            };
            let distance = at - from;
            let mut rest = length;
            if distance == last {
                p.count(2);
            } else {
                let value = distance as u32 - 1;
                p.count((value >> digits) + 3);
                (0..digits).rev().for_each(|i| p.bit(value >> i & 1));
                rest -= 1 + usize::from(distance > near) + usize::from(distance > far);
                last = distance;
            }
            if rest < 4 {
                p.bit(rest as u32 >> 1);
                p.bit(rest as u32 & 1);
            } else {
                p.bit(0);
                p.bit(0);
                p.count(rest as u32 - 2);
            }
            at += length;
        }
        p.out
    }

    const SECOND: usize = 0x300;

    /// A program with a part of code and a part of data, packed.
    fn program(is_64: bool) -> Vec<u8> {
        let mut text = Vec::new();
        for i in 0..1500 {
            let line = format!(
                "Pocket Garden plants tree {} in row {}\0",
                i * 7919 % 1000,
                i % 13
            );
            text.extend_from_slice(line.as_bytes());
        }
        // A jump at 16 to 0x0155 (16 + 5 + 0x140), as Petite writes it, and an address at 32.
        text[16..21].copy_from_slice(&[0xe8, 1, 0, 1, 0x55]);
        let step = if is_64 { 8 } else { 4 };
        text[32..32 + step].copy_from_slice(&0x1234u64.to_be_bytes()[8 - step..]);

        // At 0x20000: the list of libraries, functions, names and addresses.
        let mut lists = vec![0u8; 0x200];
        let long = |to: &mut [u8], at: usize, value: u32| {
            to[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        long(&mut lists, 0, 0x20040);
        long(&mut lists, 4, 0x80);
        long(&mut lists, 0x40, 0x20100);
        lists[0x40 + step] = 23;
        lists[0x40 + step * 2 - 1] = 0x80;
        lists[0x100..0x107].copy_from_slice(b"connect");
        // One step of 0x1020 to the address.
        long(&mut lists, 0x180, 0x1020 << 8);

        let mut second = vec![0u8; SECOND];
        let mut put = |at: usize, code: &[u8], value: u32, after: &[u8]| {
            let all = [code, &value.to_le_bytes(), after].concat();
            second[at..at + all.len()].copy_from_slice(&all);
        };
        let wide: &[u8] = if is_64 { b"\x48\x8b" } else { b"\x8b\xf9" };
        let add: &[u8] = if is_64 { b"\x48\x03" } else { b"\x03\x54" };
        put(0, b"\xba", 0x200, add);
        put(0x20, b"\x8d\xb5", 0x20000, b"\x83\x3e");
        put(0x40, b"\x8d\x8d", 0x20180, wide);
        let entry = 0x30010u32;
        put(
            0x60,
            b"\xb0\xe9\xaa\xb8",
            0x1040u32.wrapping_sub(entry + 5),
            b"\xab",
        );
        let (one, two) = (pack(&text), pack(&lists));
        let rows = [
            (0x1000, text.len() as u32, 0x1000, 0x1f000 | 1, 0x20u8),
            (0x1000 + one.len() as u32, 0x200, 0x20000, 0x1000, 2),
        ];
        for (index, (from, size, address, room, rights)) in rows.into_iter().enumerate() {
            let at = 0x200 + index * 21;
            let room = (room & !1) << 1 | (room & 1);
            for (place, value) in [from, size, address, 0, 0].into_iter().enumerate() {
                let value = if place == 3 { room } else { value };
                second[at + place * 4..][..4].copy_from_slice(&value.to_le_bytes());
            }
            second[at + 20] = rights;
        }
        let three = pack(&second);
        let packed = [one, two, three].concat();
        let third = 0x1000 + (packed.len() - pack(&second).len()) as u32;

        let mut own = vec![0u8; 0x200];
        let code = match is_64 {
            true => [
                b"\x49\xc7\xc2".as_slice(),
                &(SECOND as u32).to_le_bytes(),
                b"\x48\x8d\xb5",
                &third.to_le_bytes(),
                b"\x48\x8b\xf8",
            ]
            .concat(),
            false => [
                b"\xbb".as_slice(),
                &(SECOND as u32).to_le_bytes(),
                b"\x8d\xb5",
                &third.to_le_bytes(),
                b"\x8b\xf8",
            ]
            .concat(),
        };
        own[0x10..0x10 + code.len()].copy_from_slice(&code);
        own[0x180..0x18a].copy_from_slice(b"WS2_32.dll");

        let optional = if is_64 { 240 } else { 224 };
        let mut out = vec![0u8; 0x400];
        out[..2].copy_from_slice(b"MZ");
        out[60] = 64;
        out[64..68].copy_from_slice(b"PE\0\0");
        out[68..70].copy_from_slice(&if is_64 { [0x64, 0x86] } else { [0x4c, 1] });
        out[70] = 2;
        out[84] = optional as u8;
        out[86] = 2;
        out[88..90].copy_from_slice(&if is_64 { [0x0b, 2] } else { [0x0b, 1] });
        long(&mut out, 64 + 40, entry);
        long(&mut out, 64 + 52, if is_64 { 0 } else { 0x40_0000 });
        if is_64 {
            long(&mut out, 64 + 48, 0x40_0000);
        }
        long(&mut out, 64 + 56, 0x1000);
        long(&mut out, 64 + 60, 0x200);
        long(&mut out, 64 + 80, 0x31000);
        long(&mut out, 64 + 84, 0x400);
        let places = 88 + if is_64 { 112 } else { 96 };
        long(&mut out, places - 4, 16);
        long(&mut out, places + 96, 0x30100);
        let second_at = 0x400 + packed.len().next_multiple_of(512);
        let rows = [
            (b"\0\0\0\0\0\0\0\0", 0x1000, 0x20000, packed.len(), 0x400),
            (b"petite\0\0", 0x30000, 0x1000, 0x200, second_at),
        ];
        for (index, (title, address, size, file, offset)) in rows.into_iter().enumerate() {
            let at = 88 + optional + index * 40;
            out[at..at + 8].copy_from_slice(title);
            for (place, value) in [(8, size), (12, address), (16, file), (20, offset)] {
                long(&mut out, at + place, value as u32);
            }
            long(&mut out, at + 36, 0x6000_0060);
        }
        out.extend_from_slice(&packed);
        out.resize(second_at, 0);
        out.extend_from_slice(&own);
        // The name's place is counted from the table at 0x30100.
        out
    }

    #[test]
    fn packing_and_opening_gives_the_same_bytes() {
        let small: Vec<u8> = (0..9000u32).map(|i| (i * i / 7 % 97) as u8).collect();
        let big: Vec<u8> = (0..90_000u32)
            .map(|i| (i / 300 * (i % 300)) as u8)
            .collect();
        for plain in [&b"a"[..], b"aaaaaaaaaaaaaaaaaaaa", &small, &big] {
            let packed = pack(plain);
            assert!(inflate(&packed, 0, plain.len()).unwrap() == plain);
        }
    }

    #[test]
    fn a_packed_program_is_read_as_it_was() {
        for is_64 in [false, true] {
            let packed = program(is_64);
            let open = unpack(&packed).unwrap();
            let header = Header::read(&open, 64).unwrap();
            assert_eq!(number(&open, 64 + 40), Some(0x1040));
            let text = header.section(&open, 0).unwrap();
            let text = &open[text.file_offset..][..text.file_size];
            assert_eq!(
                text[16..21],
                [0xe8, 0x40, 1, 0, 0],
                "the jump is a normal one"
            );
            assert_eq!(text[32..36], 0x40_1234u32.to_le_bytes());

            let report = analyze_bytes("garden.exe", &packed, &Options::default());
            assert_eq!(report.identity.opened.as_deref(), Some("Petite"));
            let texts: Vec<_> = report
                .strings
                .items
                .iter()
                .map(|s| s.text.as_str())
                .collect();
            assert!(
                texts
                    .iter()
                    .any(|t| t.contains("Pocket Garden plants tree"))
            );
            let imports = &report.structure.unwrap().imports;
            let names: Vec<_> = imports.groups.iter().map(|i| format!("{i:?}")).collect();
            assert!(names.iter().any(|n| n.contains("connect")), "{names:?}");
        }
    }

    #[test]
    fn a_damaged_program_never_stops_basira() {
        for is_64 in [false, true] {
            let whole = program(is_64);
            let mut state = 7u32;
            for round in 0..3000 {
                let mut bytes = whole.clone();
                for _ in 0..1 + round % 4 {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let at = (state >> 8) as usize % bytes.len();
                    bytes[at] = state as u8 ^ 0x5a;
                }
                if round % 5 == 0 {
                    bytes.truncate((state >> 8) as usize % whole.len());
                }
                let _ = unpack(&bytes);
            }
        }
    }

    /// Opens the programs in BASIRA_PETITE and writes each result next to it.
    #[test]
    #[ignore = "needs programs packed with Petite"]
    fn opens_a_real_program() {
        let path = std::env::var("BASIRA_PETITE").unwrap();
        for path in path.split(';') {
            let out = unpack(&std::fs::read(path).unwrap()).expect(path);
            std::fs::write(format!("{path}.open"), out).unwrap();
        }
    }
}
