//! Opens the packages of proSetup, the setup kit of fre:ac and its relatives.
//!
//! Such a package is a list of names and sizes, then all files in one bzip2
//! stream. The bzip2 reader here is small and only reads.

/// The most that is unpacked in memory.
const MAX: usize = 768 * 1024 * 1024;

/// The bits of a stream, the highest of each byte first.
struct Bits<'a> {
    data: &'a [u8],
    held: u64,
    count: u32,
}

impl Bits<'_> {
    fn fill(&mut self) {
        while self.count <= 56 {
            let Some((first, rest)) = self.data.split_first() else {
                return;
            };
            self.held |= u64::from(*first) << (56 - self.count);
            self.count += 8;
            self.data = rest;
        }
    }

    /// Up to 32 bits.
    fn take(&mut self, count: u32) -> Option<u32> {
        if count == 0 {
            return Some(0);
        }
        self.fill();
        let value = (self.held >> (64 - count)) as u32;
        self.skip(count)?;
        Some(value)
    }

    fn skip(&mut self, count: u32) -> Option<()> {
        self.count = self.count.checked_sub(count)?;
        self.held <<= count;
        Some(())
    }
}

const LONGEST: usize = 20;

/// One Huffman code: short codes for letters that come often.
struct Code {
    /// For each length, the first 20 bits of what comes after its last code.
    limits: [u32; LONGEST + 1],
    /// For each length, what to take away from a code to get its place.
    bases: [u32; LONGEST + 1],
    letters: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Self {
        let (mut limits, mut bases) = ([0; LONGEST + 1], [0; LONGEST + 1]);
        let mut letters = Vec::new();
        let mut code = 0_u32;
        for length in 1..=LONGEST {
            bases[length] = code.wrapping_sub(letters.len() as u32);
            let of = (0_u16..).zip(lengths);
            letters.extend(of.filter(|l| usize::from(*l.1) == length).map(|l| l.0));
            code = bases[length].wrapping_add(letters.len() as u32);
            limits[length] = code << (LONGEST - length);
            code <<= 1;
        }
        Self {
            limits,
            bases,
            letters,
        }
    }

    fn next(&self, bits: &mut Bits) -> Option<u16> {
        bits.fill();
        let ahead = (bits.held >> (64 - LONGEST)) as u32;
        let length = (1..=LONGEST).find(|l| ahead < self.limits[*l])?;
        let code = ahead >> (LONGEST - length);
        bits.skip(length as u32)?;
        let place = code.wrapping_sub(self.bases[length]);
        self.letters.get(place as usize).copied()
    }
}

/// Takes out the letter at a place and puts it first.
fn to_front(list: &mut [u8], place: usize) -> Option<u8> {
    let letter = *list.get(place)?;
    list.copy_within(..place, 1);
    list[0] = letter;
    Some(letter)
}

/// One block, as far as its letters in sorted order.
fn block(bits: &mut Bits, room: usize) -> Option<(usize, Vec<u32>)> {
    // A checksum, then a bit that only very old files use.
    bits.take(32)?;
    if bits.take(1)? == 1 {
        return None;
    }
    let first = bits.take(24)? as usize;
    let groups = bits.take(16)?;
    let mut used = Vec::new();
    for group in (0..16).filter(|g| groups >> (15 - g) & 1 == 1) {
        let some = bits.take(16)?;
        let some = (0..16).filter(|l| some >> (15 - l) & 1 == 1);
        used.extend(some.map(|l| (group * 16 + l) as u8));
    }
    let end = used.len() as u16 + 1;
    let codes = bits.take(3)? as usize;
    let count = bits.take(15)? as usize;
    if used.is_empty() || !(2..=6).contains(&codes) || count == 0 {
        return None;
    }
    let mut order = [0, 1, 2, 3, 4, 5];
    let mut chosen = Vec::with_capacity(count);
    for _ in 0..count {
        let mut place = 0;
        while bits.take(1)? == 1 {
            place += 1;
        }
        chosen.push(to_front(&mut order[..codes], place)?);
    }
    let mut tables = Vec::new();
    for _ in 0..codes {
        let mut length = bits.take(5)?;
        let mut lengths = Vec::new();
        for _ in 0..=end {
            while bits.take(1)? == 1 {
                length = match bits.take(1)? {
                    0 => length + 1,
                    _ => length.checked_sub(1)?,
                };
            }
            if !(1..=LONGEST as u32).contains(&length) {
                return None;
            }
            lengths.push(length as u8);
        }
        tables.push(Code::new(&lengths));
    }
    let mut sorted: Vec<u32> = Vec::new();
    let (mut run, mut weight) = (0_usize, 1_usize);
    for table in chosen {
        for _ in 0..50 {
            let letter = tables[usize::from(table)].next(bits)?;
            // How often the last letter comes again, in a way of counting
            // that knows only ones and twos.
            if letter < 2 {
                run += weight << letter;
                weight <<= 1;
                if run > room {
                    return None;
                }
                continue;
            }
            if run > 0 {
                sorted.resize(sorted.len() + run, u32::from(used[0]));
                (run, weight) = (0, 1);
            }
            if sorted.len() > room {
                return None;
            }
            if letter == end {
                return Some((first, sorted));
            }
            sorted.push(u32::from(to_front(&mut used, usize::from(letter) - 1)?));
        }
    }
    None
}

/// Unpacks a bzip2 stream that becomes no more than `limit` bytes.
fn bunzip(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let level = data.strip_prefix(b"BZh")?.first()?;
    if !(b'1'..=b'9').contains(level) {
        return None;
    }
    let room = usize::from(level - b'0') * 100_000;
    let mut bits = Bits {
        data: &data[4..],
        held: 0,
        count: 0,
    };
    let mut out = Vec::new();
    loop {
        match (bits.take(24)?, bits.take(24)?) {
            (0x31_4159, 0x26_5359) => {}
            (0x17_7245, 0x38_5090) => return bits.take(32).map(|_| out),
            _ => return None,
        }
        let (first, mut sorted) = block(&mut bits, room)?;
        // Each place also gets where the next letter is.
        let mut places = [0_u32; 256];
        for letter in &sorted {
            places[*letter as usize] += 1;
        }
        let mut sum = 0;
        for place in &mut places {
            sum += std::mem::replace(place, sum);
        }
        for at in 0..sorted.len() {
            let place = &mut places[(sorted[at] & 0xff) as usize];
            sorted[*place as usize] |= (at as u32) << 8;
            *place += 1;
        }
        let mut next = *sorted.get(first)? >> 8;
        let (mut last, mut same) = (None, 0);
        for _ in 0..sorted.len() {
            let entry = sorted[next as usize];
            next = entry >> 8;
            let letter = entry as u8;
            // After four times the same letter comes how often it goes on.
            if same == 4 {
                out.resize(out.len() + usize::from(letter), last.unwrap_or_default());
                (last, same) = (None, 0);
                continue;
            }
            same = if last == Some(letter) { same + 1 } else { 1 };
            last = Some(letter);
            out.push(letter);
        }
        if out.len() > limit {
            return None;
        }
    }
}

/// Whether a file with this start is such a package.
pub fn is_psa(data: &[u8]) -> bool {
    data.starts_with(b"PSA") && data.get(7..12) == Some(b"FILES")
}

/// Gives the name and content of each file. Folders end with a backslash.
pub fn open(data: &[u8], mut each: impl FnMut(&str, &[u8])) -> Option<()> {
    if !is_psa(data) {
        return None;
    }
    let number = |at: usize| {
        let bytes = data.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
    };
    let mut at = 12;
    let mut files = Vec::new();
    for _ in 0..number(3)? {
        let length = data.get(at..at + 2)?;
        let length = usize::from(u16::from_le_bytes(length.try_into().ok()?));
        let name = data.get(at + 2..at + 2 + length)?;
        files.push((String::from_utf8_lossy(name), number(at + 2 + length)?));
        at += 6 + length;
    }
    // Then `CDATA`, the size of everything and the size of the packed part.
    let rest = data.get(at..)?.strip_prefix(b"CDATA")?;
    let all = bunzip(rest.get(8..)?, MAX)?;
    let mut rest = &all[..];
    for (name, size) in files {
        let (content, after) = rest.split_at_checked(size)?;
        if !name.ends_with(['\\', '/']) {
            each(&name, content);
        }
        rest = after;
    }
    Some(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const PACKED: &[u8] = b"BZh91AY&SY\x04\xe2!\xf8\x00\x00\x08U\x88\xc0\x00@\x01\x10\x00.i\xdf\x80\x00\x10\x00\x08 \x00HJ\xa7\x93Q\xea\x06\xd4zM\xa8Vjd\x00\x03L\xa0Ze\xc4\x94\xe5\xb7V(w4\xc7DX\x22f\x1f-^\x9e\x18\xe1iT`\xce|\x81\xdc\x87\x15P\xbe.\xe4\x8ap\xa1 \x09\xc4C\xf0";

    /// A package with a text and a folder.
    pub fn package() -> Vec<u8> {
        let mut data = b"PSA\x03\0\0\0FILES".to_vec();
        for (name, size) in [("readme.txt", 50_u32), ("more\\", 0), ("more\\a.bin", 707)] {
            data.extend((name.len() as u16).to_le_bytes());
            data.extend(name.as_bytes());
            data.extend(size.to_le_bytes());
        }
        data.extend(b"CDATA\0\0\0\0\0\0\0\0");
        data.extend(PACKED);
        data
    }

    #[test]
    fn opens_a_package() {
        let mut files = Vec::new();
        open(&package(), |name, data| {
            files.push((name.to_owned(), data.to_vec()))
        })
        .unwrap();
        let text = b"Basira opens what is packed. Basira never runs it.";
        assert_eq!(files[0], ("readme.txt".to_owned(), text.to_vec()));
        let more = [&[b'a'; 700][..], b"\0\0\0\0end"].concat();
        assert_eq!(files[1], ("more\\a.bin".to_owned(), more));
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn damaged_packages_are_no_problem() {
        let good = package();
        for end in 0..good.len() {
            assert!(open(&good[..end], |_, _| {}).is_none(), "{end}");
        }
        for at in 0..good.len() {
            for bit in 0..8 {
                let mut bad = good.clone();
                bad[at] ^= 1 << bit;
                let _ = open(&bad, |_, _| {});
            }
        }
    }

    #[test]
    fn nothing_grows_past_the_limit() {
        assert!(bunzip(PACKED, 757).is_some());
        assert!(bunzip(PACKED, 756).is_none());
    }
}
