//! Opens programs that carry other files inside: Python apps made with
//! PyInstaller or Nuitka, .NET apps published as one file, and .NET apps that keep their
//! libraries inside with Costura. Everything is only read, never run.

use crate::structure;
use memchr::memmem;
use std::collections::BTreeSet;
use std::io::Read;

/// Most bytes to unpack from one program.
const MOST: usize = 512 * 1024 * 1024;
const MOST_FILES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    PyInstaller,
    OneFileDotnet,
    Costura,
    Nuitka,
    PythonZip,
}

impl How {
    pub fn name(self) -> &'static str {
        match self {
            How::PyInstaller => "PyInstaller",
            How::OneFileDotnet => ".NET's one-file format",
            How::Costura => "Costura",
            How::Nuitka => "Nuitka",
            How::PythonZip => "a ZIP archive of Python code",
        }
    }
}

pub struct Bundle {
    pub how: How,
    /// Name and contents. A Python part holds only its texts, with a zero after
    /// each one, as programs keep them.
    pub files: Vec<(String, Vec<u8>)>,
    /// Libraries by other makers.
    pub packages: Vec<String>,
}

impl Bundle {
    pub fn holds_something(&self) -> bool {
        !self.files.is_empty() || !self.packages.is_empty()
    }
}

/// Counts what was unpacked, so that a small file can't fill the memory.
struct Room(usize);

impl Room {
    fn take(&mut self, stream: impl Read) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let limit = self.0 as u64;
        stream.take(limit).read_to_end(&mut out).ok()?;
        // Full to the last byte means that something is missing.
        (out.len() < self.0).then(|| {
            self.0 -= out.len();
            out
        })
    }
}

fn four(data: &[u8], at: usize) -> Option<[u8; 4]> {
    data.get(at..at.checked_add(4)?)?.try_into().ok()
}

fn little(data: &[u8], at: usize) -> Option<usize> {
    four(data, at).map(|b| u32::from_le_bytes(b) as usize)
}

fn big(data: &[u8], at: usize) -> Option<usize> {
    four(data, at).map(|b| u32::from_be_bytes(b) as usize)
}

fn eight(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(8)?)?.try_into().ok()?;
    usize::try_from(u64::from_le_bytes(bytes)).ok()
}

fn part(data: &[u8], start: usize, size: usize) -> Option<&[u8]> {
    data.get(start..start.checked_add(size)?)
}

/// `name` is the program's own name. It tells its code from that of others.
pub fn open(name: &str, data: &[u8]) -> Option<Bundle> {
    let bundle = python(name, data)
        .or_else(|| one_file(name, data))
        .or_else(|| nuitka(name, data))
        .or_else(|| costura(name, data))?;
    bundle.holds_something().then_some(bundle)
}

// ---- PyInstaller ----

/// Its archive ends with this mark, then the size and the place of its list.
const PYTHON_MARK: &[u8] = b"MEI\x0c\x0b\x0a\x0b\x0e";

fn python(name: &str, data: &[u8]) -> Option<Bundle> {
    let mark = memmem::rfind(data, PYTHON_MARK)?;
    let size = big(data, mark + 8)?;
    let (list_at, list_size) = (big(data, mark + 12)?, big(data, mark + 16)?);
    // The size counts the mark's own block, which is longer in newer versions.
    let start = [88, 24]
        .into_iter()
        .filter_map(|block| (mark + block).checked_sub(size))
        .find(|start| {
            start
                .checked_add(list_at)
                .is_some_and(|at| at + list_size == mark)
        })?;
    let mut list = part(data, start + list_at, list_size)?;
    let mut room = Room(MOST);
    let (mut scripts, mut modules) = (Vec::new(), Vec::new());
    let mut bundle = Bundle {
        how: How::PyInstaller,
        files: Vec::new(),
        packages: Vec::new(),
    };
    while let Some(length) = big(list, 0).filter(|l| (18..=list.len()).contains(l)) {
        let (entry, rest) = list.split_at(length);
        list = rest;
        if bundle.files.len() + scripts.len() > MOST_FILES {
            break;
        }
        let (at, packed) = (big(entry, 4)?, big(entry, 8)?);
        let (is_packed, kind) = (entry[16] == 1, entry[17]);
        let title = entry[18..].split(|b| *b == 0).next().unwrap_or_default();
        let title = String::from_utf8_lossy(title).replace('\\', "/");
        let Some(content) = start.checked_add(at).and_then(|at| part(data, at, packed)) else {
            continue;
        };
        let mut read = || match is_packed {
            true => room.take(flate2::read::ZlibDecoder::new(content)),
            false => room.take(content),
        };
        match kind {
            // The app's first script. The others belong to PyInstaller.
            b's' if !title.starts_with("pyi") => {
                if let Some(code) = read() {
                    scripts.push((title, code));
                }
            }
            b'z' | b'Z' => {
                if let Some(archive) = read() {
                    modules.extend(python_modules(&archive, &mut room));
                }
            }
            b'b' | b'x' | b'd' => {
                // Lists are read. Of other files only the name counts.
                let wanted = title.ends_with(".dist-info/METADATA");
                let content = if wanted { read() } else { None };
                bundle.files.push((title, content.unwrap_or_default()));
            }
            _ => {}
        }
    }
    sort_python(name, scripts, modules, &mut bundle);
    Some(bundle)
}

/// Python apps made with py2exe or cx_Freeze keep their code in a ZIP file
/// beside the program. `name` is the program's, which tells the app's own code.
pub fn python_zip(name: &str, data: &[u8]) -> Option<Bundle> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).ok()?;
    // Python can't start without this part.
    archive.index_for_name("encodings/__init__.pyc")?;
    let mut room = Room(MOST);
    let mut modules = Vec::new();
    let mut bundle = Bundle {
        how: How::PythonZip,
        files: Vec::new(),
        packages: Vec::new(),
    };
    for index in 0..archive.len().min(MOST_FILES) {
        let Ok(file) = archive.by_index(index) else {
            continue;
        };
        let Ok(title) = file.name().map(|n| n.replace('\\', "/")) else {
            continue;
        };
        if title.ends_with(".dist-info/METADATA") {
            let content = room.take(file).unwrap_or_default();
            bundle.files.push((title, content));
            continue;
        }
        let Some(module) = title.strip_suffix(".pyc") else {
            continue;
        };
        let module = module.strip_suffix("/__init__").unwrap_or(module);
        let top = module.split('/').next().unwrap_or(module);
        if is_pythons_own(top) {
            continue;
        }
        let module = module.replace('/', ".");
        if let Some(code) = room.take(file) {
            modules.push((module, code));
        }
    }
    sort_python(name, Vec::new(), modules, &mut bundle);
    bundle.holds_something().then_some(bundle)
}

/// The archive with the Python modules: a list, and each module compressed.
fn python_modules(data: &[u8], room: &mut Room) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    if !data.starts_with(b"PYZ\0") {
        return found;
    }
    let list = big(data, 8).and_then(|at| data.get(at..));
    let Some(list) = list.and_then(module_list) else {
        return found;
    };
    for (name, at, size) in list {
        let Some(packed) = part(data, at, size) else {
            continue;
        };
        let top = name.split('.').next().unwrap_or(&name);
        if is_pythons_own(top) {
            continue;
        }
        if let Some(code) = room.take(flate2::read::ZlibDecoder::new(packed)) {
            found.push((name, code));
        }
    }
    found
}

/// One value of Python's own storage format, as far as the list needs it.
enum Value {
    Number(usize),
    Text(String),
    List(Vec<Value>),
    Other,
}

struct Marshal<'a> {
    data: &'a [u8],
    at: usize,
    /// Texts that later values point back to.
    known: Vec<Option<String>>,
}

impl Marshal<'_> {
    fn number(&mut self) -> Option<usize> {
        let number = little(self.data, self.at)?;
        self.at += 4;
        Some(number)
    }

    fn byte(&mut self) -> Option<u8> {
        let byte = *self.data.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        let tag = self.byte()?;
        let place = (tag & 0x80 != 0).then(|| {
            self.known.push(None);
            self.known.len() - 1
        });
        let value = match tag & 0x7f {
            b'i' => Value::Number(self.number()?),
            b'0' | b'N' | b'T' | b'F' => Value::Other,
            kind @ (b'z' | b'Z' | b'a' | b'A' | b'u' | b't' | b's') => {
                let size = match kind {
                    b'z' | b'Z' => usize::from(self.byte()?),
                    _ => self.number()?,
                };
                let text = part(self.data, self.at, size)?;
                self.at += size;
                Value::Text(String::from_utf8_lossy(text).into_owned())
            }
            b'r' => {
                let index = self.number()?;
                match self.known.get(index)? {
                    Some(text) => Value::Text(text.clone()),
                    None => Value::Other,
                }
            }
            kind @ (b')' | b'(' | b'[') if depth < 4 => {
                let count = match kind {
                    b')' => usize::from(self.byte()?),
                    _ => self.number()?,
                };
                let mut list = Vec::new();
                for _ in 0..count {
                    list.push(self.value(depth + 1)?);
                }
                Value::List(list)
            }
            // Pairs up to an empty value.
            b'{' if depth < 4 => {
                let mut list = Vec::new();
                while self.data.get(self.at)? != &b'0' {
                    let pair = vec![self.value(depth + 1)?, self.value(depth + 1)?];
                    list.push(Value::List(pair));
                }
                self.at += 1;
                Value::List(list)
            }
            _ => return None,
        };
        if let (Some(place), Value::Text(text)) = (place, &value) {
            self.known[place] = Some(text.clone());
        }
        Some(value)
    }
}

/// Name, place and size of each module.
fn module_list(data: &[u8]) -> Option<Vec<(String, usize, usize)>> {
    let mut reader = Marshal {
        data,
        at: 0,
        known: Vec::new(),
    };
    let Value::List(all) = reader.value(0)? else {
        return None;
    };
    let one = |entry: Value| {
        let Value::List(pair) = entry else {
            return None;
        };
        let [Value::Text(name), Value::List(rest)] = &pair[..] else {
            return None;
        };
        match rest[..] {
            [_, Value::Number(at), Value::Number(size)] => Some((name.clone(), at, size)),
            _ => None,
        }
    };
    Some(all.into_iter().filter_map(one).take(MOST_FILES).collect())
}

/// The texts in compiled Python code, with a zero after each one.
fn python_texts(code: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < code.len() {
        // The instructions themselves. A text in them would only be chance.
        if code[at] & 0x7f == b's'
            && let Some(size) = little(code, at + 1)
            && part(code, at + 5, size).is_some()
        {
            at += 5 + size;
            continue;
        }
        let found = match code[at] & 0x7f {
            b'z' | b'Z' => code.get(at + 1).map(|n| (at + 2, usize::from(*n))),
            b'a' | b'A' | b'u' | b't' => little(code, at + 1).map(|n| (at + 5, n)),
            _ => None,
        };
        let text = found
            .filter(|(_, size)| (2..200_000).contains(size))
            .and_then(|(start, size)| Some((start + size, part(code, start, size)?)))
            .and_then(|(end, text)| Some((end, std::str::from_utf8(text).ok()?)))
            .filter(|(_, t)| !t.chars().any(|c| c.is_control() && !c.is_whitespace()));
        match text {
            Some((end, text)) => {
                out.extend_from_slice(text.as_bytes());
                out.push(0);
                at = end;
            }
            None => at += 1,
        }
    }
    out
}

fn letters(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Tells the app's own code from the packages it brings along.
fn sort_python(
    name: &str,
    scripts: Vec<(String, Vec<u8>)>,
    modules: Vec<(String, Vec<u8>)>,
    bundle: &mut Bundle,
) {
    let file = name.rsplit('/').next().unwrap_or(name);
    let mut names = vec![letters(file.rsplit_once('.').map_or(file, |f| f.0))];
    names.extend(scripts.iter().map(|s| letters(&s.0)));
    names.retain(|n| n.len() > 2);
    // A short first script only starts the real app, so what it borrows is own code.
    let short: Vec<Vec<u8>> = scripts
        .iter()
        .map(|s| python_texts(&s.1))
        .filter(|texts| texts.len() < 1500)
        .collect();
    let borrowed: Vec<&[u8]> = short.iter().flat_map(|t| t.split(|b| *b == 0)).collect();
    let top = |module: &str| module.split('.').next().unwrap_or(module).to_owned();
    let alike = |package: &str| {
        let plain = letters(package);
        names.iter().any(|n| {
            *n == plain
                || plain.len() > 3 && n.starts_with(&plain)
                || n.len() > 3 && plain.starts_with(n)
        })
    };
    let starts = |package: &str| {
        borrowed.iter().any(|line| {
            line.strip_prefix(package.as_bytes())
                .is_some_and(|rest| rest.is_empty() || rest[0] == b'.')
        })
    };
    let all: BTreeSet<String> = modules.iter().map(|m| top(&m.0)).collect();
    let mut own: Vec<&String> = all.iter().filter(|p| alike(p)).collect();
    if own.is_empty() {
        own = all.iter().filter(|p| starts(p)).collect();
        // A small app that borrows from many others has no package of its own.
        if own.len() > 1 {
            own.clear();
        }
    }
    let is_own = |package: &str| own.iter().any(|o| *o == package);
    let mut packages = BTreeSet::new();
    for (title, code) in scripts {
        bundle
            .files
            .push((format!("{title}.py"), python_texts(&code)));
    }
    for (title, code) in modules {
        let package = top(&title);
        if is_own(&package) {
            let path = title.replace('.', "/");
            bundle
                .files
                .push((format!("{path}.py"), python_texts(&code)));
        } else if !package.starts_with('_') {
            packages.insert(package);
        }
    }
    bundle.packages = packages.into_iter().collect();
}

/// Whether a module is a part of Python itself, or of PyInstaller.
fn is_pythons_own(name: &str) -> bool {
    const OWN: &str = " abc aifc antigravity argparse array ast asynchat asyncio asyncore atexit \
        audioop base64 bdb binascii binhex bisect builtins bz2 cProfile calendar cgi cgitb chunk \
        cmath cmd code codecs codeop collections colorsys compileall concurrent configparser \
        contextlib contextvars copy copyreg crypt csv ctypes curses dataclasses datetime dbm \
        decimal difflib dis distutils doctest email encodings ensurepip enum errno faulthandler \
        fcntl filecmp fileinput fnmatch formatter fractions ftplib functools gc genericpath getopt \
        getpass gettext glob graphlib grp gzip hashlib heapq hmac html http idlelib imaplib imghdr \
        imp importlib inspect io ipaddress itertools json keyword lib2to3 linecache locale logging \
        lzma mailbox mailcap marshal math mimetypes mmap modulefinder msilib msvcrt \
        multiprocessing netrc nntplib nt ntpath nturl2path numbers opcode operator optparse os \
        parser pathlib pdb pickle pickletools pipes pkgutil platform plistlib poplib posix \
        posixpath pprint profile pstats pty pwd py_compile pyclbr pydoc pydoc_data pyexpat queue \
        quopri random re readline reprlib resource rlcompleter runpy sched secrets select \
        selectors shelve shlex shutil signal site smtpd smtplib sndhdr socket socketserver spwd \
        sqlite3 sre_compile sre_constants sre_parse ssl stat statistics string stringprep struct \
        subprocess sunau symbol symtable sys sysconfig syslog tabnanny tarfile telnetlib tempfile \
        termios test textwrap this threading time timeit tkinter token tokenize tomllib trace \
        traceback tracemalloc tty turtle turtledemo types typing unicodedata unittest urllib uu \
        uuid venv warnings wave weakref webbrowser winreg winsound wsgiref xdrlib xml xmlrpc \
        zipapp zipfile zipimport zlib zoneinfo PyInstaller pyimod01_archive pyimod02_importers \
        pyimod03_ctypes pyimod04_pywin32 ";
    OWN.contains(&format!(" {name} "))
}

// ---- Nuitka ----

/// Nuitka turns Python into a normal program. As one file, that program and its
/// libraries are in an archive, among the resources or at the end of the file.
/// Older versions write `KA`, a letter for the kind, and then name, size and
/// contents of each file. Newer ones write all names and sizes first.
fn nuitka(name: &str, data: &[u8]) -> Option<Bundle> {
    let mut files = nuitka_archives(data).into_iter().find_map(nuitka_files)?;
    // The program itself has the name of the app, and the largest text store.
    let plain = |title: &str| letters(title.rsplit_once('.').map_or(title, |t| t.0));
    let file = name.rsplit('/').next().unwrap_or(name);
    let at = files
        .iter()
        .position(|f| plain(&f.0) == plain(file) && f.1.starts_with(b"MZ"))
        .or_else(|| files.iter().position(|f| f.1.starts_with(b"MZ")))?;
    let (title, app) = files.swap_remove(at);
    let mut bundle = Bundle {
        how: How::Nuitka,
        files: Vec::new(),
        packages: Vec::new(),
    };
    let modules = nuitka_modules(&app);
    // The module that starts is the app's own.
    let (scripts, modules) = modules
        .into_iter()
        .filter(|(name, _)| !is_pythons_own(name.split('.').next().unwrap_or(name)))
        .partition(|(name, _)| name == "__main__");
    sort_python(name, scripts, modules, &mut bundle);
    if bundle.files.is_empty() {
        bundle.files.push((title, app));
    }
    let names = files.into_iter().map(|(title, _)| (title, Vec::new()));
    bundle.files.extend(names.take(MOST_FILES));
    Some(bundle)
}

/// How data packed with Zstandard begins.
const SQUEEZED: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// The places where the archive can be.
fn nuitka_archives(data: &[u8]) -> Vec<&[u8]> {
    let program = crate::resources::Program::new(data);
    let inside = program.iter().flat_map(|program| {
        let raw = program.of_kind(10).into_iter();
        raw.filter_map(|(_, entry)| program.in_english(entry))
    });
    let end = signed_end(data).unwrap_or(data.len());
    let attached = end.checked_sub(8).and_then(|end| {
        let start = end.checked_sub(eight(data, end)?)?;
        Some(&data[start..end])
    });
    // The newest versions keep it among the program's fixed values. There the
    // list ends where the squeezed part begins, and its size stands in front.
    let hidden = memmem::find_iter(data, &SQUEEZED)
        .take(50)
        .find_map(|body| {
            // The list ends with the last letter of a name and a zero, both wide.
            let end = part(data, body.checked_sub(4)?, 4)?;
            if end[0] == 0 || end[1..] != [0; 3] {
                return None;
            }
            let list_end = body.checked_sub(16)?;
            (list_end.saturating_sub(1 << 20)..=list_end)
                .rev()
                .find(|start| eight(data, *start) == Some(list_end - start) && *start < list_end)
                .map(|start| &data[start..])
                .filter(|found| has_nuitka_head(found))
        });
    let known = inside.chain(attached).filter(|d| has_nuitka_head(d));
    known.chain(hidden).collect()
}

/// Whether a program carries such an archive, without opening it.
pub fn is_nuitka(data: &[u8]) -> bool {
    !nuitka_archives(data).is_empty()
}

fn has_nuitka_head(data: &[u8]) -> bool {
    if data.starts_with(b"KAX") || data.starts_with(b"KAY") {
        return true;
    }
    let data = data.strip_prefix(b"KAYKAY!").unwrap_or(data);
    let list = eight(data, 0).and_then(|size| part(data, 16, size));
    let fits = |list: &[u8]| {
        [16, 12]
            .iter()
            .any(|head| nuitka_list(list, *head).is_some())
    };
    list.is_some_and(fits)
}

/// Where the program ends and its signature begins.
fn signed_end(data: &[u8]) -> Option<usize> {
    let header = little(data, 60)?;
    let wide = part(data, header + 24, 2)? == [0x0b, 2];
    let place = header + 24 + if wide { 144 } else { 128 };
    little(data, place).filter(|at| *at > 0 && *at <= data.len())
}

fn nuitka_files(data: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let open = |stream: &[u8], room: &mut Room| match stream.starts_with(&SQUEEZED) {
        true => {
            let reader =
                ruzstd::decoding::StreamingDecoder::new_with_max_window_size(stream, 256 << 20)
                    .ok()?;
            room.take(reader)
        }
        false => room.take(stream),
    };
    let mut room = Room(MOST);
    let mut files = Vec::new();
    if data.starts_with(b"KAX") || data.starts_with(b"KAY") && !data.starts_with(b"KAYKAY!") {
        let all = open(&data[3..], &mut room)?;
        // Some versions have a checksum after the size. Only the right way to
        // read the list arrives at its end.
        let read = |gap: usize| {
            let (mut at, mut files) = (0, Vec::new());
            while files.len() < MOST_FILES {
                let title = wide_text(&all, &mut at)?;
                if title.is_empty() {
                    return Some(files);
                }
                let start = at + 8 + gap;
                let size = eight(&all, at)?;
                files.push((title.replace('\\', "/"), part(&all, start, size)?.to_vec()));
                at = start + size;
            }
            Some(files)
        };
        files = read(0).or_else(|| read(4))?;
    } else {
        // Only test versions have this mark.
        let data = data.strip_prefix(b"KAYKAY!").unwrap_or(data);
        let (names, body) = (eight(data, 0)?, eight(data, 8)?);
        let list = part(data, 16, names)?;
        let body = part(data, 16 + names, body)?;
        let entries = [16, 12]
            .into_iter()
            .find_map(|head| nuitka_list(list, head))?;
        let all = open(body, &mut room)?;
        let mut at = 0;
        for (title, size) in entries {
            let Some(content) = part(&all, at, size) else {
                break;
            };
            files.push((title, content.to_vec()));
            at += size;
        }
    }
    (!files.is_empty()).then_some(files)
}

fn likely_name(text: &str) -> bool {
    !text.is_empty() && !text.contains(|c: char| c.is_control() || "<>|*?\"".contains(c))
}

/// A text with two bytes for each letter, up to a zero.
fn wide_text(data: &[u8], at: &mut usize) -> Option<String> {
    let letters = data.get(*at..)?.as_chunks::<2>().0;
    let length = letters.iter().take(4096).position(|l| *l == [0, 0])?;
    *at += length * 2 + 2;
    let letters = letters[..length].iter().map(|l| u16::from_le_bytes(*l));
    Some(String::from_utf16_lossy(&letters.collect::<Vec<_>>()))
}

/// The names and sizes in front of newer archives. `head` is how many bytes
/// stand before each name.
fn nuitka_list(list: &[u8], head: usize) -> Option<Vec<(String, usize)>> {
    let (mut at, mut found) = (0, Vec::new());
    loop {
        let flags = little(list, at)?;
        let size = eight(list, at + head - 8)?;
        at += head;
        let title = wide_text(list, &mut at).filter(|t| likely_name(t))?;
        // 1 is a program, 2 a link and 4 the last one.
        if flags > 7 || size > MOST || found.len() >= MOST_FILES {
            return None;
        }
        if flags & 2 != 0 {
            wide_text(list, &mut at)?;
        }
        found.push((title.replace('\\', "/"), size));
        if flags & 4 != 0 {
            return (at == list.len()).then_some(found);
        }
    }
}

/// The modules in a program made by Nuitka, with their fixed texts. They stand
/// one after the other: a name, a size, and that many bytes.
fn nuitka_modules(app: &[u8]) -> Vec<(String, Vec<u8>)> {
    let module = |at: usize| {
        let name = app.get(at..)?;
        let length = name.iter().take(300).position(|b| *b == 0)?;
        let text = std::str::from_utf8(&name[..length]).ok()?;
        let fits = |c: char| c.is_alphanumeric() || "._-".contains(c);
        let size = little(app, at + length + 1)?;
        let start = at + length + 5;
        let content = part(app, start, size)?;
        text.chars()
            .all(fits)
            .then_some((text, content, start + size))
    };
    // Every app has this one, and it isn't the first.
    let mark = b"__main__\0";
    let (mut best, mut largest) = (Vec::new(), 0);
    for found in memmem::find_iter(app, mark).take(50) {
        let (mut at, mut list) = (found, Vec::new());
        while let Some((name, content, end)) = module(at).filter(|m| !m.0.is_empty()) {
            list.push((name.to_owned(), nuitka_texts(content)));
            at = end;
            if list.len() >= MOST_FILES {
                break;
            }
        }
        // The same word also stands in other places, with nothing behind it.
        if at - found > largest {
            (best, largest) = (list, at - found);
        }
    }
    best
}

/// The texts among a module's fixed values, stored the way `python_texts` reads
/// them. Each begins with `u`, or `a` for a name, and ends with a zero.
fn nuitka_texts(content: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for piece in content.split(|b| *b == 0) {
        let text = piece.iter().enumerate().find_map(|(at, tag)| {
            let text = std::str::from_utf8(&piece[at + 1..]).ok()?;
            let reads = !text.chars().any(|c| c.is_control() && !c.is_whitespace());
            (matches!(tag, b'u' | b'a') && reads && text.len() > 1).then_some(text)
        });
        if let Some(text) = text {
            out.push(b'u');
            out.extend((text.len() as u32).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        }
    }
    out
}

// ---- .NET as one file ----

/// The mark in the program that starts such an app. It is kept in two parts, so
/// that Basira doesn't take itself for one.
static DOTNET_MARK: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
    let [end, start]: [[u8; 16]; 2] = std::hint::black_box([
        [
            0x13, 0xf5, 0xb9, 0xe6, 0xef, 0xae, 0x33, 0x18, 0xee, 0x3b, 0x2d, 0xce, 0x24, 0xb3,
            0x6a, 0xae,
        ],
        [
            0x8b, 0x12, 0x02, 0xb9, 0x6a, 0x61, 0x20, 0x38, 0x72, 0x7b, 0x93, 0x02, 0x14, 0xd7,
            0xa0, 0x32,
        ],
    ]);
    [start, end].concat()
});

/// A text with its length in front, in steps of 7 bits.
fn short_text(data: &[u8], at: &mut usize) -> Option<String> {
    let (mut size, mut shift) = (0usize, 0);
    loop {
        let byte = *data.get(*at)?;
        *at += 1;
        size |= usize::from(byte & 0x7f) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            break;
        }
        if shift > 14 {
            return None;
        }
    }
    let text = part(data, *at, size)?;
    *at += size;
    Some(String::from_utf8_lossy(text).into_owned())
}

fn one_file(name: &str, data: &[u8]) -> Option<Bundle> {
    let mark = memmem::find(data, &DOTNET_MARK)?;
    // Zero in a program that starts an app with separate files.
    let mut at = eight(data, mark.checked_sub(8)?).filter(|at| *at > 0)?;
    let version = little(data, at)?;
    let count = little(data, at + 8)?;
    if !(1..=6).contains(&version) || count > MOST_FILES {
        return None;
    }
    at += 12;
    short_text(data, &mut at)?;
    if version >= 2 {
        // Where two of its lists are, and settings.
        at += 40;
    }
    let mut room = Room(MOST);
    let mut files = Vec::new();
    for _ in 0..count {
        let (start, size) = (eight(data, at)?, eight(data, at + 8)?);
        at += 16;
        let mut packed = 0;
        if version >= 6 {
            packed = eight(data, at)?;
            at += 8;
        }
        at += 1;
        let title = short_text(data, &mut at)?.replace('\\', "/");
        // The parts of .NET itself say nothing about the app.
        if is_dotnets_own(&title) {
            continue;
        }
        let content = match packed {
            0 => part(data, start, size).and_then(|p| room.take(p)),
            _ => part(data, start, packed)
                .and_then(|p| room.take(flate2::read::DeflateDecoder::new(p))),
        };
        files.extend(content.map(|c| (title, c)));
    }
    let (files, packages) = own_libraries(name, files);
    Some(Bundle {
        how: How::OneFileDotnet,
        files,
        packages,
    })
}

type Files = Vec<(String, Vec<u8>)>;

/// Keeps the app's own libraries and gives the names of the others.
fn own_libraries(name: &str, files: Files) -> (Files, Vec<String>) {
    let file = name.rsplit('/').next().unwrap_or(name);
    let main = letters(file.rsplit_once('.').map_or(file, |f| f.0));
    // The list of parts says which ones were made together with the app.
    let list = files.iter().find(|f| f.0.ends_with(".deps.json"));
    let list: Option<serde_json::Value> = list.and_then(|f| serde_json::from_slice(&f.1).ok());
    let mut own: Vec<String> = Vec::new();
    let parts = list.iter().filter_map(|l| l["libraries"].as_object());
    for (id, entry) in parts.flatten() {
        if entry["type"] == "project" {
            own.push(letters(id.split('/').next().unwrap_or(id)));
        }
    }
    let is_own = |title: &str| {
        let title = title.rsplit('/').next().unwrap_or(title);
        let plain = letters(title.rsplit_once('.').map_or(title, |t| t.0));
        own.contains(&plain) || main.len() > 2 && plain.starts_with(&main)
    };
    let (mut kept, mut others) = (Vec::new(), Vec::new());
    for (title, content) in files {
        if !title.to_ascii_lowercase().ends_with(".dll") || is_own(&title) {
            kept.push((title, content));
        } else {
            others.push(title);
        }
    }
    (kept, others)
}

fn is_dotnets_own(name: &str) -> bool {
    const STARTS: [&str; 9] = [
        "system.",
        "microsoft.",
        "presentation",
        "windowsbase",
        "windowsformsintegration",
        "mscorlib",
        "netstandard",
        "uiautomation",
        "reachframework",
    ];
    const NATIVE: [&str; 6] = [
        "coreclr.dll",
        "clrjit.dll",
        "clrgc.dll",
        "hostfxr.dll",
        "hostpolicy.dll",
        "directwriteforwarder.dll",
    ];
    let name = name.to_ascii_lowercase();
    let file = name.rsplit('/').next().unwrap_or(&name);
    file.ends_with(".dll") && STARTS.iter().any(|s| file.starts_with(s))
        || file.ends_with(".resources.dll")
        || NATIVE.contains(&file)
}

// ---- Costura ----

/// Costura keeps compressed libraries among the resources of a .NET program.
pub(crate) fn costura(name: &str, data: &[u8]) -> Option<Bundle> {
    memmem::find(data, b"costura.")?;
    let mut area = structure::dotnet_resources(data)?;
    let mut room = Room(MOST);
    let mut files = Vec::new();
    while let Some(size) = little(area, 0).filter(|s| *s > 0) {
        let Some(content) = part(area, 4, size) else {
            break;
        };
        // A library starts with these two letters, once it is unpacked.
        let mut head = [0; 2];
        let mut stream = flate2::read::DeflateDecoder::new(content);
        if stream.read_exact(&mut head).is_ok()
            && &head == b"MZ"
            && let Some(rest) = room.take(stream)
        {
            let library = [&head[..], &rest].concat();
            let title =
                library_name(&library).unwrap_or_else(|| format!("{}.dll", files.len() + 1));
            // Costura's own part says nothing about the app.
            if !title.eq_ignore_ascii_case("costura.dll") {
                files.push((title, library));
            }
        }
        // Each one starts at a multiple of 8.
        let next = (4 + size).next_multiple_of(8);
        area = area.get(next..).unwrap_or_default();
        if files.len() > MOST_FILES {
            break;
        }
    }
    let (files, packages) = own_libraries(name, files);
    Some(Bundle {
        how: How::Costura,
        files,
        packages,
    })
}

/// The name that a library gives itself.
fn library_name(data: &[u8]) -> Option<String> {
    let info = structure::parse(data)?.version_info;
    let name = info.get("OriginalFilename").or(info.get("InternalName"))?;
    let name = name.trim();
    (!name.is_empty() && !name.contains(['/', '\\'])).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn squeeze(data: &[u8]) -> Vec<u8> {
        let mut out = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
        out.write_all(data).unwrap();
        out.finish().unwrap()
    }

    /// A text as Python stores it.
    fn text(text: &str) -> Vec<u8> {
        [&[b'z' | 0x80, text.len() as u8], text.as_bytes()].concat()
    }

    fn code(texts: &[&str]) -> Vec<u8> {
        // Some instructions first, with something in them that looks like a text.
        let mut out = vec![
            b'c' | 0x80,
            0,
            0,
            0,
            0,
            b's',
            5,
            0,
            0,
            0,
            b'z',
            3,
            b'b',
            b'a',
            b'd',
        ];
        out.extend([b')', texts.len() as u8]);
        texts.iter().for_each(|t| out.extend(text(t)));
        out
    }

    fn modules(list: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = b"PYZ\0\xf3\x0d\x0d\x0a\0\0\0\0\0\0\0\0\0".to_vec();
        let mut table = vec![b'['];
        table.extend((list.len() as u32).to_le_bytes());
        for (name, content) in list {
            let packed = squeeze(content);
            table.extend([b')', 2]);
            table.extend(text(name));
            table.extend([b')', 3, b'i', 0, 0, 0, 0, b'i']);
            table.extend((out.len() as u32).to_le_bytes());
            table.push(b'i');
            table.extend((packed.len() as u32).to_le_bytes());
            out.extend(packed);
        }
        let at = (out.len() as u32).to_be_bytes();
        out[8..12].copy_from_slice(&at);
        out.extend(table);
        out
    }

    /// What PyInstaller puts behind its starter program.
    fn python_app(entries: &[(&str, u8, Vec<u8>)]) -> Vec<u8> {
        let (mut body, mut list) = (Vec::new(), Vec::new());
        for (name, kind, content) in entries {
            let packed = squeeze(content);
            list.extend((18 + name.len() as u32 + 1).to_be_bytes());
            list.extend((body.len() as u32).to_be_bytes());
            list.extend((packed.len() as u32).to_be_bytes());
            list.extend((content.len() as u32).to_be_bytes());
            list.extend([1, *kind]);
            list.extend(name.as_bytes());
            list.push(0);
            body.extend(packed);
        }
        let mut out = b"MZ starter program".to_vec();
        let at = body.len() as u32;
        out.extend(&body);
        out.extend(&list);
        out.extend(PYTHON_MARK);
        out.extend((at + list.len() as u32 + 88).to_be_bytes());
        out.extend(at.to_be_bytes());
        out.extend((list.len() as u32).to_be_bytes());
        out.extend([0; 68]);
        out
    }

    fn wide(text: &str) -> Vec<u8> {
        let letters = text.encode_utf16().chain([0]);
        letters.flat_map(u16::to_le_bytes).collect()
    }

    /// The program inside an app made by Nuitka.
    fn nuitka_app() -> Vec<u8> {
        let mut app = b"MZ code \0release\0__main__\0\0\0\0\0\0\0\0x\xff\xff\xff".to_vec();
        for (name, content) in [
            ("__main__", &b"\x02\0uWater the plants\0agarden\0."[..]),
            ("garden.beds", b"\x01\0uOne bed for each season\0."),
            ("json.decoder", b"\x01\0uPython's own\0."),
        ] {
            app.extend([name.as_bytes(), b"\0"].concat());
            app.extend((content.len() as u32).to_le_bytes());
            app.extend(content);
        }
        app
    }

    fn old_nuitka(checksum: bool) -> Vec<u8> {
        let mut list = Vec::new();
        for (name, content) in [
            ("garden.exe", nuitka_app()),
            ("python313.dll", b"MZ".to_vec()),
        ] {
            list.extend(wide(name));
            list.extend((content.len() as u64).to_le_bytes());
            list.extend(vec![7; if checksum { 4 } else { 0 }]);
            list.extend(content);
        }
        list.extend([0; 2]);
        let mut out = vec![0; 300];
        out[..2].copy_from_slice(b"MZ");
        out[60] = 64;
        let start = out.len();
        out.extend(b"KAY");
        out.extend(squeeze_new(&list));
        out.extend(((out.len() - start) as u64).to_le_bytes());
        out
    }

    fn squeeze_new(data: &[u8]) -> Vec<u8> {
        use ruzstd::encoding::{CompressionLevel, compress_to_vec};
        compress_to_vec(data, CompressionLevel::Uncompressed)
    }

    fn new_nuitka() -> Vec<u8> {
        let (app, mut list) = (nuitka_app(), Vec::new());
        for (flags, name, size) in [(1u32, "garden.dll", app.len()), (4, "python313.dll", 2)] {
            list.extend(flags.to_le_bytes());
            list.extend((size as u64).to_le_bytes());
            list.extend(wide(name));
        }
        let body = squeeze_new(&[&app[..], b"MZ"].concat());
        let mut out = b"MZ other values".to_vec();
        out.extend((list.len() as u64).to_le_bytes());
        out.extend((body.len() as u64).to_le_bytes());
        out.extend([list, body, vec![9; 50]].concat());
        out
    }

    #[test]
    fn nuitka_apps_are_opened() {
        for data in [old_nuitka(false), old_nuitka(true), new_nuitka()] {
            assert!(is_nuitka(&data));
            let bundle = open("garden.exe", &data).unwrap();
            assert_eq!(bundle.how, How::Nuitka);
            let names: Vec<&str> = bundle.files.iter().map(|f| f.0.as_str()).collect();
            assert!(names.contains(&"python313.dll"), "{names:?}");
            let all: Vec<u8> = bundle.files.iter().flat_map(|f| f.1.clone()).collect();
            let has = |text: &str| memmem::find(&all, text.as_bytes()).is_some();
            assert!(has("Water the plants") && !has("Python's own"));
        }
        assert!(!is_nuitka(b"MZ nothing of that kind"));
    }

    #[test]
    fn damaged_nuitka_apps_never_crash() {
        for good in [old_nuitka(true), new_nuitka()] {
            for at in 0..good.len() {
                let _ = open("garden.exe", &good[..at]);
                let mut bad = good.clone();
                bad[at] ^= 0xff;
                let _ = open("garden.exe", &bad);
            }
        }
    }

    fn sample() -> Vec<u8> {
        let own = code(&["Rename all photos in this folder"]);
        python_app(&[
            ("pyiboot01_bootstrap", b's', code(&["not the app's"])),
            (
                "photo_tool",
                b's',
                code(&["core.window", "Welcome to the photo tool"]),
            ),
            ("python313.dll", b'b', b"MZ".to_vec()),
            (
                "PYZ-00.pyz",
                b'z',
                modules(&[
                    ("json.decoder", code(&["Python's own"])),
                    ("requests.api", code(&["made by others"])),
                    ("core.window", own),
                ]),
            ),
        ])
    }

    #[test]
    fn python_apps_are_opened() {
        let bundle = open("photo_tool.exe", &sample()).unwrap();
        assert_eq!(bundle.how, How::PyInstaller);
        let read = |name: &str| {
            let file = bundle.files.iter().find(|f| f.0 == name);
            String::from_utf8(file.unwrap_or_else(|| panic!("{name}")).1.clone()).unwrap()
        };
        assert!(read("photo_tool.py").contains("Welcome to the photo tool"));
        assert_eq!(read("core/window.py"), "Rename all photos in this folder\0");
        assert_eq!(read("python313.dll"), "");
        assert_eq!(bundle.packages, ["requests"]);
        assert_eq!(bundle.files.len(), 3);
    }

    #[test]
    fn python_code_in_a_zip_file_is_read() {
        use std::io::Write;
        let build = |files: &[(&str, Vec<u8>)]| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, data) in files {
                let plain = zip::write::SimpleFileOptions::default();
                zip.start_file(*name, plain).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let files = [
            ("encodings/__init__.pyc", code(&["of Python itself"])),
            ("garden/ui/window.pyc", code(&["Water all trees"])),
            ("garden/__init__.pyc", code(&["Garden"])),
            ("requests/api.pyc", code(&["Sends a request"])),
        ];
        let data = build(&files);
        let bundle = python_zip("Garden.exe", &data).unwrap();
        let names: Vec<&str> = bundle.files.iter().map(|f| &*f.0).collect();
        assert_eq!(names, ["garden/ui/window.py", "garden.py"]);
        assert_eq!(bundle.files[0].1, b"Water all trees\0");
        assert_eq!(bundle.packages, ["requests"]);
        assert!(python_zip("Garden.exe", &build(&files[1..])).is_none());
        (0..data.len()).for_each(|end| drop(python_zip("Garden.exe", &data[..end])));
    }

    /// The program that starts a one-file .NET app, with these files behind it.
    fn dotnet_app(version: u32, files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = vec![0; 8];
        out.extend(DOTNET_MARK.iter());
        let mut places = Vec::new();
        for (_, content) in files {
            let start = out.len() as u64;
            let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
            packed.write_all(content).unwrap();
            let packed = packed.finish().unwrap();
            let used = if version >= 6 { &packed } else { *content };
            out.extend(used);
            places.push((start, content.len() as u64, used.len() as u64));
        }
        let at = out.len() as u64;
        out[..8].copy_from_slice(&at.to_le_bytes());
        out.extend(version.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend((files.len() as u32).to_le_bytes());
        out.extend(b"\x04id12");
        out.extend([0; 40]);
        for ((name, _), (start, size, packed)) in files.iter().zip(places) {
            out.extend(start.to_le_bytes());
            out.extend(size.to_le_bytes());
            if version >= 6 {
                out.extend(packed.to_le_bytes());
            }
            out.push(1);
            out.push(name.len() as u8);
            out.extend(name.as_bytes());
        }
        out
    }

    #[test]
    fn dotnet_apps_in_one_file_are_opened() {
        let list = br#"{"libraries": {"Notes/1.0": {"type": "project"},
            "Paper.Core/1.0": {"type": "project"}, "Json/13.0": {"type": "package"}}}"#;
        for version in [2, 6] {
            let app = dotnet_app(
                version,
                &[
                    ("Notes.dll", b"MZ notes"),
                    ("Paper.Core.dll", b"MZ core"),
                    ("Json.dll", b"MZ json"),
                    ("System.Linq.dll", b"MZ part of .NET"),
                    ("Notes.deps.json", list),
                ],
            );
            let bundle = open("Notes.exe", &app).unwrap();
            assert_eq!(bundle.how, How::OneFileDotnet);
            let names: Vec<&str> = bundle.files.iter().map(|f| &*f.0).collect();
            assert_eq!(names, ["Notes.dll", "Paper.Core.dll", "Notes.deps.json"]);
            assert_eq!(bundle.files[1].1, b"MZ core");
            assert_eq!(bundle.packages, ["Json.dll"]);
        }
    }

    #[test]
    fn damaged_files_are_no_problem() {
        let dotnet = dotnet_app(6, &[("Notes.dll", b"MZ notes"), ("a.json", b"{}")]);
        for good in [sample(), dotnet] {
            for at in 0..good.len() {
                for new in [0, 0x7f, 0xff] {
                    let mut bad = good.clone();
                    bad[at] = new;
                    open("photo_tool.exe", &bad);
                }
                open("photo_tool.exe", &good[..at]);
            }
        }
    }

    #[test]
    fn ordinary_programs_carry_nothing() {
        assert!(open("a.exe", b"MZ nothing here").is_none());
        assert!(open("a.exe", &crate::testfiles::Pe::default().build()).is_none());
    }
}
