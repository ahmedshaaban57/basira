use crate::archive::*;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use zip::write::SimpleFileOptions;

static NEVER: AtomicBool = AtomicBool::new(false);

fn quiet<'a>() -> Work<'a> {
    Work {
        report: &|_, _, _| {},
        stop: &NEVER,
    }
}

fn write(path: PathBuf, data: &[u8]) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, data).unwrap();
    path
}

/// A ZIP with these names, made without Rozma's own checks.
fn raw_zip(path: &Path, files: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, data) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

fn names(folder: &Path) -> Vec<String> {
    let mut list: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    list.sort();
    list
}

#[test]
fn the_same_files_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("my folder");
    let files: [(&str, Vec<u8>); 5] = [
        ("empty.txt", vec![]),
        ("ملف عربي.txt", "بصيرة".as_bytes().to_vec()),
        ("😀 party.bin", (0..=255).cycle().take(3_000_000).collect()),
        ("deep/er/file name.txt", b"hello".to_vec()),
        ("same.txt", vec![b'a'; 100_000]),
    ];
    for (name, data) in &files {
        write(source.join(name), data);
    }
    fs::create_dir(source.join("empty folder")).unwrap();
    let zip = dir.path().join("out.zip");
    let packed = pack(std::slice::from_ref(&source), &zip, &quiet()).unwrap();
    assert_eq!((packed.files, packed.problems.len()), (5, 0));
    assert!(fs::metadata(&zip).unwrap().len() < 200_000);
    let tested = test(&zip, &quiet()).unwrap();
    assert_eq!((tested.files, tested.problems.len()), (5, 0));
    assert!(
        list(&zip)
            .unwrap()
            .iter()
            .any(|e| e.name == "my folder/ملف عربي.txt")
    );

    let back = dir.path().join("back");
    let result = unpack(&zip, &back, Existing::Replace, &quiet()).unwrap();
    assert_eq!((result.files, result.problems.len()), (5, 0));
    for (name, data) in &files {
        assert_eq!(
            &fs::read(back.join("my folder").join(name)).unwrap(),
            data,
            "{name}"
        );
    }
    assert!(back.join("my folder/empty folder").is_dir());
}

#[test]
fn files_that_are_already_there() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("a.zip");
    raw_zip(&zip, &[("note.txt", b"new")]);
    let out = dir.path().join("out");
    let old = write(out.join("note.txt"), b"old");
    unpack(&zip, &out, Existing::Skip, &quiet()).unwrap();
    assert_eq!(fs::read(&old).unwrap(), b"old");
    unpack(&zip, &out, Existing::KeepBoth, &quiet()).unwrap();
    assert_eq!(names(&out), ["note (2).txt", "note.txt"]);
    assert_eq!(fs::read(&old).unwrap(), b"old");
    unpack(&zip, &out, Existing::Replace, &quiet()).unwrap();
    assert_eq!(fs::read(&old).unwrap(), b"new");
}

#[test]
fn nothing_is_written_outside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("bad.zip");
    raw_zip(
        &zip,
        &[
            ("../up.txt", b"x"),
            ("a/../../up2.txt", b"x"),
            ("..\\up3.txt", b"x"),
            ("/top.txt", b"x"),
            ("C:/Users/x.txt", b"x"),
            ("good.txt:hidden", b"x"),
            ("NUL.txt", b"x"),
            ("fine.txt", b"x"),
        ],
    );
    let out = dir.path().join("in/out");
    let result = unpack(&zip, &out, Existing::Replace, &quiet()).unwrap();
    assert_eq!(result.problems.len(), 5, "{:?}", result.problems);
    assert_eq!(names(&out), ["_NUL.txt", "fine.txt", "good.txt_hidden"]);
    assert_eq!(names(dir.path()), ["bad.zip", "in"]);
    assert_eq!(names(&dir.path().join("in")), ["out"]);
}

#[test]
fn damaged_files_give_a_clear_message() {
    let dir = tempfile::tempdir().unwrap();
    let bad = write(dir.path().join("x.zip"), b"not a zip at all");
    let empty = write(dir.path().join("y.zip"), b"");
    for zip in [&bad, &empty] {
        assert!(list(zip).unwrap_err().contains("damaged"));
    }
    assert!(
        list(&dir.path().join("gone.zip"))
            .unwrap_err()
            .contains("there")
    );

    let zip = dir.path().join("z.zip");
    raw_zip(&zip, &[("a.txt", &[7; 5000]), ("b.txt", b"fine")]);
    let mut data = fs::read(&zip).unwrap();
    data[45] ^= 0xff;
    fs::write(&zip, data).unwrap();
    let out = dir.path().join("out");
    let result = unpack(&zip, &out, Existing::Replace, &quiet()).unwrap();
    assert_eq!(
        (result.files, result.problems.len()),
        (1, 1),
        "{:?}",
        result.problems
    );
    assert_eq!(names(&out), ["b.txt"], "the damaged one is not left behind");
    assert_eq!(test(&zip, &quiet()).unwrap().problems.len(), 1);
}

#[test]
fn stopping_leaves_nothing_half_written() {
    let dir = tempfile::tempdir().unwrap();
    let big = write(dir.path().join("in/big.bin"), &vec![1; 20_000_000]);
    let stop = AtomicBool::new(false);
    let report = |_: u64, _: u64, _: &str| stop.store(true, Ordering::Relaxed);
    let work = Work {
        report: &report,
        stop: &stop,
    };
    let out = dir.path().join("out");
    fs::create_dir(&out).unwrap();
    let zip = out.join("big.zip");
    assert!(
        pack(std::slice::from_ref(&big), &zip, &work)
            .unwrap_err()
            .contains("Stopped")
    );
    assert!(names(&out).is_empty());

    // An older ZIP with that name stays as it was.
    fs::write(&zip, "old").unwrap();
    stop.store(false, Ordering::Relaxed);
    assert!(pack(std::slice::from_ref(&big), &zip, &work).is_err());
    assert_eq!(fs::read(&zip).unwrap(), b"old");

    pack(&[big], &zip, &quiet()).unwrap();
    stop.store(false, Ordering::Relaxed);
    let back = dir.path().join("back");
    assert!(unpack(&zip, &back, Existing::Replace, &work).is_err());
    assert!(names(&back).is_empty());
}

#[test]
fn a_file_in_use_is_named_and_the_rest_is_packed() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let held = write(dir.path().join("in/held.txt"), b"x");
    write(dir.path().join("in/free.txt"), b"x");
    let _lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(held)
        .unwrap();
    let zip = dir.path().join("a.zip");
    let result = pack(&[dir.path().join("in")], &zip, &quiet()).unwrap();
    assert_eq!(result.files, 1);
    assert_eq!(
        result.problems,
        ["in/held.txt: Another program is using it."]
    );
}

#[test]
fn a_zip_never_packs_itself_and_equal_names_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let one = write(dir.path().join("a/same.txt"), b"1");
    let two = write(dir.path().join("b/same.txt"), b"2");
    let zip = dir.path().join("a/me.zip");
    pack(&[one, two, dir.path().join("a")], &zip, &quiet()).unwrap();
    pack(&[dir.path().join("a")], &zip, &quiet()).unwrap();
    let inside: Vec<_> = list(&zip).unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(inside, ["a/", "a/same.txt"]);
    let both = dir.path().join("both.zip");
    pack(
        &[dir.path().join("a/same.txt"), dir.path().join("b/same.txt")],
        &both,
        &quiet(),
    )
    .unwrap();
    assert_eq!(list(&both).unwrap()[1].name, "same (2).txt");
    assert!(pack(&[], &both, &quiet()).is_err());
}

#[test]
fn files_keep_the_note_that_they_came_from_the_internet() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("a.zip");
    raw_zip(&zip, &[("tool.exe", b"MZ")]);
    let note = b"[ZoneTransfer]\r\nZoneId=3\r\n";
    fs::write(format!("{}:Zone.Identifier", zip.display()), note).unwrap();
    let out = dir.path().join("out");
    unpack(&zip, &out, Existing::Replace, &quiet()).unwrap();
    let kept = fs::read(format!(
        "{}:Zone.Identifier",
        out.join("tool.exe").display()
    ))
    .unwrap();
    assert_eq!(kept, note);
}
