//! The tables inside a Windows Installer package (MSI). They say which name and
//! folder each packed file gets, because the packed files only have code names.

use std::collections::{HashMap, HashSet};
use std::path::Path;

/// What the package installs.
#[derive(Debug, Default, PartialEq)]
pub struct Contents {
    /// The code name of each file, and where it goes.
    pub files: Vec<(String, String)>,
    pub product: String,
    pub about: String,
}

const MAX_ROWS: usize = 200_000;

/// Reads the tables that 7-Zip took out of the package, such as `!File`.
pub fn read(folder: &Path) -> Option<Contents> {
    let table = |name: &str| std::fs::read(folder.join(format!("!{name}"))).ok();
    contents(&table)
}

fn contents(table: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Contents> {
    let database = Database::new(table)?;
    let folders: HashMap<String, (String, String)> = database
        .rows("Directory", ["Directory", "Directory_Parent", "DefaultDir"])
        .into_iter()
        .map(|[key, parent, name]| (key, (parent, name)))
        .collect();
    let homes: HashMap<String, String> = database
        .rows("Component", ["Component", "Directory_"])
        .into_iter()
        .map(|[key, folder]| (key, folder))
        .collect();
    let files = database.rows("File", ["File", "Component_", "FileName"]);
    let mut contents = Contents::default();
    let mut paths: HashMap<&str, String> = HashMap::new();
    for [key, component, name] in &files {
        let home = homes.get(component).map_or("", |h| h.as_str());
        let folder = paths
            .entry(home)
            .or_insert_with(|| folder_path(home, &folders));
        let path = format!("{folder}{}", long_name(name));
        contents.files.push((key.clone(), path));
    }
    for [key, value] in database.rows("Property", ["Property", "Value"]) {
        match &*key {
            "ProductName" => contents.product = value,
            "ARPCOMMENTS" => contents.about = value,
            _ => {}
        }
    }
    Some(contents)
}

/// `Notes\bin\` for the folder with this code name.
fn folder_path(key: &str, folders: &HashMap<String, (String, String)>) -> String {
    let mut parts = Vec::new();
    let mut seen = HashSet::new();
    let mut key = key;
    while let Some((parent, name)) = folders.get(key) {
        // The top one stands for the place that people choose.
        if !seen.insert(key) || parent.is_empty() || parent == key {
            break;
        }
        // The first name is for the computer, the second one for the package.
        let name = long_name(name.split(':').next().unwrap_or_default());
        if name != "." && !name.is_empty() {
            parts.push(name.to_owned());
        }
        key = parent;
    }
    parts.iter().rev().map(|p| format!("{p}/")).collect()
}

/// `PROGRA~1|Program Files` holds a short and a long name.
fn long_name(name: &str) -> &str {
    name.split_once('|').map_or(name, |n| n.1)
}

struct Database<'a> {
    table: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    strings: Vec<String>,
    /// Table, column and width, in order.
    columns: Vec<(String, String, usize)>,
}

fn number(bytes: &[u8]) -> usize {
    let value = bytes
        .iter()
        .rev()
        .fold(0_u32, |n, b| n << 8 | u32::from(*b));
    value as usize
}

impl<'a> Database<'a> {
    fn new(table: &'a dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Self> {
        let (pool, data) = (table("_StringPool")?, table("_StringData")?);
        let head = pool.get(..4)?;
        // How many bytes point to a text: 2, or 3 in packages with many texts.
        let pointer = if head[3] & 0x80 == 0 { 2 } else { 3 };
        let is_utf8 = number(&head[..2]) == 65001;
        let mut strings = vec![String::new()];
        let mut entries = pool[4..].as_chunks::<4>().0.iter();
        let mut at = 0_usize;
        while let Some(entry) = entries.next() {
            let mut size = number(&entry[..2]);
            // A text over 64 KB has its size in the next entry.
            if size == 0 && number(&entry[2..]) != 0 {
                size = number(entries.next()?);
            }
            let text = data.get(at..at.checked_add(size)?).unwrap_or_default();
            strings.push(match std::str::from_utf8(text) {
                Ok(text) => text.to_owned(),
                Err(_) if is_utf8 => String::from_utf8_lossy(text).into_owned(),
                // Close enough to the code pages of Europe.
                Err(_) => text.iter().map(|b| char::from(*b)).collect(),
            });
            at += size;
        }
        let mut database = Self {
            table,
            strings,
            columns: Vec::new(),
        };
        let widths = [pointer, 2, pointer, 2];
        let rows = database.read("_Columns", &widths)?;
        let mut columns: Vec<(String, usize, String, usize)> = rows
            .into_iter()
            .map(|row| {
                let kind = row[3] & 0x7fff;
                let width = match kind {
                    // A pointer to a file of its own.
                    k if k & 0x0fff == 0x0900 => 2,
                    k if k & 0x0800 != 0 => pointer,
                    k if k & 0xff == 4 => 4,
                    _ => 2,
                };
                (database.text(row[0]), row[1], database.text(row[2]), width)
            })
            .collect();
        columns.sort();
        database.columns = columns.into_iter().map(|c| (c.0, c.2, c.3)).collect();
        Some(database)
    }

    fn text(&self, index: usize) -> String {
        self.strings.get(index).cloned().unwrap_or_default()
    }

    /// Every row as numbers. The file holds the whole first column, then the
    /// whole second one, and so on.
    fn read(&self, name: &str, widths: &[usize]) -> Option<Vec<Vec<usize>>> {
        let data = (self.table)(name)?;
        let row: usize = widths.iter().sum();
        let count = (data.len() / row.max(1)).min(MAX_ROWS);
        let mut rows = vec![Vec::with_capacity(widths.len()); count];
        let mut start = 0;
        for width in widths {
            for (index, row) in rows.iter_mut().enumerate() {
                let at = start + index * width;
                row.push(number(&data[at..at + width]));
            }
            start += data.len() / row * width;
        }
        Some(rows)
    }

    /// Some text columns of a table.
    fn rows<const N: usize>(&self, table: &str, wanted: [&str; N]) -> Vec<[String; N]> {
        let columns: Vec<_> = self.columns.iter().filter(|c| c.0 == table).collect();
        let places = wanted.map(|w| columns.iter().position(|c| c.1 == w));
        if columns.is_empty() || places.contains(&None) {
            return Vec::new();
        }
        let widths: Vec<usize> = columns.iter().map(|c| c.2).collect();
        let rows = self.read(table, &widths).unwrap_or_default();
        rows.iter()
            .map(|row| places.map(|p| self.text(row[p.unwrap_or(0)])))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tables with one text column after another, as a real package has them.
    struct Maker {
        strings: Vec<&'static str>,
        tables: HashMap<String, Vec<u8>>,
        columns: Vec<[usize; 4]>,
    }

    impl Maker {
        fn text(&mut self, text: &'static str) -> usize {
            if text.is_empty() {
                return 0;
            }
            let found = self.strings.iter().position(|s| *s == text);
            1 + found.unwrap_or_else(|| {
                self.strings.push(text);
                self.strings.len() - 1
            })
        }

        fn add(&mut self, table: &'static str, columns: &[&'static str], rows: &[&[&'static str]]) {
            for (n, column) in columns.iter().enumerate() {
                let row = [self.text(table), 0x8001 + n, self.text(column), 0x8d48];
                self.columns.push(row);
            }
            let mut data = Vec::new();
            for n in 0..columns.len() {
                for row in rows {
                    let index = self.text(row[n]) as u16;
                    data.extend(index.to_le_bytes());
                }
            }
            self.tables.insert(table.into(), data);
        }

        fn finish(mut self) -> HashMap<String, Vec<u8>> {
            let mut data = Vec::new();
            for n in 0..4 {
                for row in &self.columns {
                    data.extend((row[n] as u16).to_le_bytes());
                }
            }
            self.tables.insert("_Columns".into(), data);
            let mut pool = vec![0xe4, 4, 0, 0];
            for text in &self.strings {
                pool.extend((text.len() as u16).to_le_bytes());
                pool.extend([1, 0]);
            }
            self.tables.insert("_StringPool".into(), pool);
            let data = self.strings.concat().into_bytes();
            self.tables.insert("_StringData".into(), data);
            self.tables
        }
    }

    fn package() -> HashMap<String, Vec<u8>> {
        let mut maker = Maker {
            strings: Vec::new(),
            tables: HashMap::new(),
            columns: Vec::new(),
        };
        maker.add(
            "Directory",
            &["Directory", "Directory_Parent", "DefaultDir"],
            &[
                &["TARGETDIR", "", "SourceDir"],
                &["ProgramFiles", "TARGETDIR", "."],
                &["APP", "ProgramFiles", "NOTES~1|My Notes:src"],
                // Two folders that are inside each other must not go on for ever.
                &["X", "Y", "x"],
                &["Y", "X", "y"],
            ],
        );
        maker.add(
            "Component",
            &["Component", "Directory_"],
            &[&["c1", "APP"], &["c2", "X"]],
        );
        maker.add(
            "File",
            &["File", "Component_", "FileName"],
            &[
                &["fil01", "c1", "NOTES.EXE|My Notes.exe"],
                &["fil02", "c2", "a.dll"],
            ],
        );
        maker.add(
            "Property",
            &["Property", "Value"],
            &[&["ProductName", "My Notes"], &["Other", "x"]],
        );
        maker.finish()
    }

    #[test]
    fn gives_packed_files_their_real_names() {
        let tables = package();
        let found = contents(&|name| tables.get(name).cloned()).unwrap();
        assert_eq!(found.product, "My Notes");
        let file = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            found.files,
            [
                file("fil01", "My Notes/My Notes.exe"),
                file("fil02", "y/x/a.dll")
            ]
        );
    }

    /// With many texts in a package, 3 bytes point to a text.
    #[test]
    fn columns_of_large_packages_have_their_own_widths() {
        let mut pool = vec![0xe4, 4, 0, 0x80];
        for _ in 0..5 {
            pool.extend([1, 0, 1, 0]);
        }
        let kinds = [0x8d48u16, 0x8900, 0x8104, 0x8502];
        let mut columns = [1u8, 0, 0].repeat(4);
        columns.extend((1..=4u16).flat_map(|n| (0x8000 + n).to_le_bytes()));
        columns.extend((2..=5u8).flat_map(|n| [n, 0, 0]));
        columns.extend(kinds.iter().flat_map(|k| k.to_le_bytes()));
        let table = |name: &str| match name {
            "_StringPool" => Some(pool.clone()),
            "_StringData" => Some(b"Tabcd".to_vec()),
            "_Columns" => Some(columns.clone()),
            _ => None,
        };
        let database = Database::new(&table).unwrap();
        let own = |name: &str, width| ("T".to_owned(), name.to_owned(), width);
        let expected = [own("a", 3), own("b", 2), own("c", 4), own("d", 2)];
        assert_eq!(database.columns, expected);
    }

    #[test]
    fn damaged_tables_are_no_problem() {
        let tables = package();
        for name in tables.keys() {
            for size in 0..tables[name].len() {
                let _ = contents(&|n| {
                    let mut data = tables.get(n).cloned()?;
                    if n == name {
                        data.truncate(size);
                    }
                    Some(data)
                });
            }
        }
        assert!(contents(&|_| None).is_none());
        assert!(contents(&|_| Some(vec![0xff; 300])).is_some());
    }
}
