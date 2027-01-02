//! What a Windows program carries along: its version details, windows, menus
//! and pictures. Every read is checked, so a damaged file can only end a list.
//! (The pelite library read some damaged files from wrong places in memory.)

/// Most entries to follow in one folder of the resources.
const MOST: usize = 4096;
/// Most letters of a name. Thousands of names can point to the same long text.
const LETTERS: usize = 256;

pub enum Name {
    Id(u32),
    Text(String),
}

#[derive(Clone, Copy)]
pub enum Entry {
    Folder(u32),
    Data { address: u32, size: u32 },
}

pub struct Program<'a> {
    data: &'a [u8],
    /// Address in memory, size in the file, place in the file.
    sections: Vec<(u32, u32, u32)>,
    /// Address of the lists of exports and of resources, 0 when there is none.
    exports: u32,
    resources: u32,
}

fn word(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn long(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

impl<'a> Program<'a> {
    pub fn new(data: &'a [u8]) -> Option<Self> {
        let header = long(data, 0x3c)? as usize;
        if !data.starts_with(b"MZ") || long(data, header)? != u32::from_le_bytes(*b"PE\0\0") {
            return None;
        }
        let count = usize::from(word(data, header + 6)?);
        let table = header + 24 + usize::from(word(data, header + 20)?);
        // Programs for 64 bits have a longer header in front of the list.
        let lists = header
            + 24
            + if word(data, header + 24)? == 0x20b {
                112
            } else {
                96
            };
        let number = long(data, lists - 4)?;
        let list = |i: u32| {
            let at = (i < number).then_some(lists + i as usize * 8);
            at.and_then(|at| long(data, at)).unwrap_or(0)
        };
        let section = |i: usize| {
            let at = table + i * 40;
            Some((
                long(data, at + 12)?,
                long(data, at + 16)?,
                long(data, at + 20)?,
            ))
        };
        Some(Self {
            data,
            sections: (0..count).map_while(section).collect(),
            exports: list(0),
            resources: list(2),
        })
    }

    /// The address of the resources, 0 when there are none.
    pub fn place(&self) -> u32 {
        self.resources
    }

    /// Everything in the file from this address on, to the end of its section.
    fn at(&self, address: u32) -> Option<&'a [u8]> {
        self.sections.iter().find_map(|(start, size, place)| {
            let inside = address.checked_sub(*start).filter(|i| i < size)? as usize;
            let place = *place as usize;
            let end = place.saturating_add(*size as usize).min(self.data.len());
            self.data.get(place.checked_add(inside)?..end)
        })
    }

    /// How many functions the program offers, with those that have no name.
    pub fn exported(&self) -> Option<usize> {
        let list = self.at((self.exports != 0).then_some(self.exports)?)?;
        let (count, address) = (long(list, 20)?, long(list, 28)?);
        let functions = self
            .at(address)?
            .as_chunks::<4>()
            .0
            .iter()
            .take(count as usize);
        Some(functions.filter(|f| **f != [0; 4]).count())
    }

    /// The first folder of the resources.
    pub fn root(&self) -> Option<Entry> {
        (self.resources != 0).then_some(Entry::Folder(0))
    }

    /// How many entries a folder has, without reading them.
    pub fn count(&self, folder: Entry) -> usize {
        let Entry::Folder(offset) = folder else {
            return 0;
        };
        let list = self
            .at(self.resources)
            .and_then(|all| all.get(offset as usize..));
        let count = |at| list.and_then(|l| word(l, at)).map_or(0, usize::from);
        (count(12) + count(14)).min(MOST)
    }

    pub fn entries(&self, folder: Entry) -> Vec<(Name, Entry)> {
        let Entry::Folder(offset) = folder else {
            return Vec::new();
        };
        let read = || {
            let all = self.at(self.resources)?;
            let list = all.get(offset as usize..)?;
            let count = usize::from(word(list, 12)?) + usize::from(word(list, 14)?);
            let entry = |i: usize| {
                let (name, target) = (long(list, 16 + i * 8)?, long(list, 20 + i * 8)?);
                let name = match name & 0x8000_0000 {
                    0 => Name::Id(name),
                    _ => {
                        let at = (name & 0x7fff_ffff) as usize;
                        let length = usize::from(word(all, at)?).min(LETTERS);
                        let letters = (1..=length).map_while(|i| word(all, at + i * 2));
                        Name::Text(String::from_utf16_lossy(&letters.collect::<Vec<_>>()))
                    }
                };
                let at = target & 0x7fff_ffff;
                let target = match target & 0x8000_0000 {
                    0 => Entry::Data {
                        address: long(all, at as usize)?,
                        size: long(all, at as usize + 4)?,
                    },
                    _ => Entry::Folder(at),
                };
                Some((name, target))
            };
            Some((0..count.min(MOST)).filter_map(entry).collect())
        };
        read().unwrap_or_default()
    }

    /// The entries of one kind, such as 4 for menus.
    pub fn of_kind(&self, kind: u32) -> Vec<(Name, Entry)> {
        let kinds = self.root().map(|r| self.entries(r)).unwrap_or_default();
        let found = kinds
            .into_iter()
            .find(|(name, _)| matches!(name, Name::Id(id) if *id == kind));
        found.map(|(_, e)| self.entries(e)).unwrap_or_default()
    }

    /// The English form of an entry, or else the first.
    pub fn in_english(&self, entry: Entry) -> Option<&'a [u8]> {
        let languages = self.entries(entry);
        let english = |id: u32| match id {
            0x409 => 0, // American English, the usual one
            _ if id & 0x3ff == 9 => 1,
            _ => 2,
        };
        let (_, best) = languages.iter().min_by_key(|(name, _)| match name {
            Name::Id(id) => english(*id),
            Name::Text(_) => 2,
        })?;
        let Entry::Data { address, size } = best else {
            return None;
        };
        self.at(*address)?.get(..*size as usize)
    }

    /// What the makers wrote about the program, such as its `ProductName`.
    pub fn details(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let version = self
            .of_kind(16)
            .first()
            .and_then(|(_, e)| self.in_english(*e));
        for part in version
            .and_then(Node::read)
            .map(Node::children)
            .into_iter()
            .flatten()
        {
            if part.name != "StringFileInfo" {
                continue;
            }
            for text in part.children().flat_map(Node::children) {
                // Some files have other bytes after the end of the text.
                let words = text
                    .rest
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|w| u16::from_le_bytes(*w));
                let words: Vec<u16> = words.take_while(|w| *w != 0).collect();
                out.push((text.name, String::from_utf16_lossy(&words)));
            }
        }
        out
    }
}

/// One piece of the version details: a name, then a value or more pieces.
struct Node<'a> {
    name: String,
    /// The value and what follows it.
    rest: &'a [u8],
    value: usize,
}

impl<'a> Node<'a> {
    fn read(data: &'a [u8]) -> Option<Self> {
        let data = data.get(..usize::from(word(data, 0)?))?;
        let letters: Vec<u16> = (0..)
            .map_while(|i| word(data, 6 + i * 2))
            .take_while(|w| *w != 0)
            .collect();
        // Each part starts at a multiple of 4.
        let start = (6 + letters.len() * 2 + 2).next_multiple_of(4);
        let mut value = usize::from(word(data, 2)?);
        if word(data, 4)? == 1 {
            value *= 2;
        }
        Some(Self {
            name: String::from_utf16_lossy(&letters),
            rest: data.get(start..).unwrap_or_default(),
            value,
        })
    }

    fn children(self) -> impl Iterator<Item = Node<'a>> {
        let mut left = self
            .rest
            .get(self.value.next_multiple_of(4)..)
            .unwrap_or_default();
        std::iter::from_fn(move || {
            let size = usize::from(word(left, 0)?);
            let child = (size > 0).then(|| Node::read(left)).flatten()?;
            left = left.get(size.next_multiple_of(4)..).unwrap_or_default();
            Some(child)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfiles;

    fn node(name: &str, value: &[u8], is_text: bool, children: &[Vec<u8>]) -> Vec<u8> {
        let length = if is_text {
            value.len() / 2
        } else {
            value.len()
        };
        let mut out = vec![0, 0];
        out.extend((length as u16).to_le_bytes());
        out.extend(u16::from(is_text).to_le_bytes());
        out.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        for part in std::iter::once(value).chain(children.iter().map(|c| &c[..])) {
            out.resize(out.len().next_multiple_of(4), 0);
            out.extend(part);
        }
        let size = out.len() as u16;
        out[..2].copy_from_slice(&size.to_le_bytes());
        out
    }

    /// A program with version details in its code section at 0x1000.
    fn program() -> Vec<u8> {
        let wide = |t: &str| -> Vec<u8> {
            t.encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect()
        };
        let texts = [
            node("ProductName", &wide("Notes ملاحظات"), true, &[]),
            node("Empty", &[], true, &[]),
            node("CompanyName", &wide("Me\0rest"), true, &[]),
        ];
        let table = node("040904b0", &[], true, &texts);
        let version = node(
            "VS_VERSION_INFO",
            &[7; 52],
            false,
            &[node("StringFileInfo", &[], true, &[table])],
        );
        let mut out = Vec::new();
        for (name, target) in [(16u32, 0x8000_0018u32), (1, 0x8000_0030), (0x409, 0x48)] {
            out.extend([0; 14]);
            out.extend(1u16.to_le_bytes());
            out.extend(name.to_le_bytes());
            out.extend(target.to_le_bytes());
        }
        out.extend(0x1058u32.to_le_bytes());
        out.extend((version.len() as u32).to_le_bytes());
        out.extend([0; 8]);
        out.extend(version);
        let mut data = testfiles::Pe {
            text: &out,
            ..testfiles::Pe::default()
        }
        .build();
        let list = 0x84 + 20 + 112 + 2 * 8;
        data[list..list + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        data
    }

    #[test]
    fn version_details_are_read() {
        let data = program();
        let own = |name: &str, text: &str| (name.to_owned(), text.to_owned());
        assert_eq!(
            Program::new(&data).unwrap().details(),
            [
                own("ProductName", "Notes ملاحظات"),
                own("Empty", ""),
                own("CompanyName", "Me")
            ]
        );
    }

    #[test]
    fn english_comes_before_other_languages() {
        let mut data = program();
        // Two languages in place of one: the second row goes over the details.
        let start = Program::new(&data).unwrap();
        let (_, entry) = start.of_kind(16).remove(0);
        assert!(start.in_english(entry).is_some());
        let list = data.windows(4).position(|w| w == 0x409u32.to_le_bytes());
        let list = list.unwrap();
        data[list - 2] = 2;
        let row = |name: u32, target: u32| [name, target].map(u32::to_le_bytes).concat();
        let place = |shift: u32| 0x58 + shift;
        for (first, second, expected) in [
            (0x407, 0x809, 2), // German, British
            (0x809, 0x407, 1),
            (0x809, 0x409, 2), // British, American
            (0x407, 0x40c, 1), // German, French
        ] {
            let mut data = data.clone();
            data[list..list + 8].copy_from_slice(&row(first, place(0)));
            data[list + 8..list + 16].copy_from_slice(&row(second, place(16)));
            let at = list - 0x40 + 0x58;
            data[at..at + 8].copy_from_slice(&row(0x1000, 1));
            data[at + 16..at + 24].copy_from_slice(&row(0x1000, 2));
            let program = Program::new(&data).unwrap();
            let (_, entry) = program.of_kind(16).remove(0);
            let found = program.in_english(entry).unwrap().len();
            assert_eq!(found, expected, "{first:x} {second:x}");
        }
    }

    #[test]
    fn damaged_resources_only_end_a_list() {
        let data = program();
        let read = |data: &[u8]| {
            if let Some(program) = Program::new(data) {
                program.details();
                program.exported();
            }
        };
        for end in 0..data.len() {
            read(&data[..end]);
        }
        for at in 0..data.len() {
            for odd in [0, 1, 0x7f, 0xff] {
                let mut bad = data.clone();
                bad[at] = odd;
                read(&bad);
            }
        }
    }
}
