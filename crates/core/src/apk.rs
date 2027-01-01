//! A quick look inside an Android app: its manifest, code files and native libraries.

use crate::report::Apk;
use std::io::{Cursor, Read};
use zip::ZipArchive;

/// A real manifest is far smaller. This stops a zip bomb from filling memory.
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;
const MAX_NAMES: usize = 5000;

pub fn peek(data: &[u8]) -> Apk {
    let mut apk = Apk::default();
    let mut archive = match ZipArchive::new(Cursor::new(data)) {
        Ok(archive) => archive,
        Err(error) => {
            apk.warnings
                .push(format!("The app package could not be opened: {error}"));
            return apk;
        }
    };
    // An app bundle (AAB) keeps the same things in a folder for each part.
    let is_bundle = archive.index_for_name("BundleConfig.pb").is_some();
    for name in archive.file_names().flatten() {
        let name = match name.split_once('/') {
            Some((_, rest)) if is_bundle => rest.strip_prefix("dex/").unwrap_or(rest).to_owned(),
            _ => name.into_owned(),
        };
        let is_dex = name
            .strip_prefix("classes")
            .and_then(|n| n.strip_suffix(".dex"))
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
        if is_dex {
            apk.dex_count += 1;
        } else if name.starts_with("lib/")
            && name.ends_with(".so")
            && apk.native_libs.len() < MAX_NAMES
        {
            apk.native_libs.push(name);
        }
    }
    apk.native_libs.sort();

    let mut manifest = Vec::new();
    let place = match is_bundle {
        true => "base/manifest/AndroidManifest.xml",
        false => "AndroidManifest.xml",
    };
    let read = archive
        .by_name(place)
        .map_err(|e| e.to_string())
        .and_then(|file| {
            file.take(MAX_MANIFEST)
                .read_to_end(&mut manifest)
                .map_err(|e| e.to_string())
        });
    if let Err(error) = read {
        apk.warnings
            .push(format!("The manifest could not be read: {error}"));
    } else if match is_bundle {
        true => bundle_manifest(&manifest, &mut apk, 0).is_none() || apk.package.is_none(),
        false => read_manifest(&manifest, &mut apk).is_none(),
    } {
        apk.warnings.push(
            "The manifest is damaged or in an unknown layout, so details may be missing.".into(),
        );
    }
    apk
}

/// The fields of one message in Google's protobuf format. Numbers are left out,
/// because nothing here needs them.
struct Fields<'a>(&'a [u8]);

impl<'a> Iterator for Fields<'a> {
    type Item = (u64, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let key = self.number()?;
            let size = match key & 7 {
                0 => {
                    self.number()?;
                    continue;
                }
                1 => 8,
                2 => usize::try_from(self.number()?).ok()?,
                5 => 4,
                _ => return None,
            };
            let content = self.0.get(..size)?;
            self.0 = &self.0[size..];
            if key & 7 == 2 {
                return Some((key >> 3, content));
            }
        }
    }
}

impl Fields<'_> {
    fn number(&mut self) -> Option<u64> {
        let mut number = 0;
        for step in 0..10 {
            let (byte, rest) = self.0.split_first()?;
            self.0 = rest;
            number |= u64::from(byte & 0x7f) << (7 * step).min(63);
            if byte & 0x80 == 0 {
                return Some(number);
            }
        }
        None
    }
}

/// The text of the first field with this number.
fn field(message: &[u8], number: u64) -> Option<String> {
    let found = Fields(message).find(|f| f.0 == number)?.1;
    Some(String::from_utf8_lossy(found).into_owned())
}

/// An app bundle writes its manifest in Google's protobuf format. The numbers
/// come from `Resources.proto` of Android's own tools.
fn bundle_manifest(node: &[u8], apk: &mut Apk, depth: usize) -> Option<()> {
    if depth > 50 {
        return None;
    }
    let element = Fields(node).find(|f| f.0 == 1)?.1;
    let tag = field(element, 3)?;
    let mut attributes = Vec::new();
    for (number, content) in Fields(element) {
        if number == 4 {
            let text = field(content, 3).unwrap_or_default();
            attributes.push((field(content, 2)?, text));
        }
    }
    note(&tag, &attributes, apk);
    for (_, child) in Fields(element).filter(|f| f.0 == 5) {
        // Spaces between the elements have no element inside.
        bundle_manifest(child, apk, depth + 1);
    }
    Some(())
}

/// The libraries in an app bundle's own list, each as `group:name version`.
pub fn bundle_libraries(data: &[u8]) -> Vec<String> {
    let libraries = Fields(data).filter(|f| f.0 == 1);
    let maven = libraries.filter_map(|(_, library)| {
        let maven = Fields(library).find(|f| f.0 == 1)?.1;
        let (group, name) = (field(maven, 1)?, field(maven, 2)?);
        let version = field(maven, 5).unwrap_or_default();
        Some(format!("{group}:{name} {version}"))
    });
    maven.take(MAX_NAMES).collect()
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

const NO_STRING: u32 = u32::MAX;

/// Android's binary XML: a list of chunks, each with a type, header size and total size.
fn read_manifest(data: &[u8], apk: &mut Apk) -> Option<()> {
    if u16_at(data, 0)? != 0x0003 {
        return None;
    }
    let mut strings: Vec<String> = Vec::new();
    let mut attribute_ids: &[u8] = &[];
    let mut at = u16_at(data, 2)? as usize;
    while at < data.len() {
        let kind = u16_at(data, at)?;
        let header = u16_at(data, at + 2)? as usize;
        let size = u32_at(data, at + 4)? as usize;
        let chunk = data.get(at..at.checked_add(size)?)?;
        if size < 8 || header > size {
            return None;
        }
        match kind {
            0x0001 => strings = string_pool(chunk)?,
            0x0180 => attribute_ids = &chunk[header..],
            0x0102 => element(&chunk[header..], &strings, attribute_ids, apk)?,
            _ => {}
        }
        at += size;
    }
    Some(())
}

fn string_pool(chunk: &[u8]) -> Option<Vec<String>> {
    let count = u32_at(chunk, 8)? as usize;
    let utf8 = u32_at(chunk, 16)? & 0x100 != 0;
    let start = u32_at(chunk, 20)? as usize;
    // Each string needs a 4-byte offset, which bounds a made-up count.
    if count > chunk.len() / 4 {
        return None;
    }
    (0..count)
        .map(|i| {
            let at = start.checked_add(u32_at(chunk, 28 + i * 4)? as usize)?;
            // One unreadable string should not lose the others.
            Some(pool_string(chunk, at, utf8).unwrap_or_default())
        })
        .collect()
}

fn pool_string(chunk: &[u8], mut at: usize, utf8: bool) -> Option<String> {
    if utf8 {
        // Two lengths, characters then bytes, each one or two bytes long.
        let mut length = 0;
        for _ in 0..2 {
            let first = *chunk.get(at)? as usize;
            at += 1;
            length = first;
            if first & 0x80 != 0 {
                length = (first & 0x7f) << 8 | *chunk.get(at)? as usize;
                at += 1;
            }
        }
        let bytes = chunk.get(at..at + length)?;
        return Some(String::from_utf8_lossy(bytes).into_owned());
    }
    let mut length = u16_at(chunk, at)? as usize;
    at += 2;
    if length & 0x8000 != 0 {
        length = (length & 0x7fff) << 16 | u16_at(chunk, at)? as usize;
        at += 2;
    }
    let units: Vec<u16> = chunk
        .get(at..at.checked_add(length * 2)?)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// Android's fixed numbers for the attributes Basira reads. Some tools blank out
/// attribute names, but these numbers must stay for the app to install.
fn attribute_name(id: u32) -> Option<&'static str> {
    Some(match id {
        0x0101_0003 => "name",
        0x0101_021b => "versionCode",
        0x0101_021c => "versionName",
        0x0101_020c => "minSdkVersion",
        0x0101_0270 => "targetSdkVersion",
        _ => return None,
    })
}

fn element(body: &[u8], strings: &[String], ids: &[u8], apk: &mut Apk) -> Option<()> {
    let string = |index: u32| strings.get(index as usize).map(String::as_str);
    let tag = string(u32_at(body, 4)?)?;
    let first = u16_at(body, 8)? as usize;
    let step = u16_at(body, 10)? as usize;
    let count = u16_at(body, 12)? as usize;
    let mut attributes = Vec::new();
    for i in 0..count {
        let a = first + i * step;
        let name_index = u32_at(body, a + 4)?;
        let name = u32_at(ids, (name_index as usize).saturating_mul(4))
            .and_then(attribute_name)
            .or_else(|| string(name_index))
            .unwrap_or("");
        let (raw, kind, value) = (
            u32_at(body, a + 8)?,
            *body.get(a + 15)?,
            u32_at(body, a + 16)?,
        );
        let text = if raw != NO_STRING {
            string(raw).unwrap_or("").to_owned()
        } else {
            match kind {
                0x03 => string(value).unwrap_or("").to_owned(),
                0x01 => format!("@0x{value:08x}"),
                _ => value.to_string(),
            }
        };
        attributes.push((name, text));
    }
    note(tag, &attributes, apk);
    Some(())
}

/// Keeps what one element of the manifest says.
fn note<S: AsRef<str>>(tag: &str, attributes: &[(S, String)], apk: &mut Apk) {
    let get = |wanted: &str| {
        attributes
            .iter()
            .find(|(name, _)| name.as_ref() == wanted)
            .map(|(_, text)| text.clone())
    };
    match tag {
        "manifest" => {
            apk.package = get("package");
            apk.version_name = get("versionName");
            apk.version_code = get("versionCode");
        }
        "uses-sdk" => {
            apk.min_sdk = get("minSdkVersion");
            apk.target_sdk = get("targetSdkVersion");
        }
        _ => {
            let list = match tag {
                "uses-permission" | "uses-permission-sdk-23" => &mut apk.permissions,
                "activity" => &mut apk.activities,
                "service" => &mut apk.services,
                "receiver" => &mut apk.receivers,
                "provider" => &mut apk.providers,
                _ => return,
            };
            if let Some(name) = get("name")
                && list.len() < MAX_NAMES
                && !list.contains(&name)
            {
                list.push(name);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    enum Value {
        Text(&'static str),
        Number(u32),
    }

    /// Builds a binary manifest. With `blank_names`, attribute names are left empty
    /// and only Android's attribute numbers remain, as some protected apps do.
    fn manifest(blank_names: bool, utf8: bool) -> Vec<u8> {
        use Value::*;
        let known = [
            ("name", 0x0101_0003u32),
            ("versionCode", 0x0101_021b),
            ("versionName", 0x0101_021c),
            ("minSdkVersion", 0x0101_020c),
            ("targetSdkVersion", 0x0101_0270),
        ];
        let elements: &[(&str, &[(&str, Value)])] = &[
            (
                "manifest",
                &[
                    ("versionCode", Number(42)),
                    ("versionName", Text("1.2.3")),
                    ("package", Text("com.example.demo")),
                ],
            ),
            (
                "uses-sdk",
                &[
                    ("minSdkVersion", Number(24)),
                    ("targetSdkVersion", Number(35)),
                ],
            ),
            (
                "uses-permission",
                &[("name", Text("android.permission.INTERNET"))],
            ),
            (
                "uses-permission",
                &[("name", Text("android.permission.SEND_SMS"))],
            ),
            ("activity", &[("name", Text(".MainActivity"))]),
            ("service", &[("name", Text(".SyncService"))]),
        ];
        let mut pool: Vec<&str> = known.iter().map(|k| k.0).collect();
        let mut index = |text: &'static str| match pool.iter().position(|p| *p == text) {
            Some(i) => i as u32,
            None => {
                pool.push(text);
                pool.len() as u32 - 1
            }
        };
        let mut body = Vec::new();
        for (tag, attributes) in elements {
            let mut e = Vec::new();
            for word in [
                0x0010_0102u32,
                36 + 20 * attributes.len() as u32,
                1,
                NO_STRING,
            ] {
                e.extend(word.to_le_bytes());
            }
            e.extend(NO_STRING.to_le_bytes());
            e.extend(index(tag).to_le_bytes());
            for half in [20u16, 20, attributes.len() as u16, 0, 0, 0] {
                e.extend(half.to_le_bytes());
            }
            for (name, value) in *attributes {
                let (raw, kind, data) = match value {
                    Text(t) => (index(t), 3u8, index(t)),
                    Number(n) => (NO_STRING, 0x10, *n),
                };
                e.extend(NO_STRING.to_le_bytes());
                e.extend(index(name).to_le_bytes());
                e.extend(raw.to_le_bytes());
                e.extend([8, 0, 0, kind]);
                e.extend(data.to_le_bytes());
            }
            body.extend(e);
        }

        let (mut offsets, mut texts) = (Vec::new(), Vec::new());
        for (i, text) in pool.iter().enumerate() {
            let text = if blank_names && i < known.len() {
                ""
            } else {
                text
            };
            offsets.extend((texts.len() as u32).to_le_bytes());
            if utf8 {
                texts.extend([text.len() as u8, text.len() as u8]);
                texts.extend(text.as_bytes());
                texts.push(0);
            } else {
                texts.extend((text.len() as u16).to_le_bytes());
                texts.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
                texts.extend([0, 0]);
            }
        }
        texts.resize(texts.len().div_ceil(4) * 4, 0);
        let start = 28 + offsets.len() as u32;
        let mut out = Vec::new();
        for word in [
            0x001c_0001,
            start + texts.len() as u32,
            pool.len() as u32,
            0,
            if utf8 { 0x100 } else { 0 },
            start,
            0,
        ] {
            out.extend(word.to_le_bytes());
        }
        out.extend(offsets);
        out.extend(texts);
        out.extend(0x0008_0180u32.to_le_bytes());
        out.extend((8 + 4 * known.len() as u32).to_le_bytes());
        out.extend(known.iter().flat_map(|k| k.1.to_le_bytes()));
        out.extend(body);
        let mut file = 0x0008_0003u32.to_le_bytes().to_vec();
        file.extend((out.len() as u32 + 8).to_le_bytes());
        file.extend(out);
        file
    }

    pub fn sample(manifest: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [
            ("AndroidManifest.xml", manifest),
            ("classes.dex", b"dex\n035\0"),
            ("classes2.dex", b"dex\n035\0"),
            ("classes-notes.dex", b"no"),
            ("lib/arm64-v8a/libdemo.so", b"\x7fELF"),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    pub fn demo() -> Vec<u8> {
        sample(&manifest(false, true))
    }

    #[test]
    fn manifest_details_are_read_in_every_layout() {
        for (blank_names, utf8) in [(false, false), (false, true), (true, true)] {
            let apk = peek(&sample(&manifest(blank_names, utf8)));
            assert_eq!(apk.warnings, [""; 0]);
            assert_eq!(apk.package.as_deref(), Some("com.example.demo"));
            assert_eq!(apk.version_name.as_deref(), Some("1.2.3"));
            assert_eq!(apk.version_code.as_deref(), Some("42"));
            assert_eq!(apk.min_sdk.as_deref(), Some("24"));
            assert_eq!(apk.target_sdk.as_deref(), Some("35"));
            assert_eq!(
                apk.permissions,
                ["android.permission.INTERNET", "android.permission.SEND_SMS"]
            );
            assert_eq!(apk.activities, [".MainActivity"]);
            assert_eq!(apk.services, [".SyncService"]);
            assert_eq!(apk.dex_count, 2);
            assert_eq!(apk.native_libs, ["lib/arm64-v8a/libdemo.so"]);
        }
    }

    fn pb(number: u8, content: &[u8]) -> Vec<u8> {
        assert!(content.len() < 1 << 14);
        let size = [content.len() as u8 | 0x80, (content.len() >> 7) as u8];
        [&[number << 3 | 2][..], &size, content].concat()
    }

    fn pb_node(tag: &str, attributes: &[(&str, &str)], children: &[Vec<u8>]) -> Vec<u8> {
        let mut element = pb(3, tag.as_bytes());
        for (name, value) in attributes {
            let both = [pb(2, name.as_bytes()), pb(3, value.as_bytes()), vec![40, 7]].concat();
            element.extend(pb(4, &both));
        }
        children.iter().for_each(|c| element.extend(pb(5, c)));
        pb(1, &element)
    }

    #[test]
    fn app_bundles_are_read_too() {
        let manifest = pb_node(
            "manifest",
            &[("package", "com.example.demo"), ("versionName", "1.2.3")],
            &[
                pb(2, b"  "),
                pb_node(
                    "uses-permission",
                    &[("name", "android.permission.CAMERA")],
                    &[],
                ),
                pb_node(
                    "application",
                    &[],
                    &[pb_node("activity", &[("name", ".Main")], &[])],
                ),
            ],
        );
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [
            ("BundleConfig.pb", &b""[..]),
            ("base/manifest/AndroidManifest.xml", &manifest),
            ("base/dex/classes.dex", b"dex\n035\0"),
            ("base/lib/arm64-v8a/libdemo.so", b"\x7fELF"),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content).unwrap();
        }
        let data = zip.finish().unwrap().into_inner();
        let report = crate::analyze_bytes("demo.aab", &data, &crate::Options::default());
        assert_eq!(report.identity.format, crate::report::Format::Apk);
        let apk = report.apk.unwrap();
        assert_eq!(apk.warnings, [""; 0]);
        assert_eq!(apk.package.as_deref(), Some("com.example.demo"));
        assert_eq!(apk.version_name.as_deref(), Some("1.2.3"));
        assert_eq!(apk.permissions, ["android.permission.CAMERA"]);
        assert_eq!(apk.activities, [".Main"]);
        assert_eq!(apk.native_libs, ["lib/arm64-v8a/libdemo.so"]);
        assert_eq!(apk.dex_count, 1);
        for end in 0..manifest.len() {
            bundle_manifest(&manifest[..end], &mut Apk::default(), 0);
        }
    }

    #[test]
    fn an_app_bundle_names_its_libraries() {
        let maven = [
            pb(1, b"androidx.room"),
            pb(2, b"room-runtime"),
            pb(5, b"2.8.4"),
        ]
        .concat();
        let list = pb(1, &pb(1, &maven));
        assert_eq!(
            bundle_libraries(&list),
            ["androidx.room:room-runtime 2.8.4"]
        );
    }

    #[test]
    fn damaged_manifests_give_a_warning_not_a_crash() {
        let good = manifest(false, true);
        for end in 0..good.len() {
            read_manifest(&good[..end], &mut Apk::default());
        }
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] = 0xff;
            read_manifest(&bad, &mut Apk::default());
        }
        assert_eq!(peek(&sample(b"<manifest/>")).warnings.len(), 1);
        assert_eq!(peek(b"PK\x03\x04junk").warnings.len(), 1);
    }
}
