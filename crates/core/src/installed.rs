//! The apps installed on this computer, and the folder of each one. Windows
//! keeps the list; Basira only reads it.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    /// What to study.
    pub folder: PathBuf,
}

/// Installed apps by name. With a text, only those with all its words.
pub fn apps(wanted: &str) -> Vec<App> {
    pick(all(), wanted)
}

fn pick(found: Vec<App>, wanted: &str) -> Vec<App> {
    let wanted = wanted.to_lowercase();
    let mut folders: HashMap<String, App> = HashMap::new();
    for app in found {
        let key = app.folder.to_string_lossy().to_lowercase();
        let key = key.trim_end_matches(['\\', '/']).to_owned();
        match folders.get_mut(&key) {
            // One app can be listed once for each language. The shortest name
            // is the one without the language.
            Some(known) if app.name.len() < known.name.len() => *known = app,
            Some(_) => {}
            None => {
                folders.insert(key, app);
            }
        }
    }
    let mut apps: Vec<App> = folders
        .into_values()
        .filter(|app| {
            let maker = app.publisher.as_deref().unwrap_or_default();
            let text = format!("{} {maker}", app.name).to_lowercase();
            wanted.split_whitespace().all(|word| text.contains(word))
        })
        .collect();
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.folder.clone()));
    apps
}

/// The app's own folder, from what its setup program told Windows.
fn folder(location: &str, icon: &str) -> Option<PathBuf> {
    let location = location.trim().trim_matches('"');
    if !location.is_empty() && is_own(Path::new(location)) {
        return Some(location.into());
    }
    // `"C:\Notes\bin\notes.exe",0`
    let icon = icon.trim();
    let icon =
        icon.rsplit_once(',')
            .map_or(icon, |(path, number)| match number.trim().parse::<i32>() {
                Ok(_) => path,
                Err(_) => icon,
            });
    let mut folder = Path::new(icon.trim_matches('"')).parent()?;
    let name = |f: &Path| f.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let parts = [
        "bin",
        "uninstall",
        "uninst",
        ".install4j",
        "_uninst",
        "appx",
        "contextmenu",
        "assets",
    ];
    while parts.contains(&&*name(folder)?) {
        folder = folder.parent()?;
    }
    is_own(folder).then(|| folder.to_owned())
}

/// The program at the start of a command: `"C:\Notes\uninst.exe" /S`.
#[cfg(any(windows, test))]
fn program_in(command: &str) -> Option<&str> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split('"').next();
    }
    let end = command.to_ascii_lowercase().find(".exe")? + 4;
    command.get(..end)
}

/// `{23170F69-40C1-2702-2606-000001000000}` as Windows Installer writes it in
/// its own lists: the letters of each part run backwards.
#[cfg(any(windows, test))]
fn packed(id: &str) -> Option<String> {
    let id = id.strip_prefix('{')?.strip_suffix('}')?;
    let letters: Vec<char> = id.chars().filter(|c| *c != '-').collect();
    if letters.len() != 32 || !letters.iter().all(char::is_ascii_hexdigit) {
        return None;
    }
    let mut out = String::new();
    let mut from = 0;
    for length in [8, 4, 4, 2, 2, 2, 2, 2, 2, 2, 2] {
        out.extend(letters[from..from + length].iter().rev());
        from += length;
    }
    Some(out.to_uppercase())
}

/// The parts that a feature of an app is made of, as `packed` writes them.
/// Windows Installer keeps each as 20 letters, and then the feature above it.
#[cfg(any(windows, test))]
fn parts(feature: &str) -> Vec<String> {
    const LETTERS: &[u8] =
        b"!$%&'()*+,-.0123456789=?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_`abcdefghijklmnopqrstuvwxyz{}~";
    let list = feature.split('\u{2}').next().unwrap_or_default();
    let part = |letters: &[u8]| {
        let mut out = String::new();
        for five in letters.chunks(5) {
            let mut number = 0_u32;
            for letter in five.iter().rev() {
                let digit = LETTERS.iter().position(|l| l == letter)? as u32;
                number = number.checked_mul(85)?.checked_add(digit)?;
            }
            for byte in number.to_le_bytes() {
                out += &format!("{:X}{:X}", byte & 15, byte >> 4);
            }
        }
        Some(out)
    };
    list.as_bytes()
        .as_chunks::<20>()
        .0
        .iter()
        .filter_map(|letters| part(letters))
        .collect()
}

/// Where a setup that says nothing at all usually puts an app of this name.
#[cfg(windows)]
fn usual_folder(name: &str) -> Option<PathBuf> {
    if name.contains(['\\', '/', ':']) || name.starts_with('.') {
        return None;
    }
    let roots = [
        ("ProgramFiles", ""),
        ("ProgramFiles(x86)", ""),
        ("LOCALAPPDATA", "Programs"),
    ];
    roots.iter().find_map(|(root, inside)| {
        let folder = PathBuf::from(std::env::var_os(root)?)
            .join(inside)
            .join(name);
        let is_program = |e: std::fs::DirEntry| {
            let file = e.file_name().to_string_lossy().to_lowercase();
            file.ends_with(".exe")
        };
        let holds = |folder: PathBuf| {
            let files = std::fs::read_dir(folder);
            files.is_ok_and(|files| files.flatten().any(is_program))
        };
        (is_own(&folder) && (holds(folder.clone()) || holds(folder.join("bin")))).then_some(folder)
    })
}

/// The main folder among those that hold an app's programs.
#[cfg(any(windows, test))]
fn main_folder(programs: &[String]) -> Option<PathBuf> {
    let mut folders: Vec<PathBuf> = programs.iter().filter_map(|p| folder("", p)).collect();
    folders.sort_by_cached_key(|f| (f.components().count(), f.as_os_str().len(), f.clone()));
    folders.into_iter().next()
}

/// Whether a folder belongs to one app, and not to Windows or to many.
fn is_own(folder: &Path) -> bool {
    let text = folder.to_string_lossy().to_lowercase().replace('/', "\\");
    let text = text.trim_end_matches('\\');
    let parts: Vec<&str> = text.split('\\').collect();
    let shared = [
        "program files",
        "program files (x86)",
        "programdata",
        "common files",
        "programs",
        "local",
        "roaming",
        "users",
        "downloads",
        "desktop",
        "documents",
        "temp",
    ];
    folder.is_absolute()
        && parts.len() > 1
        && parts.get(1) != Some(&"windows")
        // Copies of setup programs.
        && !parts.contains(&"package cache")
        && !parts.contains(&"installer2")
        && !parts.contains(&"installshield installation information")
        && !parts.last().is_some_and(|last| shared.contains(last))
        && folder.is_dir()
}

#[cfg(not(windows))]
fn all() -> Vec<App> {
    Vec::new()
}

#[cfg(windows)]
fn each<T>(root: &Key, path: &str, mut read: impl FnMut(&str, &Key) -> Option<T>) -> Vec<T> {
    let Ok(list) = root.open(path) else {
        return Vec::new();
    };
    let names: Vec<String> = list.keys().map(Iterator::collect).unwrap_or_default();
    names
        .iter()
        .filter_map(|name| read(name, &list.open(name).ok()?))
        .collect()
}

/// The programs that Windows Installer put on the computer for these apps.
/// Many setups don't say their folder, but Windows Installer notes each file.
#[cfg(windows)]
fn installed_programs(apps: &[String]) -> HashMap<String, Vec<String>> {
    // One setup can hold many smaller ones, and only those have files.
    let mut owners: HashMap<String, Vec<&String>> = HashMap::new();
    for app in apps {
        owners.extend(packed(app).map(|id| (id, vec![app])));
    }
    let own: Vec<String> = owners.keys().cloned().collect();
    const PARTS: &str = r"Software\Classes\Installer\Dependencies";
    for root in [LOCAL_MACHINE, CURRENT_USER] {
        let parts = each(root, PARTS, |_, key| {
            let part = packed(key.get_string("").ok()?.trim_matches('\0'))?;
            let setups: Vec<String> = key.open("Dependents").ok()?.keys().ok()?.collect();
            Some((part, setups))
        });
        for (part, setups) in parts {
            let of = |app: &&String| setups.iter().any(|s| s.eq_ignore_ascii_case(app));
            let of: Vec<&String> = apps.iter().filter(of).collect();
            // A part with its own place in the list speaks for itself.
            if !of.is_empty() && !own.contains(&part) {
                owners.entry(part).or_default().extend(of);
            }
        }
    }
    const USERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData";
    let mut found: HashMap<String, Vec<String>> = HashMap::new();
    each(LOCAL_MACHINE, USERS, |_, user| {
        let files = user.open("Components").ok()?;
        for (product, apps) in &owners {
            let Ok(features) = user.open(format!(r"Products\{product}\Features")) else {
                continue;
            };
            let names = features
                .values()
                .into_iter()
                .flatten()
                .map(|(name, _)| name);
            let texts = names.filter_map(|name| features.get_string(name).ok());
            let mut any = false;
            for (i, part) in texts.flat_map(|text| parts(&text)).enumerate() {
                // Few apps have this many files, and then the folder is
                // clear long before the last one.
                if any && i > 10_000 {
                    break;
                }
                let file = files.open(part).and_then(|key| key.get_string(product));
                let file = file.unwrap_or_default();
                let file = file.trim_matches('\0');
                if file.to_ascii_lowercase().ends_with(".exe") {
                    any = true;
                    for app in apps {
                        found
                            .entry((*app).clone())
                            .or_default()
                            .push(file.to_owned());
                    }
                }
            }
        }
        Some(())
    });
    found
}

#[cfg(windows)]
fn all() -> Vec<App> {
    let text = |key: &Key, name: &str| {
        let text = key.get_string(name).unwrap_or_default();
        let text = text.trim_matches(['\0', ' ']).to_owned();
        (!text.is_empty()).then_some(text)
    };
    // The folder is still empty for those that didn't say it.
    let program = |id: &str, key: &Key| {
        // Parts of other apps, and updates.
        if key.get_u32("SystemComponent") == Ok(1) || text(key, "ParentKeyName").is_some() {
            return None;
        }
        let location = text(key, "InstallLocation").unwrap_or_default();
        let icon = text(key, "DisplayIcon").unwrap_or_default();
        let remove = text(key, "UninstallString").unwrap_or_default();
        let name = text(key, "DisplayName")?;
        let folder = folder(&location, &icon)
            .or_else(|| folder("", program_in(&remove)?))
            .or_else(|| usual_folder(&name));
        let app = App {
            name,
            version: text(key, "DisplayVersion"),
            publisher: text(key, "Publisher"),
            folder: folder.unwrap_or_default(),
        };
        Some((id.to_owned(), app))
    };
    let store = |id: &str, key: &Key| {
        let root = text(key, "PackageRootFolder")?;
        // Parts for other apps have no app of their own, or one that never shows.
        let manifest = std::fs::read_to_string(Path::new(&root).join("AppxManifest.xml"));
        let count = |text: &str| manifest.as_ref().map_or(0, |m| m.matches(text).count());
        if manifest.is_ok() && count("<Application ") <= count("AppListEntry=\"none\"") {
            return None;
        }
        let name = store_name(id, &text(key, "DisplayName")?);
        // `folder` looks at what holds the second path.
        let folder = folder("", &format!("{root}\\app"));
        Some(App {
            name,
            // `Maker.App_1.2.0.0_x64__abc`
            version: id.split('_').nth(1).map(str::to_owned),
            publisher: None,
            folder: folder?,
        })
    };
    const PROGRAMS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const PROGRAMS_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let mut listed = [
        each(LOCAL_MACHINE, PROGRAMS, program),
        each(LOCAL_MACHINE, PROGRAMS_32, program),
        each(CURRENT_USER, PROGRAMS, program),
    ]
    .concat();
    let silent = |app: &App| app.folder.as_os_str().is_empty();
    let ask = listed.iter().filter(|(_, app)| silent(app));
    let ask: Vec<String> = ask.map(|(id, _)| id.clone()).collect();
    let programs = installed_programs(&ask);
    for (id, app) in listed.iter_mut().filter(|(_, app)| silent(app)) {
        let found = programs.get(id).and_then(|files| main_folder(files));
        app.folder = found.unwrap_or_default();
    }
    let apps = listed.into_iter().map(|(_, app)| app);
    let mut apps: Vec<App> = apps.filter(|app| !silent(app)).collect();
    // Some programs also register a small package for a menu of Windows.
    for app in each(CURRENT_USER, STORE, store) {
        let related =
            |a: &App| a.folder.starts_with(&app.folder) || app.folder.starts_with(&a.folder);
        if !apps.iter().any(related) {
            apps.push(app);
        }
    }
    apps
}

/// The name of a Store app, which is often only a pointer to a translated text.
#[cfg(windows)]
fn store_name(id: &str, name: &str) -> String {
    let package = id.split('_').next().unwrap_or(id);
    let found = if name.starts_with("@{") {
        resource(name)
    } else if let Some(text) = name.strip_prefix("ms-resource:") {
        let text = match text {
            t if t.starts_with("//") => t.to_owned(),
            t if t.contains('/') => format!("//{package}/{}", t.trim_start_matches('/')),
            t => format!("//{package}/Resources/{t}"),
        };
        resource(&format!("@{{{id}?ms-resource:{text}}}"))
    } else {
        Some(name.to_owned())
    };
    // `Microsoft.Paint`
    found.unwrap_or_else(|| package.rsplit('.').next().unwrap_or(package).to_owned())
}

/// The text behind `@{package?ms-resource://...}`.
#[cfg(windows)]
fn resource(name: &str) -> Option<String> {
    use windows_sys::Win32::UI::Shell::SHLoadIndirectString;
    let source: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut out = [0_u16; 512];
    // SAFETY: `source` ends with a zero, and `out` is as long as the call says.
    let result = unsafe {
        SHLoadIndirectString(
            source.as_ptr(),
            out.as_mut_ptr(),
            out.len() as u32,
            std::ptr::null_mut(),
        )
    };
    let end = out.iter().position(|c| *c == 0)?;
    let text = String::from_utf16_lossy(&out[..end]);
    (result == 0 && !text.is_empty() && !text.starts_with("ms-resource")).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, folder: &str) -> App {
        App {
            name: name.into(),
            version: None,
            publisher: Some("Makers".into()),
            folder: folder.into(),
        }
    }

    #[test]
    fn one_folder_is_one_app() {
        let found = vec![
            app("Office - ar-sa", r"C:\Office"),
            app("Office", r"c:\office\"),
            app("Notes", r"C:\Notes"),
        ];
        let names = |wanted| -> Vec<String> {
            let apps = pick(found.clone(), wanted);
            apps.into_iter().map(|a| a.name).collect()
        };
        assert_eq!(names(""), ["Notes", "Office"]);
        assert_eq!(names("makers NOTES"), ["Notes"]);
        assert!(names("music").is_empty());
    }

    #[test]
    fn reads_what_windows_installer_writes() {
        let id = "{23170F69-40C1-2702-2606-000001000000}";
        assert_eq!(packed(id).unwrap(), "96F071321C0420726260000010000000");
        for wrong in ["", "{}", "7-Zip", "{é}", &id[1..], &id.replace('F', "x")] {
            assert_eq!(packed(wrong), None, "{wrong}");
        }
        // The start of a real entry: two parts, then the feature above them.
        let zero = "!".repeat(20);
        let one = format!("$!!!!{}", "!".repeat(15));
        let zeros = "0".repeat(32);
        assert_eq!(
            parts(&format!("{zero}{one}\u{2}Complete")),
            [zeros.clone(), format!("1{}", &zeros[1..])]
        );
        for wrong in ["", "short", "éééééééééééééééééééé", &"~".repeat(20)] {
            assert!(parts(wrong).is_empty(), "{wrong}");
        }
        let program = Some(r"C:\My Notes\un.exe");
        assert_eq!(program_in(r#""C:\My Notes\un.exe" /S"#), program);
        assert_eq!(program_in(r"C:\My Notes\un.exe --all"), program);
        assert_eq!(program_in("MsiExec"), None);
    }

    #[test]
    #[cfg(windows)]
    fn the_main_folder_holds_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("Notes");
        std::fs::create_dir_all(home.join(r"tools\extra")).unwrap();
        let file = |name: &str| home.join(name).to_string_lossy().into_owned();
        let files = [
            file(r"tools\extra\a.exe"),
            file("notes.exe"),
            r"C:\Windows\notes.exe".into(),
        ];
        assert_eq!(main_folder(&files), Some(home.clone()));
        assert_eq!(main_folder(&files[2..]), None);
    }

    #[test]
    #[cfg(windows)]
    fn finds_the_folder_of_an_app() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("Notes");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        let text = home.to_string_lossy().into_owned();
        assert_eq!(folder(&format!("\"{text}\""), ""), Some(home.clone()));
        let icon = format!("\"{text}\\bin\\notes.exe\",0");
        assert_eq!(folder("", &icon), Some(home.clone()));
        assert_eq!(folder(r"C:\Program Files", &icon), Some(home));
        for shared in [
            r"C:\",
            r"C:\Windows\System32",
            r"C:\Program Files\",
            "Notes",
            "",
        ] {
            assert_eq!(folder(shared, ""), None, "{shared}");
        }
    }
}
