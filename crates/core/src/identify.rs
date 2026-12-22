use crate::report::{Format, Identity, Structure};
use memchr::memmem;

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
        installer: None,
    };
    let (format, description) = detect(name, data, structure, identity.mime.as_deref());
    identity.format = format;
    identity.description = description;

    if format.is_program() {
        identity.is_electron =
            memmem::find(data, b"app.asar").is_some() && memmem::find(data, b"Electron").is_some();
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

fn installer(data: &[u8], appended: &[u8]) -> Option<String> {
    if memmem::find(appended, b"\xef\xbe\xad\xdeNullsoftInst").is_some() {
        return Some("NSIS".to_owned());
    }
    // Inno keeps its setup data after the program, and names itself in the program.
    if !appended.is_empty() && memmem::find(data, b"Inno Setup").is_some() {
        return Some("Inno Setup".to_owned());
    }
    None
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
            _ => (Format::MachO, format!("macOS {what} ({arch})")),
        };
    }
    if data.starts_with(b"dex\n") {
        return (Format::Dex, "Android code file (DEX)".into());
    }
    if data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06") {
        return detect_zip(data);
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

fn detect_zip(data: &[u8]) -> (Format, String) {
    if let Ok(archive) = zip::ZipArchive::new(std::io::Cursor::new(data)) {
        let has = |name| archive.index_for_name(name).is_some();
        if has("AndroidManifest.xml") {
            return (Format::Apk, "Android app (APK)".into());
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

/// MSI files are OLE containers whose root entry carries the Windows Installer id.
fn is_msi(data: &[u8]) -> bool {
    const OLE: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";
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

    fn format_of(name: &str, data: &[u8]) -> Format {
        identify(name, data, None).format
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
    fn extensions() {
        assert_eq!(extension("A.B.EXE"), "exe");
        assert_eq!(extension("trick.exe. "), "exe");
        assert_eq!(extension("none"), "");
    }
}
