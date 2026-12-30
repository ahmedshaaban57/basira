//! Ready examples, for someone who opens Basira for the first time.

use crate::cases::Result;
use std::path::{Path, PathBuf};

const OLD: [(&str, &str); 2] = [
    ("README.md", include_str!("../examples/version-1/README.md")),
    ("pocket.py", include_str!("../examples/version-1/pocket.py")),
];
const NEW: [(&str, &str); 4] = [
    ("README.md", include_str!("../examples/version-2/README.md")),
    ("pocket.py", include_str!("../examples/version-2/pocket.py")),
    ("store.py", include_str!("../examples/version-2/store.py")),
    (
        "requirements.txt",
        include_str!("../examples/version-2/requirements.txt"),
    ),
];

/// The files and folders of an example. The small projects are written into
/// `room` first.
pub fn paths(which: &str, room: &Path) -> Result<Vec<PathBuf>> {
    let project = |name: &str, files: &[(&str, &str)]| {
        let folder = room.join(name);
        let written = std::fs::create_dir_all(&folder).and_then(|()| {
            files
                .iter()
                .try_for_each(|(name, text)| std::fs::write(folder.join(name), text))
        });
        match written {
            Ok(()) => Ok(folder),
            Err(e) => Err(format!("Could not write the example: {e}")),
        }
    };
    match which {
        "program" => {
            let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
            let notepad = Path::new(&windows).join("System32").join("notepad.exe");
            match notepad.is_file() {
                true => Ok(vec![notepad]),
                false => Err("This computer has no Notepad in its Windows folder.".into()),
            }
        }
        "project" => Ok(vec![project("Pocket Notes 2", &NEW)?]),
        "versions" => Ok(vec![
            project("Pocket Notes 1", &OLD)?,
            project("Pocket Notes 2", &NEW)?,
        ]),
        _ => Err("Basira has no such example.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_are_there_to_study() {
        let dir = tempfile::tempdir().unwrap();
        let both = paths("versions", dir.path()).unwrap();
        assert_eq!(both.len(), 2);
        assert!(both[1].join("store.py").is_file());
        // A second time is fine as well.
        assert_eq!(paths("project", dir.path()).unwrap(), both[1..]);
        assert!(paths("../x", dir.path()).is_err());
        if cfg!(windows) {
            assert!(paths("program", dir.path()).unwrap()[0].is_file());
        }
    }
}
