//! The apps installed on this computer, and the folder of each one. Windows
//! keeps the list; Basira only reads it.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
fn all() -> Vec<App> {
    use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};
    let each = |root: &Key, path: &str, read: &dyn Fn(&str, &Key) -> Option<App>| {
        let Ok(list) = root.open(path) else {
            return Vec::new();
        };
        let names: Vec<String> = list.keys().map(Iterator::collect).unwrap_or_default();
        names
            .iter()
            .filter_map(|name| read(name, &list.open(name).ok()?))
            .collect::<Vec<_>>()
    };
    let text = |key: &Key, name: &str| {
        let text = key.get_string(name).unwrap_or_default();
        let text = text.trim_matches(['\0', ' ']).to_owned();
        (!text.is_empty()).then_some(text)
    };
    let program = |_: &str, key: &Key| {
        // Parts of other apps, and updates.
        if key.get_u32("SystemComponent") == Ok(1) || text(key, "ParentKeyName").is_some() {
            return None;
        }
        let location = text(key, "InstallLocation").unwrap_or_default();
        let icon = text(key, "DisplayIcon").unwrap_or_default();
        Some(App {
            name: text(key, "DisplayName")?,
            version: text(key, "DisplayVersion"),
            publisher: text(key, "Publisher"),
            folder: folder(&location, &icon)?,
        })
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
    let mut apps = [
        each(LOCAL_MACHINE, PROGRAMS, &program),
        each(LOCAL_MACHINE, PROGRAMS_32, &program),
        each(CURRENT_USER, PROGRAMS, &program),
    ]
    .concat();
    // Some programs also register a small package for a menu of Windows.
    for app in each(CURRENT_USER, STORE, &store) {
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
