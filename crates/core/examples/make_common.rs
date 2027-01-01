//! Makes `src/study/common.bin`: phrases that come from libraries.
//!
//! An app's program holds many texts of the libraries inside it, such as "time
//! zone offset out of range". They say nothing about the app. This reads library
//! sources and installed apps, and keeps a number (a hash) for each row of four
//! words that a library source holds or that two unrelated apps share. The texts
//! themselves are not kept. It only reads files.
//!
//! Run it from Basira's folder: cargo run --release -p basira-core --example make_common
//! With names of files after `--`, it only adds the texts in those files, for an
//! open library that this computer has no source of. With `--shared` before the
//! names, it only adds what at least two of those programs have in common.

use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const LIST: &str = "crates/core/src/study/common.bin";

/// Apps kept apart for honest tests. Their texts must not shape Basira.
const KEPT_APART: [&str; 42] = [
    "telegram",
    "spotify",
    "whatsapp",
    "android",
    "git",
    "oracle",
    "vmware",
    "steam",
    "postgresql",
    "vagrant",
    "bravesoftware",
    "epic games",
    "ffmpeg",
    "gitleaks",
    "uv",
    "velociraptor",
    "hayabusa",
    "pe-sieve",
    "volatility3",
    "paint",
    "chainsaw",
    "osv-scanner",
    "die",
    "adobe",
    "microsoft office",
    "microsoft office 15",
    "calculator",
    "sticky",
    "todos",
    "photos",
    "camera",
    "clipchamp",
    "powerautomate",
    "terminal",
    "linkedin",
    "radeon",
    "nvidia corporation",
    "ubisoft",
    "yara-x",
    "gemini",
    "wsl",
    "sysinternals",
];

fn walk(root: &Path, ends: &[&str], list: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_lowercase();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk(&path, ends, list),
            Ok(kind) if kind.is_file() && ends.iter().any(|e| name.ends_with(e)) => {
                list.push(path);
            }
            _ => {}
        }
    }
}

/// Only what stands between quotation marks ends up in a program.
fn literals(code: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in code.split(|b| *b == b'\n') {
        let line = line.trim_ascii_start();
        if line.starts_with(b"//") || line.starts_with(b"*") || line.starts_with(b"#") {
            continue;
        }
        for (i, piece) in line.split(|b| matches!(b, b'"' | b'`')).enumerate() {
            if i % 2 == 1 {
                out.extend(piece);
                out.push(0);
            }
        }
    }
    out
}

fn read(files: &[PathBuf], code: bool) -> HashSet<u32> {
    let mut found = HashSet::new();
    // A few at a time, so that memory use stays sensible.
    for group in files.chunks(if code { 400 } else { 4 }) {
        let parts: Vec<HashSet<u32>> = group
            .par_iter()
            .filter(|f| f.metadata().is_ok_and(|m| m.len() < 270_000_000))
            .filter_map(|f| std::fs::read(f).ok())
            .map(|data| basira_core::study::rows(&if code { literals(&data) } else { data }))
            .collect();
        parts.into_iter().for_each(|p| found.extend(p));
    }
    found
}

fn write(mut rows: Vec<u32>) {
    rows.sort_unstable();
    rows.dedup();
    println!("{} rows", rows.len());
    let bytes: Vec<u8> = rows.iter().flat_map(|r| r.to_le_bytes()).collect();
    std::fs::write(LIST, bytes).expect("Basira's folder is writable");
}

fn main() {
    let more: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if let Some((_, programs)) = more.split_first().filter(|m| m.0.as_os_str() == "--shared") {
        let mut counts = HashMap::<u32, u8>::new();
        for program in programs {
            let rows = read(std::slice::from_ref(program), false);
            println!("{}: {} rows", program.display(), rows.len());
            rows.into_iter()
                .for_each(|row| *counts.entry(row).or_default() += 1);
        }
        let old = std::fs::read(LIST).expect("the list is there");
        let old = old.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b));
        let shared = counts.into_iter().filter(|(_, n)| *n >= 2).map(|(r, _)| r);
        return write(old.chain(shared).collect());
    }
    if !more.is_empty() {
        let old = std::fs::read(LIST).expect("the list is there");
        let old = old.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b));
        return write(old.chain(read(&more, false)).collect());
    }
    let folder = |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_default());
    let mut libraries = HashSet::new();
    for (root, ends) in [
        (
            folder("USERPROFILE").join(".cargo/registry/src"),
            &[".rs"][..],
        ),
        ("vendor".into(), &[".rs"]),
        ("node_modules".into(), &[".js", ".mjs", ".cjs"]),
    ] {
        let mut files = Vec::new();
        walk(&root, ends, &mut files);
        let found = read(&files, true);
        println!(
            "{}: {} files, {} rows",
            root.display(),
            files.len(),
            found.len()
        );
        libraries.extend(found);
    }

    let mut roots = vec![
        folder("LOCALAPPDATA").join("Discord"),
        PathBuf::from(r"C:\Tools\arke"),
    ];
    for base in [
        folder("ProgramFiles"),
        folder("ProgramFiles(x86)"),
        folder("LOCALAPPDATA").join("Programs"),
    ] {
        let list = std::fs::read_dir(base).into_iter().flatten().flatten();
        roots.extend(list.map(|e| e.path()).filter(|p| p.is_dir()));
    }
    let (mut counts, mut apps) = (HashMap::<u32, u8>::new(), 0);
    for root in roots {
        let name = root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if KEPT_APART.contains(&name.as_str()) || name == "windowsapps" {
            continue;
        }
        let mut files = Vec::new();
        let ends = [
            ".exe", ".dll", ".node", ".js", ".asar", ".jar", ".pyd", ".ja",
        ];
        walk(&root, &ends, &mut files);
        files.truncate(3000);
        let found = read(&files, false);
        println!("{name}: {} files, {} rows", files.len(), found.len());
        // Every text of .NET itself is a library's.
        if name == "dotnet" {
            libraries.extend(found);
        } else if found.len() > 50 {
            apps += 1;
            found.into_iter().for_each(|row| {
                let count = counts.entry(row).or_default();
                *count = count.saturating_add(1);
            });
        }
    }
    let shared = counts
        .iter()
        .filter(|(_, count)| **count >= 2)
        .map(|(row, _)| *row);
    let rows: Vec<u32> = shared.chain(libraries.iter().copied()).collect();
    println!("{apps} apps and {} library rows", libraries.len());
    write(rows);
}
