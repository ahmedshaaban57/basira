//! Says what kind of file this is and what it was built with. It looks at the
//! bytes and not at the name.

use crate::report::{Format, Identity, Structure};
use memchr::memmem;
use std::borrow::Cow;
use std::sync::LazyLock;

const SCRIPT_EXTENSIONS: &[(&str, &str)] = &[
    ("ps1", "PowerShell script"),
    ("psm1", "PowerShell module"),
    ("bat", "Windows batch file"),
    ("cmd", "Windows batch file"),
    ("vbs", "VBScript"),
    ("vbe", "Encoded VBScript"),
    ("js", "JavaScript"),
    ("jse", "Encoded JavaScript"),
    ("mjs", "JavaScript"),
    ("cjs", "JavaScript"),
    ("wsf", "Windows Script File"),
    ("hta", "HTML application"),
    ("py", "Python script"),
    ("sh", "Shell script"),
    ("pl", "Perl script"),
    ("rb", "Ruby script"),
    ("lua", "Lua script"),
    ("php", "PHP script"),
];

pub fn extension(name: &str) -> String {
    match name.trim_end_matches(['.', ' ']).rsplit_once('.') {
        Some((_, ext)) => ext.to_ascii_lowercase(),
        None => String::new(),
    }
}

pub fn identify(name: &str, data: &[u8], structure: Option<&Structure>) -> Identity {
    let mut identity = Identity {
        format: Format::Other,
        description: String::new(),
        magic: data[..data.len().min(16)]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        mime: infer::get(data).map(|t| t.mime_type().to_owned()),
        arch: structure.and_then(|s| s.arch.clone()),
        is_dotnet: structure.is_some_and(|s| s.is_dotnet),
        is_electron: false,
        is_pyinstaller: false,
        built_with: Vec::new(),
        installer: None,
        opened: None,
        locked: None,
    };
    let (format, description) = detect(name, data, structure, identity.mime.as_deref());
    identity.format = format;
    identity.description = description;

    if format.is_program() {
        identity.is_electron = memmem::find(data, b"app.asar").is_some()
            && memmem::find(data, &ELECTRON_MARK).is_some();
        if !identity.is_electron {
            identity.built_with = built_with(data, structure);
        }
        let appended = structure
            .and_then(|s| s.overlay.as_ref())
            .and_then(|o| data.get(o.offset as usize..))
            .unwrap_or_default();
        // The marker PyInstaller writes at the end of its packed archive.
        identity.is_pyinstaller = memmem::rfind(appended, b"MEI\x0c\x0b\x0a\x0b\x0e").is_some();
        identity.installer = installer(data, appended);
    } else if format == Format::Msi {
        identity.installer = Some("MSI".to_owned());
    } else if format == Format::Zip {
        identity.is_electron = memmem::find(data, b"resources/app.asar").is_some();
    }
    identity
}

/// A setting that only Electron itself reads. Like the marks below it is stored
/// in two pieces, so that Basira doesn't find its own list and mistake itself.
/// `black_box` keeps the compiler from joining the pieces again, and the wrong
/// order keeps them apart when they are stored side by side.
static ELECTRON_MARK: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let [end, start] = std::hint::black_box(["_AS_NODE", "ELECTRON_RUN"]);
    [start, end].concat().into_bytes()
});

/// The name to show, then a text that compilers or frameworks always leave.
static MARKS: LazyLock<Vec<(&str, Vec<u8>)>> = LazyLock::new(|| {
    // The end comes before the start, for the reason given above.
    std::hint::black_box([
        ("Tauri (web pages in a Rust app)", "INTERNALS__", "__TAURI_"),
        ("Qt", "Object@@", ".?AVQ"),
        ("Qt", "Object", "_ZTI7Q"),
        ("wxWidgets", "Window@@", ".?AVwx"),
        (
            "MFC (Microsoft's classic window library)",
            "WinApp@@",
            ".?AVC",
        ),
        ("Go", "buildinf:", "\u{ff} Go "),
        ("Rust", "tc/", "/rus"),
        ("Rust", ".io-", "index.crates"),
        ("Delphi", "\\Delphi", "SOFTWARE\\Borland"),
        ("AutoIt", " AutoIt script", "This is a third-party compiled"),
    ])
    .map(|(name, b, a)| {
        // The one mark that isn't plain text starts with the byte 0xff.
        let mut mark = Vec::new();
        for c in a.chars() {
            match c {
                '\u{ff}' => mark.push(0xff),
                c => mark.push(c as u8),
            }
        }
        mark.extend(b.as_bytes());
        (name, mark)
    })
    .into()
});

/// Whether an Apple program uses one of the system's frameworks.
fn uses(structure: &Structure, framework: &str) -> bool {
    let path = format!("/System/Library/Frameworks/{framework}.framework/");
    structure.libraries.iter().any(|l| l.starts_with(&path))
}

/// Names the tool that locked or packed a Windows program, from the names it
/// gives to the sections. Only for programs that Basira couldn't open.
pub fn locked(structure: &Structure) -> Option<&'static str> {
    let names: Vec<&str> = structure.sections.iter().map(|s| s.name.trim()).collect();
    let has = |start: &str| names.iter().any(|n| n.starts_with(start));
    let blank = names.iter().filter(|n| n.is_empty()).count();
    // The newest Themida leaves most names empty, but keeps the one of its start.
    if has(".themida") || has("Themida") || (blank > 0 && has(".boot") && has(".idata")) {
        return Some("Themida");
    }
    [
        (".winlice", "WinLicense"),
        ("WinLicen", "WinLicense"),
        (".vmp", "VMProtect"),
        (".enigma", "Enigma Protector"),
        (".aspack", "ASPack"),
        (".MPRESS", "MPRESS"),
        ("PEC2", "PECompact"),
        (".nsp", "NsPack"),
        ("petite", "Petite"),
        (".petite", "Petite"),
        ("UPX0", "UPX"),
    ]
    .into_iter()
    .find_map(|(start, name)| has(start).then_some(name))
}

/// Whether ConfuserEx hid the code of a .NET program. It signs its work, and
/// puts what it hides into a part whose name means nothing.
pub fn is_confused(data: &[u8], structure: &Structure) -> bool {
    let usual = |name: &str| name.starts_with('.');
    memmem::find(data, b"ConfusedByAttribute\0").is_some()
        && structure.sections.iter().any(|s| !usual(s.name.trim()))
}

pub fn built_with(data: &[u8], structure: Option<&Structure>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if let Some(s) = structure.filter(|s| s.kind == "mach-o") {
        for (framework, name) in [
            ("AppKit", "AppKit (Apple's classic Mac windows)"),
            ("UIKit", "UIKit (Apple's classic iPhone screens)"),
            ("SwiftUI", "SwiftUI (Apple's newer way to make screens)"),
        ] {
            if uses(s, framework) {
                found.push(name.to_owned());
            }
        }
        let has = |name: &str| s.libraries.iter().any(|l| l.ends_with(name));
        if has("/libswiftCore.dylib") {
            found.push("Swift".to_owned());
        } else if has("/libobjc.A.dylib") {
            found.push("Objective-C".to_owned());
        }
    }
    for (name, mark) in MARKS.iter() {
        if !found.iter().any(|f| f == name) && memmem::find(data, mark).is_some() {
            found.push((*name).to_owned());
        }
    }
    let node = |s: &Structure| s.exports.names.iter().any(|n| n == "napi_create_function");
    if structure.is_some_and(|s| !s.is_library && node(s)) {
        found.push("Node.js or Bun (JavaScript packed in one program)".to_owned());
    }
    found
}

fn installer(data: &[u8], appended: &[u8]) -> Option<String> {
    if memmem::find(appended, b"\xef\xbe\xad\xdeNullsoftInst").is_some() {
        return Some("NSIS".to_owned());
    }
    // Inno keeps its setup data after the program, and names itself in the program.
    if !appended.is_empty() && memmem::find(data, b"Inno Setup").is_some() {
        return Some("Inno Setup".to_owned());
    }
    if !carried_msi(data, appended).is_empty() {
        return Some(CARRIED_MSI.to_owned());
    }
    carried_zip(data, appended).map(|_| CARRIED.to_owned())
}

/// What a setup program is called that only starts an MSI package it holds.
pub const CARRIED_MSI: &str = "MSI package inside";

/// What a program holds as whole files: at its end, and among its resources.
fn carried<'a>(data: &'a [u8], appended: &'a [u8]) -> Vec<&'a [u8]> {
    let mut found = vec![appended];
    if let Some(program) = crate::resources::Program::new(data) {
        let kinds = program.root().map(|root| program.entries(root));
        let items = kinds.into_iter().flatten();
        let items = items.flat_map(|kind| program.entries(kind.1));
        found.extend(items.filter_map(|item| program.in_english(item.1)));
    }
    found
}

/// The MSI packages in a setup program. Some hide them from simple scanners by
/// changing each byte in the same way, which the known start gives away.
pub fn carried_msi<'a>(data: &'a [u8], appended: &'a [u8]) -> Vec<Cow<'a, [u8]>> {
    let open = |file: &'a [u8]| {
        let key = file.first()? ^ OLE[0];
        let start = file.get(..OLE.len())?;
        if !start
            .iter()
            .zip(OLE)
            .all(|(byte, real)| byte ^ key == *real)
        {
            return None;
        }
        let file: Cow<[u8]> = match key {
            0 => file.into(),
            _ => file.iter().map(|b| b ^ key).collect::<Vec<u8>>().into(),
        };
        is_msi(&file).then_some(file)
    };
    carried(data, appended)
        .into_iter()
        .filter_map(open)
        .collect()
}

/// Archives for those packages, when they don't hold their files themselves.
pub fn carried_cabinets<'a>(data: &'a [u8], appended: &'a [u8]) -> Vec<&'a [u8]> {
    let mut all = carried(data, appended);
    all.retain(|file| file.starts_with(b"MSCF\0\0\0\0"));
    all
}

/// What a setup program is called that only holds a ZIP archive.
pub const CARRIED: &str = "ZIP archive inside";

/// The ZIP archive that makes up most of a program, when it holds programs.
/// Small setup programs keep the app that way.
pub fn carried_zip<'a>(data: &'a [u8], appended: &'a [u8]) -> Option<&'a [u8]> {
    let is_most = |zip: &&[u8]| zip.starts_with(b"PK\x03\x04") && zip.len() > data.len() / 2;
    let in_resources = || {
        let program = crate::resources::Program::new(data)?;
        let kinds = program.entries(program.root()?);
        let items = kinds.into_iter().flat_map(|k| program.entries(k.1));
        items
            .filter_map(|i| program.in_english(i.1))
            .find(|item| is_most(item))
    };
    let zip = Some(appended).filter(is_most).or_else(in_resources)?;
    let archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).ok()?;
    let mut names = (0..archive.len().min(5000)).filter_map(|i| archive.name_for_index(i)?.ok());
    // The last one is how Squirrel, a maker of setup files, keeps an app.
    let is_program = |name: &str| {
        [".exe", ".dll", "-full.nupkg"]
            .iter()
            .any(|e| name.ends_with(e))
    };
    names
        .any(|name| is_program(&name.to_ascii_lowercase()))
        .then_some(zip)
}

fn detect(
    name: &str,
    data: &[u8],
    structure: Option<&Structure>,
    mime: Option<&str>,
) -> (Format, String) {
    if let Some(s) = structure {
        let what = if s.is_library { "library" } else { "program" };
        let arch = s.arch.as_deref().unwrap_or("unknown processor");
        return match s.kind.as_str() {
            "pe32" => (Format::Pe32, format!("Windows 32-bit {what} ({arch})")),
            "pe32+" => (Format::Pe32Plus, format!("Windows 64-bit {what} ({arch})")),
            "elf" => (Format::Elf, format!("Linux {what} ({arch})")),
            _ => {
                let system = if uses(s, "UIKit") && !uses(s, "AppKit") {
                    "iPhone or iPad"
                } else {
                    "macOS"
                };
                (Format::MachO, format!("{system} {what} ({arch})"))
            }
        };
    }
    if data.starts_with(b"dex\n") {
        return (Format::Dex, "Android code file (DEX)".into());
    }
    if data.starts_with(b"PK\x03\x04")
        || data.starts_with(b"PK\x05\x06")
        || data.starts_with(b"Cr24")
    {
        return detect_zip(name, data);
    }
    if let Some(what) = crate::unpack::describe(name, data) {
        return (Format::Other, what.into());
    }
    if is_msi(data) {
        return (Format::Msi, "Windows Installer package (MSI)".into());
    }
    if let Some(mime) = mime
        && !mime.starts_with("text/")
    {
        return (Format::Other, format!("Data file ({mime})"));
    }
    if is_text(data) {
        if data.starts_with(b"#!") {
            return (Format::Script, "Script".into());
        }
        let ext = extension(name);
        if let Some((_, label)) = SCRIPT_EXTENSIONS.iter().find(|(e, _)| *e == ext) {
            return (Format::Script, (*label).into());
        }
        return (Format::Text, "Text file".into());
    }
    let description = if data.is_empty() {
        "Empty file"
    } else if data.starts_with(b"MZ") {
        "Damaged or old DOS program"
    } else {
        "Unknown file type"
    };
    (Format::Other, description.into())
}

fn detect_zip(name: &str, data: &[u8]) -> (Format, String) {
    if let Ok(archive) = zip::ZipArchive::new(std::io::Cursor::new(data)) {
        let has = |name| archive.index_for_name(name).is_some();
        if has("AndroidManifest.xml") {
            return (Format::Apk, "Android app (APK)".into());
        }
        if has("BundleConfig.pb") {
            return (Format::Apk, "Android app bundle (AAB)".into());
        }
        let ending = extension(name);
        let any = |fits: fn(&str) -> bool| archive.file_names().flatten().any(|n| fits(&n));
        let kind = match () {
            _ if data.starts_with(b"Cr24") => Some("Browser extension (CRX)"),
            _ if ending == "xpi" => Some("Browser extension (XPI)"),
            _ if ending == "vsix" || has("extension.vsixmanifest") => {
                Some("Extension for VS Code or Visual Studio (VSIX)")
            }
            _ if has("AppxManifest.xml") => Some("Windows app package (MSIX)"),
            _ if has("AppxMetadata/AppxBundleManifest.xml") => {
                Some("Windows app package for several processors (MSIX bundle)")
            }
            _ if any(|n| n.starts_with("Payload/") && n.contains(".app/")) => {
                Some("iPhone or iPad app (IPA)")
            }
            _ if matches!(&*ending, "xapk" | "apks" | "apkm") => {
                Some("Android app in several parts")
            }
            _ if any(|n| !n.contains('/') && n.ends_with(".nuspec")) => {
                Some(".NET package (NuGet)")
            }
            _ if ending == "whl" => Some("Python package (wheel)"),
            _ if has("WEB-INF/web.xml") || ending == "war" => Some("Java web app (WAR)"),
            _ => None,
        };
        if let Some(kind) = kind {
            return (Format::Zip, kind.into());
        }
        if has("META-INF/MANIFEST.MF") {
            return (Format::Zip, "Java archive (JAR, a ZIP file)".into());
        }
        if has("[Content_Types].xml") {
            return (Format::Zip, "Office or package file (a ZIP file)".into());
        }
    }
    (Format::Zip, "ZIP archive".into())
}

/// The start of an OLE container.
const OLE: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";

/// MSI files are OLE containers whose root entry carries the Windows Installer id.
fn is_msi(data: &[u8]) -> bool {
    const MSI_CLSID: &[u8] = b"\x84\x10\x0c\x00\x00\x00\x00\x00\xc0\x00\x00\x00\x00\x00\x00\x46";
    if !data.starts_with(OLE) || data.len() < 512 {
        return false;
    }
    let shift = u16::from_le_bytes([data[30], data[31]]);
    if !(7..=16).contains(&shift) {
        return false;
    }
    let first = u32::from_le_bytes([data[48], data[49], data[50], data[51]]) as u64;
    let clsid = ((first + 1) << shift) as usize + 80;
    data.get(clsid..clsid + 16) == Some(MSI_CLSID)
}

fn is_text(data: &[u8]) -> bool {
    let sample = &data[..data.len().min(8192)];
    if sample.is_empty() {
        return false;
    }
    if sample.starts_with(b"\xff\xfe") || sample.starts_with(b"\xfe\xff") {
        return true;
    }
    let odd = sample
        .iter()
        .filter(|b| **b < 32 && !matches!(**b, b'\t' | b'\n' | b'\r' | 12 | 27))
        .count();
    !sample.contains(&0) && odd * 50 <= sample.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Section;

    fn format_of(name: &str, data: &[u8]) -> Format {
        identify(name, data, None).format
    }

    #[test]
    fn locks_have_names() {
        let with = |names: &[&str]| {
            let section = |name: &&str| Section {
                name: (*name).to_owned(),
                ..Section::default()
            };
            Structure {
                sections: names.iter().map(section).collect(),
                ..Structure::default()
            }
        };
        for (names, lock) in [
            (
                &["", "", ".idata", ".themida", ".boot"][..],
                Some("Themida"),
            ),
            (&["", ".idata", ".boot"], Some("Themida")),
            (&[".text", ".vmp0", ".vmp1"], Some("VMProtect")),
            (&[".text", ".aspack", ".adata"], Some("ASPack")),
            (&[".text", ".rdata", ".data", ".rsrc"], None),
        ] {
            assert_eq!(locked(&with(names)), lock, "{names:?}");
        }
        let mark = b"\0ConfusedByAttribute\0";
        assert!(is_confused(mark, &with(&["\u{1}x!", ".text", ""])));
        assert!(!is_confused(mark, &with(&[".text", ".rsrc"])));
        assert!(!is_confused(b"nothing", &with(&["", ".text"])));
    }

    #[test]
    fn simple_formats() {
        assert_eq!(format_of("a.dex", b"dex\n035\0rest"), Format::Dex);
        assert_eq!(format_of("a.ps1", b"Write-Host hi"), Format::Script);
        assert_eq!(format_of("run", b"#!/bin/sh\necho hi"), Format::Script);
        assert_eq!(format_of("a.txt", b"hello"), Format::Text);
        assert_eq!(format_of("a.bin", b"\x00\x01\x02\x03"), Format::Other);
        assert_eq!(format_of("a.png", b"\x89PNG\r\n\x1a\n\0\0"), Format::Other);
        assert_eq!(identify("a", b"\x01\xab", None).magic, "01ab");
    }

    #[test]
    fn msi_packages_in_setup_programs_are_found() {
        let mut msi = vec![1u8; 2048];
        msi[..8].copy_from_slice(OLE);
        (msi[30], msi[31]) = (9, 0);
        msi[48..52].copy_from_slice(&[1, 0, 0, 0]);
        msi[1024 + 80..1024 + 96]
            .copy_from_slice(b"\x84\x10\x0c\x00\x00\x00\x00\x00\xc0\x00\x00\x00\x00\x00\x00\x46");
        let hidden: Vec<u8> = msi.iter().map(|b| b ^ 0xff).collect();
        for file in [&msi, &hidden] {
            let found = carried_msi(b"", file);
            assert!(found.len() == 1 && *found[0] == *msi);
            (0..file.len()).for_each(|end| drop(carried_msi(b"", &file[..end])));
        }
        // A document is no setup, however it is hidden.
        msi[1024 + 80] = 0;
        assert!(carried_msi(b"", &msi).is_empty());
        assert!(carried_msi(b"", b"").is_empty());
        assert_eq!(carried_cabinets(b"", b"MSCF\0\0\0\0 and more").len(), 1);
    }

    #[test]
    fn msi_needs_the_installer_id_not_just_ole() {
        let mut ole = vec![0u8; 2048];
        ole[..8].copy_from_slice(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1");
        ole[30] = 9;
        ole[48] = 1;
        assert_ne!(format_of("a.doc", &ole), Format::Msi);
        ole[1024 + 80..1024 + 96]
            .copy_from_slice(b"\x84\x10\x0c\x00\x00\x00\x00\x00\xc0\x00\x00\x00\x00\x00\x00\x46");
        let id = identify("a.msi", &ole, None);
        assert_eq!(id.format, Format::Msi);
        assert_eq!(id.installer.as_deref(), Some("MSI"));
    }

    #[test]
    fn languages_and_frameworks_leave_marks() {
        let with = |text: &[u8]| {
            let data = crate::testfiles::Pe {
                text,
                ..Default::default()
            }
            .build();
            let structure = crate::structure::parse(&data);
            identify("a.exe", &data, structure.as_ref())
        };
        assert_eq!(with(b"\xff Go buildinf:\x08").built_with, ["Go"]);
        assert_eq!(with(b".?AVQObject@@").built_with, ["Qt"]);
        let tauri = with(b"__TAURI_INTERNALS__ /rustc/0123/library app.asar Electron");
        assert_eq!(
            tauri.built_with,
            ["Tauri (web pages in a Rust app)", "Rust"]
        );
        // Only naming Electron and its archive doesn't make it an Electron app.
        assert!(!tauri.is_electron);
        assert!(with(b"app.asar ELECTRON_RUN_AS_NODE").is_electron);
        assert!(with(b"plain").built_with.is_empty());
    }

    #[test]
    fn extensions() {
        assert_eq!(extension("A.B.EXE"), "exe");
        assert_eq!(extension("trick.exe. "), "exe");
        assert_eq!(extension("none"), "");
    }
}
