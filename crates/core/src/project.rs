//! Reads an app's own source code: its languages, the libraries it asks for,
//! where it starts and what each file holds. Nothing is built or run.

use crate::folder::Entry;
use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Larger files are mostly made by other programs.
const MAX_CODE: u64 = 2 * 1024 * 1024;
/// Most files to describe one by one.
const MAX_OUTLINE: usize = 60;
const MAX_NAMES: usize = 25;

/// What the source code says about the app.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Project {
    /// The name that its makers gave it.
    pub name: Option<String>,
    /// One sentence from a manifest, and the manifest.
    #[serde(default)]
    pub about: Option<(String, String)>,
    /// Its programming languages, the most used first.
    pub languages: Vec<Language>,
    /// Files that say how it is built, such as `Cargo.toml`.
    pub manifests: Vec<String>,
    /// From the licence file or a manifest.
    pub license: Option<String>,
    /// Where it starts, with the reason.
    pub starts: Vec<Start>,
    /// How its makers build, start and test it.
    pub commands: Vec<Order>,
    pub test_files: usize,
    /// What its files hold, the most important ones first.
    pub outline: Vec<Outline>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Language {
    pub name: String,
    pub files: usize,
    pub lines: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub path: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub text: String,
    pub place: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outline {
    pub path: String,
    pub lines: usize,
    /// The first sentence that its maker wrote about it.
    pub about: Option<String>,
    /// Functions, classes and types that it defines.
    pub names: Vec<String>,
}

/// The programming language of a file, from its ending.
pub fn language(path: &str) -> Option<&'static str> {
    if is_completion(path) {
        return None;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    Some(match &*crate::identify::extension(name) {
        "rs" => "Rust",
        "py" | "pyw" => "Python",
        "ts" | "tsx" | "mts" | "cts" => "TypeScript",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "vue" => "Vue",
        "svelte" => "Svelte",
        "go" => "Go",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "scala" => "Scala",
        "cs" => "C#",
        "vb" => "Visual Basic",
        "fs" => "F#",
        "c" | "h" => "C",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "ino" => "C++",
        "m" | "mm" => "Objective-C",
        "swift" => "Swift",
        "dart" => "Dart",
        "rb" => "Ruby",
        "php" => "PHP",
        "lua" => "Lua",
        "ex" | "exs" => "Elixir",
        "erl" => "Erlang",
        "hs" => "Haskell",
        "zig" => "Zig",
        "nim" => "Nim",
        "jl" => "Julia",
        "r" => "R",
        "pl" | "pm" => "Perl",
        "sh" | "bash" => "Shell",
        "ps1" | "psm1" => "PowerShell",
        "pas" | "dpr" => "Pascal",
        "gd" => "GDScript",
        "asm" | "s" => "Assembly",
        "sql" => "SQL",
        "ahk" => "AutoHotkey",
        "au3" => "AutoIt",
        _ => return None,
    })
}

/// Scripts that finish commands in a terminal. They come with a finished
/// program and are not its source code.
pub fn is_completion(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let mut parts = path.rsplit('/').skip(1);
    parts.any(|p| {
        matches!(
            p,
            "complete" | "completion" | "completions" | "autocomplete"
        )
    }) && [".ps1", ".fish", ".bash", ".zsh", ".sh", ".nu", ".elv"]
        .iter()
        .any(|end| path.ends_with(end))
}

/// Which clues of the feature list fit a language.
pub fn is_web(language: &str) -> bool {
    matches!(language, "TypeScript" | "JavaScript" | "Vue" | "Svelte")
}

pub fn is_dotnet(language: &str) -> bool {
    matches!(language, "C#" | "Visual Basic" | "F#")
}

/// Tests, examples and code by others say little about what the app does.
pub fn is_aside(path: &str) -> bool {
    let path = format!("/{}", path.to_ascii_lowercase());
    const FOLDERS: [&str; 21] = [
        "/_vendor/",
        "/test/",
        "/tests/",
        "/__tests__/",
        "/testing/",
        "/spec/",
        "/e2e/",
        "/fixtures/",
        "/testdata/",
        "/mocks/",
        "/bench/",
        "/benches/",
        "/benchmarks/",
        "/examples/",
        "/example/",
        "/samples/",
        "/third_party/",
        "/thirdparty/",
        "/3rdparty/",
        "/vendor/",
        "/node_modules/",
    ];
    FOLDERS.iter().any(|f| path.contains(f)) || is_test(&path) || is_made(&path)
}

fn is_test(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let stem = name.rsplit_once('.').map_or(&*name, |n| n.0);
    stem.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with(".test")
        || stem.ends_with(".spec")
        || stem.ends_with("_spec")
        || matches!(stem, "tests" | "test" | "conftest")
        || (name.ends_with(".java") || name.ends_with(".kt") || name.ends_with(".cs"))
            && (stem.ends_with("test") || stem.ends_with("tests"))
}

/// Written by another program, or squeezed for release.
fn is_made(path: &str) -> bool {
    [
        ".min.js",
        ".bundle.js",
        ".d.ts",
        ".pb.go",
        "_pb2.py",
        ".g.dart",
        ".designer.cs",
        ".g.cs",
        ".generated.ts",
    ]
    .iter()
    .any(|end| path.ends_with(end))
}

/// Files that only a project's source has. An installed app doesn't.
pub fn is_manifest(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        &*name,
        "cargo.toml"
            | "go.mod"
            | "pyproject.toml"
            | "setup.py"
            | "setup.cfg"
            | "pipfile"
            | "requirements.txt"
            | "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "libs.versions.toml"
            | "cmakelists.txt"
            | "meson.build"
            | "makefile"
            | "configure.ac"
            | "vcpkg.json"
            | "conanfile.txt"
            | "package.swift"
            | "podfile"
            | "pubspec.yaml"
            | "composer.json"
            | "gemfile"
            | "mix.exs"
            | "packages.config"
            | "deno.json"
            | "project.godot"
            | "projectversion.txt"
            | "dockerfile"
            | "docker-compose.yml"
            | "compose.yaml"
    ) || [
        ".csproj", ".vbproj", ".fsproj", ".sln", ".slnx", ".vcxproj", ".gemspec", ".cabal",
    ]
    .iter()
    .any(|end| name.ends_with(end))
        || name.starts_with("requirements") && name.ends_with(".txt")
}

/// Whether a folder holds source code rather than an installed app.
pub(crate) fn is_project(files: &[Entry]) -> bool {
    let name = |p: &str| p.rsplit('/').next().unwrap_or(p).to_ascii_lowercase();
    let depth = |p: &str| p.matches('/').count();
    let mut code = 0;
    let (mut manifest, mut package, mut lock) = (usize::MAX, false, false);
    let (mut programs, mut on_top) = (false, false);
    let has = |wanted: &str| {
        files
            .iter()
            .any(|f| depth(&f.relative) <= 1 && name(&f.relative) == wanted)
    };
    // An installed browser extension is web code squeezed for release.
    if files.iter().any(crate::folder::is_extension) && !has("package.json") {
        return false;
    }
    // So is the web code inside a finished Mac or iPhone app.
    if !files.iter().any(|f| is_manifest(&name(&f.relative)))
        && crate::folder::apple_info(files).is_some()
    {
        return false;
    }
    for file in files {
        let (path, name) = (file.relative.as_str(), name(&file.relative));
        let lower = path.to_ascii_lowercase();
        // These come with an installed Python, Node.js or Electron.
        if [
            "site-packages/",
            "node_modules/",
            "resources/app/",
            "lib/python",
        ]
        .iter()
        .any(|f| lower.contains(f))
        {
            continue;
        }
        code += usize::from(language(path).is_some());
        on_top |= depth(path) == 0 && language(path).is_some();
        if is_manifest(&name) {
            manifest = manifest.min(depth(path));
        }
        package |= name == "package.json" && depth(path) <= 1;
        lock |= matches!(
            &*name,
            "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "bun.lock" | "tsconfig.json"
        );
        programs |= depth(path) == 0 && [".exe", ".dll", ".so"].iter().any(|e| name.ends_with(e));
    }
    code > 0
        && (manifest == 0
            || !programs && (manifest <= 3 || package || code >= 2)
            // One script with its notes is a small project too.
            || !programs && on_top && files.len() <= 10
            || package && lock)
}

/// Whether tools made or downloaded this folder, so it isn't the project's own.
pub fn is_made_folder(folder: &std::path::Path) -> bool {
    let Some(name) = folder
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
    else {
        return false;
    };
    let beside = |file: &str| folder.with_file_name(file).is_file();
    let locked = || {
        [
            "package-lock.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "bun.lock",
            "bun.lockb",
        ]
        .iter()
        .any(|f| beside(f))
    };
    match &*name {
        ".git" | ".hg" | ".svn" | ".tox" | ".gradle" | ".dart_tool" | ".next" | ".nuxt"
        | ".mypy_cache" | ".pytest_cache" | ".ruff_cache" | ".turbo" | ".vs" => true,
        "node_modules" => locked(),
        "dist" | "out" | "coverage" => locked(),
        "target" => beside("Cargo.toml") || beside("pom.xml"),
        "build" => beside("build.gradle") || beside("build.gradle.kts") || beside("pubspec.yaml"),
        "bin" | "obj" => folder
            .parent()
            .and_then(|p| p.read_dir().ok())
            .is_some_and(|mut l| {
                l.any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().ends_with(".csproj")))
            }),
        "vendor" => {
            beside("go.mod")
                || beside("composer.json")
                || beside("Cargo.toml") && beside("Cargo.lock")
        }
        "pods" => beside("Podfile"),
        _ => folder.join("pyvenv.cfg").is_file(),
    }
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("built-in pattern is valid")
}

/// Lines that define something, for all languages together. Mistakes only add
/// a name that isn't needed.
static DEFINES: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?m-u)^[ \t]{0,8}",
        r"(?:(?:pub(?:\([a-z]+\))?|export|default|public|internal|protected|abstract|final|sealed|static|partial|open|data|async|unsafe|override|suspend|virtual|readonly|declare)\s+){0,5}",
        r"(?:fn|def|defmodule|func|function\*?|fun|class|struct|enum|trait|interface|protocol|object|record|type|module|namespace|actor)\s+",
        r"(?:\((?u:[^)\n]){1,60}\)\s*)?",
        r"([A-Za-z_][A-Za-z0-9_.]{2,60})",
    ))
});
/// `export const Name = (` in web code.
static EXPORTS: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^export\s+(?:const|let|var)\s+([A-Za-z_$][\w$]{2,60})"));
/// `public Type Name(` in C#, Java and C++, where no word says that it is a function.
static METHODS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?m-u)^[ \t]{0,8}(?:public|internal|protected)\s+(?:static\s+|async\s+|override\s+|virtual\s+|final\s+){0,3}[\w<>\[\],.?]{2,60}\s+([A-Z_a-z]\w{2,60})\s*\(",
    )
});
/// `int name(...) {` at the start of a line in C and C++.
static C_FUNCTIONS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?m-u)^(?:static\s+|inline\s+|extern\s+){0,2}[A-Za-z_][\w:<>]*[\s*&]+([A-Za-z_][\w:~]{2,60})\s*\((?u:[^;{]){0,400}\)\s*(?:const\s*)?\{",
    )
});

fn names(text: &str, language: &str) -> Vec<String> {
    let mut found: Vec<(usize, &str)> = Vec::new();
    let mut read = |rule: &'static LazyLock<Regex>| {
        found.extend(
            rule.captures_iter(text)
                .filter_map(|c| c.get(1))
                .map(|m| (m.start(), m.as_str())),
        );
    };
    read(&DEFINES);
    if is_web(language) {
        read(&EXPORTS);
    }
    if matches!(language, "C#" | "Java" | "C++") {
        read(&METHODS);
    }
    if matches!(language, "C" | "C++" | "Objective-C") {
        read(&C_FUNCTIONS);
    }
    found.sort();
    let mut names: Vec<String> = Vec::new();
    for (_, name) in found {
        let dull = name.starts_with("test")
            || name.starts_with('_')
            || matches!(
                name,
                "new"
                    | "default"
                    | "main"
                    | "toString"
                    | "get"
                    | "set"
                    | "the"
                    | "for"
                    | "from"
                    | "with"
                    | "that"
                    | "and"
                    | "impl"
                    | "tests"
                    | "return"
                    | "else"
            );
        if !dull && !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// What the maker wrote at the top of a file.
fn about(text: &str) -> Option<String> {
    let mut words = String::new();
    let mut quoted = false;
    for line in text.lines().take(40) {
        let line = line.trim();
        let quote = ["\"\"\"", "'''"].iter().find(|q| line.contains(**q));
        let mut bare = line;
        if let Some(quote) = quote {
            // Both marks on one line leave the state as it was.
            quoted ^= line.matches(quote).count() == 1;
            bare = line.trim_matches(['"', '\'']);
        } else if !quoted {
            if line.is_empty() || line.starts_with("#!") || line.starts_with("<?php") {
                if words.is_empty() {
                    continue;
                }
                break;
            }
            let starts = [
                "//!", "///", "//", "/**", "/*", "*", "#", "--", ";", "<#", "'",
            ];
            let Some(mark) = starts.iter().find(|m| line.starts_with(**m)) else {
                if words.is_empty() && line.starts_with("use strict") {
                    continue;
                }
                break;
            };
            bare = &line[mark.len()..];
        }
        let bare = bare.trim().trim_end_matches("*/").trim();
        if !quoted && quote.is_none() && bare.is_empty() && !words.is_empty() {
            break;
        }
        if !words.is_empty() && !bare.is_empty() {
            words.push(' ');
        }
        words.push_str(bare);
        if words.len() > 400 || quote.is_some() && !quoted {
            break;
        }
    }
    let lower = words.to_ascii_lowercase();
    // Licences and orders to other programs aren't about the file.
    let legal = [
        "copyright",
        "license",
        "licence",
        "spdx",
        "eslint",
        "pragma",
        "region",
        "include ",
        "define ",
        "coding:",
        "ts-check",
        "autogenerated",
        "auto-generated",
    ];
    if words.split_whitespace().count() < 3 || legal.iter().any(|l| lower.contains(l)) {
        return None;
    }
    let end = words
        .match_indices(". ")
        .map(|(at, _)| at + 1)
        .find(|at| *at >= 30)
        .unwrap_or(words.len());
    Some(words[..end].chars().take(220).collect())
}

fn read(file: &Entry) -> Option<String> {
    if file.online_only || file.size > MAX_CODE {
        return None;
    }
    let data = std::fs::read(&file.path).ok()?;
    Some(String::from_utf8_lossy(&data).into_owned())
}

/// The licence in a licence file, from words that each one has.
pub fn license_name(text: &str) -> Option<&'static str> {
    let start: String = text.chars().take(4000).collect();
    let text = start
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let has = |t: &str| text.contains(t);
    Some(match () {
        _ if has("gnu affero general public") => "AGPL-3.0",
        _ if has("gnu lesser general public") => "LGPL",
        _ if has("gnu general public license") && has("version 3") => "GPL-3.0",
        _ if has("gnu general public license") => "GPL-2.0",
        _ if has("mozilla public license") => "MPL-2.0",
        _ if has("apache license") => "Apache-2.0",
        _ if has("business source license") => "Business Source License (not open for every use)",
        _ if has("permission is hereby granted, free of charge") => "MIT",
        _ if has("permission to use, copy, modify, and/or distribute") => "ISC",
        _ if has("redistribution and use in source and binary forms") => "BSD",
        _ if has("this is free and unencumbered software") => "Unlicense",
        _ if has("creative commons") => "Creative Commons",
        _ if has("all rights reserved") || has("proprietary") => "closed: all rights reserved",
        _ => return None,
    })
}

/// Reads a project's files. `None` when this isn't source code.
pub(crate) fn read_project(files: &[Entry]) -> Option<Project> {
    if !is_project(files) {
        return None;
    }
    let mut project = Project::default();
    let mut languages: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut outlines: Vec<(usize, Outline)> = Vec::new();
    let mut starts: Vec<(usize, Start)> = Vec::new();
    // With how far each one is from the top. A manifest is more exact than a text.
    let mut licenses: Vec<(usize, String)> = Vec::new();
    // What stands at the top describes the whole project, so it goes first.
    let mut from_top: Vec<&Entry> = files.iter().collect();
    from_top.sort_by_key(|f| f.relative.matches('/').count());
    for file in from_top {
        let path = file.relative.as_str();
        let depth = path.matches('/').count();
        let name = path.rsplit('/').next().unwrap_or(path);
        let lower = name.to_ascii_lowercase();
        let aside = is_aside(path);
        if (is_manifest(name) || lower == "package.json") && !aside && depth <= 4 {
            if project.manifests.len() < 40 {
                project.manifests.push(path.to_owned());
            }
            if let Some(text) = read(file) {
                manifest(path, &lower, &text, &mut project, &mut starts);
                licenses.extend(project.license.take().map(|l| (depth * 2, l)));
            }
        }
        let is_license = ["license", "licence", "copying", "unlicense"]
            .iter()
            .any(|l| lower.starts_with(l));
        if is_license && depth <= 1 && language(path).is_none() {
            let found = read(file).and_then(|t| license_name(&t));
            licenses.extend(found.map(|l| (depth * 2 + 1, l.to_owned())));
        }
        project.test_files += usize::from(language(path).is_some() && is_tested(path));
    }
    // Reading is slow in a large project, so all cores help.
    let read: Vec<Read> = files.par_iter().filter_map(read_code).collect();
    for file in read {
        let entry = languages.entry(file.language).or_default();
        entry.0 += 1;
        entry.1 += file.lines;
        starts.extend(file.start);
        outlines.extend(file.outline);
    }
    project.languages = languages
        .into_iter()
        .map(|(name, (files, lines))| Language {
            name: name.to_owned(),
            files,
            lines,
        })
        .collect();
    project
        .languages
        .sort_by_key(|l| std::cmp::Reverse(l.lines));
    outlines.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    outlines.truncate(MAX_OUTLINE);
    project.outline = outlines.into_iter().map(|o| o.1).collect();
    project.license = licenses.into_iter().min().map(|l| l.1);
    let is_helper = |s: &Start| {
        ["scripts/", "tools/", "docs/", "compare/", "bench"]
            .iter()
            .any(|f| s.path.contains(f))
    };
    starts.sort_by_key(|s| (is_helper(&s.1), s.0));
    for (_, start) in starts {
        if project.starts.len() < 8 && !project.starts.iter().any(|s| s.path == start.path) {
            project.starts.push(start);
        }
    }
    project.commands.truncate(25);
    Some(project)
}

/// What one file of code gives.
struct Read {
    language: &'static str,
    lines: usize,
    start: Option<(usize, Start)>,
    outline: Option<(usize, Outline)>,
}

fn is_tested(path: &str) -> bool {
    is_test(path) || format!("/{path}").to_ascii_lowercase().contains("/tests/")
}

fn read_code(file: &Entry) -> Option<Read> {
    let path = file.relative.as_str();
    let language = language(path)?;
    let depth = path.matches('/').count();
    let name = path.rsplit('/').next().unwrap_or(path);
    let aside = is_aside(path);
    if aside && !is_tested(path) {
        return None;
    }
    let text = read(file)?;
    let lines = text.lines().filter(|l| !l.trim().is_empty()).count();
    // A very long line means that a program wrote it.
    if text.len() / lines.max(1) > 400 {
        return None;
    }
    let mut found = Read {
        language,
        lines,
        start: None,
        outline: None,
    };
    if aside || language == "SQL" {
        return Some(found);
    }
    found.start = start(&name.to_ascii_lowercase(), language, &text).map(|why| {
        let (path, why) = (path.to_owned(), why.to_owned());
        (depth, Start { path, why })
    });
    let names = names(&text, language);
    if !names.is_empty() || lines >= 20 {
        // Many definitions say more than many lines, and files near the top
        // more than deep ones.
        let weight = (names.len().min(60) * 10 + lines.min(1500) / 5) / (depth + 2);
        let outline = Outline {
            path: path.to_owned(),
            lines,
            about: about(&text),
            names: names.into_iter().take(MAX_NAMES).collect(),
        };
        found.outline = Some((weight, outline));
    }
    Some(found)
}

fn start(name: &str, language: &str, text: &str) -> Option<&'static str> {
    static JAVA: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"\bstatic\s+(?:async\s+)?(?:void|int|Task(?:<int>)?)\s+[Mm]ain\s*\(")
    });
    static C: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"(?m)^\s*(?:int|void|auto)\s+(?:WINAPI\s+|APIENTRY\s+)?w?(?:[Ww]in)?[Mm]ain\s*\(")
    });
    let named = match language {
        "Rust" => text.contains("fn main(") && name != "build.rs",
        "Go" => text.contains("func main("),
        "Python" => text.contains("__name__ ==") || name == "__main__.py",
        "Java" | "C#" => JAVA.is_match(text) || name == "program.cs",
        "Kotlin" => text.contains("fun main("),
        "C" | "C++" | "Objective-C" => C.is_match(text),
        "Swift" => text.contains("@main"),
        "Dart" => name == "main.dart",
        "TypeScript" | "JavaScript" | "Vue" => {
            ["main.", "index.", "server.", "app."]
                .iter()
                .any(|s| name.starts_with(s))
                && [
                    "createRoot(",
                    ".listen(",
                    "createApp(",
                    "app.whenReady",
                    "ReactDOM.render",
                ]
                .iter()
                .any(|t| text.contains(t))
        }
        _ => false,
    };
    named.then_some("The program starts in this file.")
}

/// The licence, the start and the commands that a manifest states.
fn manifest(
    path: &str,
    name: &str,
    text: &str,
    project: &mut Project,
    starts: &mut Vec<(usize, Start)>,
) {
    let depth = path.matches('/').count();
    let folder = path.rsplit_once('/').map_or("", |p| p.0);
    let mut license = |found: Option<&str>| {
        if project.license.is_none() && depth <= 1 {
            project.license = found.filter(|l| l.len() < 60).map(str::to_owned);
        }
    };
    if name == "package.json" && depth <= 1 {
        let package: Value = serde_json::from_str(text).unwrap_or_default();
        let get = |part: &str, long: std::ops::RangeInclusive<usize>| {
            let said = package[part].as_str()?.trim();
            long.contains(&said.chars().count())
                .then(|| said.to_owned())
        };
        project.name = project.name.take().or_else(|| get("name", 2..=60));
        let about = get("description", 8..=300).map(|a| (a, path.to_owned()));
        project.about = project.about.take().or(about);
    }
    if project.name.is_none() && depth <= 1 {
        static NAME: LazyLock<Regex> =
            LazyLock::new(|| pattern(r#"(?m)^\s*(?:"name"|name)\s*[:=]\s*"([^"]{2,60})""#));
        project.name = NAME.captures(text).map(|n| n[1].to_owned());
    }
    if project.about.is_none() && depth <= 1 {
        static ABOUT: LazyLock<Regex> = LazyLock::new(|| {
            pattern(r#"(?m)^\s*(?:"description"|description)\s*[:=]\s*"([^"\\]{8,300})""#)
        });
        let found = ABOUT.captures(text).map(|a| a[1].to_owned());
        project.about = found.map(|a| (a, path.to_owned()));
    }
    let mut order = |text: String| {
        let place = path.to_owned();
        if !project.commands.iter().any(|c: &Order| c.text == text) {
            project.commands.push(Order { text, place });
        }
    };
    match name {
        "package.json" => {
            let package: Value = serde_json::from_str(text).unwrap_or_default();
            license(package["license"].as_str());
            for (name, what) in package["scripts"].as_object().into_iter().flatten() {
                let what: String = what
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(120)
                    .collect();
                order(format!("npm run {name}: {what}"));
            }
            let bin = &package["bin"];
            let programs = bin.as_str().into_iter();
            let programs = programs.chain(
                bin.as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b.1.as_str()),
            );
            for main in programs.chain(package["main"].as_str()).take(4) {
                let main = main.trim_start_matches("./");
                let path = if folder.is_empty() {
                    main.to_owned()
                } else {
                    format!("{folder}/{main}")
                };
                let why = format!("{name} names it as the start.");
                starts.push((depth, Start { path, why }));
            }
        }
        "cargo.toml" => {
            let cargo: toml::Table = text.parse().unwrap_or_default();
            let get = |part: &str| cargo.get(part)?.get("license")?.as_str();
            license(get("package").or_else(|| {
                cargo
                    .get("workspace")?
                    .get("package")?
                    .get("license")?
                    .as_str()
            }));
            if depth == 0 {
                order("cargo build".into());
            }
        }
        "pyproject.toml" => {
            let python: toml::Table = text.parse().unwrap_or_default();
            let stated = python.get("project").and_then(|p| p.get("license"));
            license(stated.and_then(|l| l.as_str().or_else(|| l.get("text")?.as_str())));
            let scripts = python.get("project").and_then(|p| p.get("scripts"));
            for (name, what) in scripts.and_then(|s| s.as_table()).into_iter().flatten() {
                order(format!("{name}: {}", what.as_str().unwrap_or_default()));
            }
        }
        "composer.json" => {
            let package: Value = serde_json::from_str(text).unwrap_or_default();
            license(package["license"].as_str());
        }
        "makefile" => {
            static TARGET: LazyLock<Regex> =
                LazyLock::new(|| pattern(r"(?m)^([a-z][a-z0-9_-]{1,30}):(?:[^=]|$)"));
            for hit in TARGET.captures_iter(text).take(12) {
                order(format!("make {}", &hit[1]));
            }
        }
        _ => {}
    }
}

/// A library that a manifest asks for: name, version and kind.
pub type Wanted = (String, Option<String>, &'static str);

/// The libraries in a list such as `requirements.txt`.
pub fn libraries(path: &str, text: &str) -> Vec<Wanted> {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let mut found: Vec<Wanted> = Vec::new();
    /// Finds a name and maybe a version in each match.
    fn all(found: &mut Vec<Wanted>, rule: &Regex, text: &str, kind: &'static str) {
        for hit in rule.captures_iter(text) {
            let version = hit.get(2).map(|v| v.as_str().to_owned());
            found.push((hit[1].to_owned(), version, kind));
        }
    }
    macro_rules! rule {
        ($text:expr) => {{
            static RULE: LazyLock<Regex> = LazyLock::new(|| pattern($text));
            &*RULE
        }};
    }
    match &*name {
        "cargo.toml" => cargo(text, &mut found),
        "go.mod" => {
            let rule = rule!(
                r"(?m)^\s*(?:require\s+)?([a-z0-9.-]+\.[a-z]+/[^\s]+)\s+(v\d[^\s/]*)(?:\s*$|\s+//\s*$)"
            );
            all(&mut found, rule, text, "Go module");
        }
        "pyproject.toml" => python(text, &mut found),
        "pipfile" => {
            let file: toml::Table = text.parse().unwrap_or_default();
            let list = file.get("packages").and_then(|p| p.as_table());
            for (name, version) in list.into_iter().flatten() {
                let version = version.as_str().map(str::to_owned);
                found.push((name.clone(), version, "Python package"));
            }
        }
        "setup.py" | "setup.cfg" => {
            let block = rule!(r"(?s)install_requires\s*=\s*\[?(.{0,3000}?)(?:\]|\n\S|\z)");
            if let Some(list) = block.captures(text) {
                for line in list[1].split(['\n', ',']) {
                    found.extend(requirement(line.trim().trim_matches(['"', '\''])));
                }
            }
        }
        "pom.xml" => {
            let rule = rule!(
                r"(?s)<dependency>.{0,400}?<artifactId>([^<$]{2,80})</artifactId>\s*(?:<version>([^<$]{1,40})</version>)?"
            );
            all(&mut found, rule, text, "Java library");
        }
        "build.gradle" | "build.gradle.kts" => {
            let rule = rule!(
                r#"(?m)^\s*(?:implementation|api|compileOnly|runtimeOnly|kapt|ksp)\s*\(?\s*(?:platform\()?["']([\w.-]+:[\w.-]+)(?::([\w.+-]+))?"#
            );
            all(&mut found, rule, text, "Java library");
        }
        "libs.versions.toml" => {
            let rule =
                rule!(r#"(?:module\s*=\s*"|group\s*=\s*"[^"]+",\s*name\s*=\s*")([\w.:-]+)""#);
            all(&mut found, rule, text, "Java library");
        }
        "packages.config" => {
            let rule = rule!(r#"<package\s+id="([^"]+)"\s+version="([^"]+)""#);
            all(&mut found, rule, text, ".NET package");
        }
        "gemfile" => {
            let rule = rule!(r#"(?m)^\s*gem\s+["']([\w-]+)["'](?:,\s*["']([^"']+)["'])?"#);
            all(&mut found, rule, text, "Ruby package");
        }
        "podfile" => {
            let rule = rule!(r#"(?m)^\s*pod\s+["']([\w/+-]+)["'](?:,\s*["']([^"']+)["'])?"#);
            all(&mut found, rule, text, "Apple library");
        }
        "package.swift" => {
            let rule = rule!(
                r#"\.package\([^)]{0,80}?url:\s*"[^"]*/([\w.-]+?)(?:\.git)?"(?:[^)]{0,40}?"(\d[^"]*)")?"#
            );
            all(&mut found, rule, text, "Apple library");
        }
        "mix.exs" => {
            let rule = rule!(r#"\{:(\w+),\s*"([^"]+)""#);
            all(&mut found, rule, text, "Elixir package");
        }
        "pubspec.yaml" => {
            // Only the block after `dependencies:`, one step to the right.
            let rule = rule!(r"(?m)^  ([a-z][a-z0-9_]{1,50}):\s*(\^?\d[\w.+-]*)?\s*$");
            let start = text
                .find("\ndependencies:")
                .map_or(text.len(), |at| at + 14);
            let rest = &text[start..];
            let end = rest.find("\ndev_dependencies:").unwrap_or(rest.len());
            all(&mut found, rule, &rest[..end], "Dart package");
        }
        "composer.json" => {
            let package: Value = serde_json::from_str(text).unwrap_or_default();
            for (name, version) in package["require"].as_object().into_iter().flatten() {
                // PHP itself and its built-in parts have no maker in the name.
                if name.contains('/') {
                    let version = version.as_str().map(str::to_owned);
                    found.push((name.clone(), version, "PHP package"));
                }
            }
        }
        "vcpkg.json" => {
            let package: Value = serde_json::from_str(text).unwrap_or_default();
            for entry in package["dependencies"].as_array().into_iter().flatten() {
                if let Some(name) = entry.as_str().or(entry["name"].as_str()) {
                    found.push((name.to_owned(), None, "C or C++ library"));
                }
            }
        }
        "conanfile.txt" => {
            let rule = rule!(r"(?m)^([a-z][\w.+-]+)/([\d][\w.+-]*)");
            all(&mut found, rule, text, "C or C++ library");
        }
        "cmakelists.txt" => {
            let rule = rule!(r"(?i)\bfind_package\s*\(\s*([A-Za-z][\w+-]*)(?:\s+(\d[\d.]*))?");
            all(&mut found, rule, text, "C or C++ library");
        }
        _ if [".csproj", ".vbproj", ".fsproj"]
            .iter()
            .any(|e| name.ends_with(e)) =>
        {
            let rule = rule!(r#"<PackageReference\s+Include="([^"]+)"(?:\s+Version="([^"]+)")?"#);
            all(&mut found, rule, text, ".NET package");
        }
        _ if name.starts_with("requirements") => {
            found.extend(text.lines().filter_map(requirement));
        }
        _ => {}
    }
    found
}

/// A line such as `requests[socks]>=2.31 ; python_version > "3.8"`.
fn requirement(line: &str) -> Option<Wanted> {
    static RULE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^([A-Za-z][A-Za-z0-9._-]{0,80})(?:\[[^\]]*\])?\s*(?:[=<>!~]=?=?\s*([0-9][^\s,;#]*))?(?:\s*[,;#@(].*)?$",
        )
    });
    let hit = RULE.captures(line.trim())?;
    let version = hit.get(2).map(|v| v.as_str().to_owned());
    Some((hit[1].to_owned(), version, "Python package"))
}

fn cargo(text: &str, found: &mut Vec<Wanted>) {
    let file: toml::Table = text.parse().unwrap_or_default();
    let mut lists: Vec<&toml::Value> = file.get("dependencies").into_iter().collect();
    lists.extend(file.get("workspace").and_then(|w| w.get("dependencies")));
    let targets = file.get("target").and_then(|t| t.as_table());
    for (_, target) in targets.into_iter().flatten() {
        lists.extend(target.get("dependencies"));
    }
    for (name, entry) in lists.into_iter().filter_map(|l| l.as_table()).flatten() {
        // The project's own parts.
        if entry.get("path").is_some() || entry.get("workspace").is_some() {
            continue;
        }
        let version = entry.as_str().or_else(|| entry.get("version")?.as_str());
        let name = entry
            .get("package")
            .and_then(|p| p.as_str())
            .unwrap_or(name);
        found.push((name.to_owned(), version.map(str::to_owned), "Rust crate"));
    }
}

fn python(text: &str, found: &mut Vec<Wanted>) {
    let file: toml::Table = text.parse().unwrap_or_default();
    let project = file.get("project");
    let list = project.and_then(|p| p.get("dependencies")?.as_array());
    let extra = project.and_then(|p| p.get("optional-dependencies")?.as_table());
    let extra = extra
        .into_iter()
        .flatten()
        .filter(|(name, _)| !matches!(&***name, "dev" | "test" | "tests" | "docs" | "lint"))
        .filter_map(|(_, list)| list.as_array());
    for line in list.into_iter().chain(extra).flatten() {
        found.extend(line.as_str().and_then(requirement));
    }
    let poetry = file
        .get("tool")
        .and_then(|t| t.get("poetry")?.get("dependencies")?.as_table());
    for (name, version) in poetry.into_iter().flatten() {
        if name != "python" {
            let version = version
                .as_str()
                .or_else(|| version.get("version")?.as_str());
            found.push((name.clone(), version.map(str::to_owned), "Python package"));
        }
    }
}

/// Libraries that decide how the whole app is made.
const FRAMEWORKS: [(&str, &str); 62] = [
    ("electron", "Electron (a website packed as a desktop app)"),
    ("tauri", "Tauri (web pages in a Rust app)"),
    ("next", "Next.js (websites with React)"),
    ("nuxt", "Nuxt (websites with Vue)"),
    ("react-native", "React Native (phone apps)"),
    ("expo", "Expo (phone apps with React Native)"),
    ("react", "React (web pages)"),
    ("vue", "Vue (web pages)"),
    ("svelte", "Svelte (web pages)"),
    ("@angular/core", "Angular (web pages)"),
    ("solid-js", "Solid (web pages)"),
    ("express", "Express (a web server in JavaScript)"),
    ("fastify", "Fastify (a web server in JavaScript)"),
    ("@nestjs/core", "NestJS (a web server in TypeScript)"),
    ("hono", "Hono (a web server in JavaScript)"),
    ("three", "Three.js (3D pictures)"),
    ("phaser", "Phaser (games)"),
    ("django", "Django (websites in Python)"),
    ("flask", "Flask (a web server in Python)"),
    ("fastapi", "FastAPI (a web server in Python)"),
    ("starlette", "Starlette (a web server in Python)"),
    ("streamlit", "Streamlit (data pages in Python)"),
    ("gradio", "Gradio (pages for AI models in Python)"),
    ("pyqt5", "Qt (windows, from Python)"),
    ("pyqt6", "Qt (windows, from Python)"),
    ("pyside6", "Qt (windows, from Python)"),
    ("customtkinter", "CustomTkinter (windows in Python)"),
    ("kivy", "Kivy (windows and phone apps in Python)"),
    ("pygame", "Pygame (games in Python)"),
    ("scrapy", "Scrapy (reading websites in Python)"),
    ("torch", "PyTorch (machine learning)"),
    ("tensorflow", "TensorFlow (machine learning)"),
    ("axum", "Axum (a web server in Rust)"),
    ("actix-web", "Actix Web (a web server in Rust)"),
    ("rocket", "Rocket (a web server in Rust)"),
    ("egui", "egui (windows in Rust)"),
    ("eframe", "egui (windows in Rust)"),
    ("iced", "Iced (windows in Rust)"),
    ("slint", "Slint (windows in Rust)"),
    ("bevy", "Bevy (games in Rust)"),
    ("ratatui", "Ratatui (screens in a terminal)"),
    ("github.com/gin-gonic/gin", "Gin (a web server in Go)"),
    ("github.com/labstack/echo/v4", "Echo (a web server in Go)"),
    ("github.com/gofiber/fiber/v2", "Fiber (a web server in Go)"),
    ("github.com/spf13/cobra", "Cobra (terminal commands in Go)"),
    (
        "github.com/charmbracelet/bubbletea",
        "Bubble Tea (screens in a terminal)",
    ),
    (
        "github.com/wailsapp/wails/v2",
        "Wails (web pages in a Go app)",
    ),
    ("fyne.io/fyne/v2", "Fyne (windows in Go)"),
    ("spring-boot-starter", "Spring Boot (a web server in Java)"),
    (
        "spring-boot-starter-web",
        "Spring Boot (a web server in Java)",
    ),
    ("quarkus-core", "Quarkus (a web server in Java)"),
    (
        "androidx.compose.ui:ui",
        "Jetpack Compose (Android screens)",
    ),
    ("androidx.appcompat:appcompat", "Android app"),
    ("avalonia", "Avalonia (windows in .NET)"),
    (
        "microsoft.maui.controls",
        ".NET MAUI (windows and phone apps)",
    ),
    ("rails", "Ruby on Rails (websites)"),
    ("sinatra", "Sinatra (a web server in Ruby)"),
    ("laravel/framework", "Laravel (websites in PHP)"),
    ("symfony/framework-bundle", "Symfony (websites in PHP)"),
    ("flutter", "Flutter (phone and desktop apps)"),
    ("phoenix", "Phoenix (websites in Elixir)"),
    ("qt6", "Qt (windows in C++)"),
];

/// What a project is built on, from its files: name and reason.
pub(crate) fn stack(project: &Project, files: &[Entry]) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut add = |name: &str, why: String| {
        if !found.iter().any(|f| f.0 == name) {
            found.push((name.to_owned(), why));
        }
    };
    for file in files {
        let path = file.relative.as_str();
        let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
        if is_aside(path) || path.matches('/').count() > 5 {
            continue;
        }
        match &*name {
            "project.godot" => add("Godot game engine", format!("{path} is there.")),
            "projectversion.txt" => add("Unity game engine", format!("{path} is there.")),
            "androidmanifest.xml" => add("Android app", format!("{path} is there.")),
            "info.plist" if path.contains(".xcodeproj") => {
                add("Apple app", format!("{path} is there."))
            }
            "dockerfile" => add(
                "Docker (it can run in a container)",
                format!("{path} is there."),
            ),
            _ if name == "package.json" || is_manifest(&name) => {
                let Some(text) = read(file) else { continue };
                let mut wanted: Vec<String> =
                    libraries(path, &text).into_iter().map(|l| l.0).collect();
                if name == "package.json" {
                    let package: Value = serde_json::from_str(&text).unwrap_or_default();
                    for list in ["dependencies", "devDependencies", "peerDependencies"] {
                        let list = package[list].as_object().into_iter().flatten();
                        wanted.extend(list.map(|(name, _)| name.clone()));
                    }
                }
                for (library, title) in FRAMEWORKS {
                    if wanted.iter().any(|w| w.eq_ignore_ascii_case(library)) {
                        add(title, format!("{path} asks for {library}."));
                    }
                }
                for (mark, title) in [
                    ("<UseWPF>true", "WPF (windows in .NET)"),
                    ("<UseWindowsForms>true", "Windows Forms (windows in .NET)"),
                    (
                        "Microsoft.NET.Sdk.Web",
                        "ASP.NET Core (a web server in .NET)",
                    ),
                    ("Microsoft.WindowsAppSDK", "WinUI (windows in .NET)"),
                ] {
                    if name.ends_with(".csproj") && text.contains(mark) {
                        add(title, format!("{path} says so."));
                    }
                }
            }
            _ => {}
        }
    }
    let all: usize = project.languages.iter().map(|l| l.lines).sum();
    for l in &project.languages {
        // A few helper scripts aren't what it is built on.
        if l.lines * 20 >= all {
            let share = (l.lines * 100).div_ceil(all.max(1));
            let files = match l.files {
                1 => "1 file holds".to_owned(),
                n => format!("{n} files hold"),
            };
            let why = format!("{files} {share}% of its lines of code.");
            add(&l.name, why);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, text: &str) -> Vec<String> {
        libraries(path, text)
            .into_iter()
            .map(|(name, version, _)| format!("{name} {}", version.unwrap_or_default()))
            .collect()
    }

    #[test]
    fn source_code_is_told_from_an_installed_app() {
        let is = |names: &[&str]| {
            let entry = |name: &&str| Entry {
                path: name.into(),
                relative: (*name).to_owned(),
                size: 10,
                online_only: false,
            };
            is_project(&names.iter().map(entry).collect::<Vec<_>>())
        };
        let many: Vec<String> = (0..10).map(|n| format!("note{n}.txt")).collect();
        let mut many: Vec<&str> = many.iter().map(String::as_str).collect();
        for project in [
            &["Cargo.toml", "src/main.rs", "helper.dll"][..],
            &["a/b/c/Cargo.toml", "a/b/c/main.rs"],
            &["deep/in/x.py", "deep/in/y.py"],
            &["run.py", "notes.txt"],
            &["package.json", "yarn.lock", "x.js", "tool.exe"],
        ] {
            assert!(is(project), "{project:?}");
        }
        many[0] = "run.py";
        assert!(is(&many));
        many.push("one-more.txt");
        assert!(!is(&many));
        for app in [
            &["readme.txt"][..],
            &["Cargo.toml"],
            &["tool.exe", "run.py"],
            &["tool.exe", "a/x.py", "a/y.py"],
            &["a/b/c/d/Cargo.toml", "a/b/c/d/main.rs"],
            &["in/x.py", "a.txt"],
            &["package.json", "x.js", "tool.exe"],
            &["node_modules/a/x.js", "node_modules/a/y.js"],
        ] {
            assert!(!is(app), "{app:?}");
        }
    }

    #[test]
    fn a_file_is_described_by_its_first_whole_sentence() {
        let text = "// Counts the lines of every shelf. It is only for its makers.\n";
        let first = "Counts the lines of every shelf.";
        assert_eq!(about(text).as_deref(), Some(first));
        assert_eq!(about("// Copyright 2026 by some people\n"), None);
        assert_eq!(about("let a = 1;\n"), None);
    }

    #[test]
    fn a_browser_extension_is_a_project_only_with_its_package_list() {
        let dir = tempfile::tempdir().unwrap();
        let read = |names: &[&str]| {
            for name in names {
                let path = dir.path().join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, r#"{"manifest_version": 3}"#).unwrap();
            }
            let limits = crate::folder::Limits::default();
            is_project(&crate::folder::walk(dir.path(), &limits, &mut Vec::new()))
        };
        assert!(!read(&["manifest.json", "a.js", "b.js"]));
        assert!(!read(&["x/y/package.json"]));
        assert!(read(&["package.json"]));
    }

    #[test]
    fn reads_the_lists_of_libraries_of_many_languages() {
        for (path, text, wanted) in [
            (
                "Cargo.toml",
                "[dependencies]\nserde = \"1\"\nmine = { path = \"../x\" }\nre = { package = \"regex\", version = \"1.2\" }\n[target.'cfg(windows)'.dependencies]\nwindows = \"0.5\"",
                vec!["regex 1.2", "serde 1", "windows 0.5"],
            ),
            (
                "go.mod",
                "module x\ngo 1.22\nrequire (\n\tgithub.com/a/b v1.2.3\n\tgolang.org/x/y v0.1.0 // indirect\n)\n",
                vec!["github.com/a/b v1.2.3"],
            ),
            (
                "requirements-dev.txt",
                "# tools\nrequests[socks]>=2.31 ; python_version > \"3.8\"\nflask\n-r other.txt\n",
                vec!["requests 2.31", "flask "],
            ),
            (
                "pyproject.toml",
                "[project]\ndependencies = [\"httpx==0.27\"]\n[project.optional-dependencies]\ntest = [\"pytest\"]\n[tool.poetry.dependencies]\npython = \"^3.9\"\nrich = \"^13\"",
                vec!["httpx 0.27", "rich ^13"],
            ),
            (
                "setup.py",
                "setup(name='x', install_requires=[\n 'numpy>=1.2',\n \"six\"], extras_require={})",
                vec!["numpy 1.2", "six "],
            ),
            (
                "pom.xml",
                "<dependency><groupId>g</groupId><artifactId>gson</artifactId>\n<version>2.10</version></dependency>",
                vec!["gson 2.10"],
            ),
            (
                "app/build.gradle.kts",
                "dependencies {\n  implementation(\"com.squareup.okhttp3:okhttp:4.12.0\")\n  testImplementation(\"junit:junit:4\")\n}",
                vec!["com.squareup.okhttp3:okhttp 4.12.0"],
            ),
            (
                "App.csproj",
                "<PackageReference Include=\"NAudio\" Version=\"2.2.1\" />",
                vec!["NAudio 2.2.1"],
            ),
            (
                "Gemfile",
                "gem 'rails', '~> 7.1'\ngem \"pg\"",
                vec!["rails ~> 7.1", "pg "],
            ),
            (
                "composer.json",
                r#"{"require":{"php":">=8","laravel/framework":"^11"}}"#,
                vec!["laravel/framework ^11"],
            ),
            (
                "pubspec.yaml",
                "name: x\ndependencies:\n  flutter:\n    sdk: flutter\n  http: ^1.2.0\ndev_dependencies:\n  lints: ^3.0.0\n",
                vec!["flutter ", "http ^1.2.0"],
            ),
            (
                "Package.swift",
                ".package(url: \"https://github.com/Alamofire/Alamofire.git\", from: \"5.9.0\")",
                vec!["Alamofire 5.9.0"],
            ),
            (
                "CMakeLists.txt",
                "find_package(Qt6 6.5 REQUIRED)",
                vec!["Qt6 6.5"],
            ),
        ] {
            assert_eq!(found(path, text), wanted, "{path}");
        }
        for broken in ["Cargo.toml", "pyproject.toml", "composer.json", "pom.xml"] {
            assert!(found(broken, "{[<\0").is_empty());
        }
    }

    #[test]
    fn finds_what_a_file_defines_and_says() {
        let rust = "//! Keeps notes in one file.\n//! More.\n\npub struct Note;\nimpl Note {\n    pub async fn save_all() {}\n}\n";
        assert_eq!(names(rust, "Rust"), ["Note", "save_all"]);
        assert_eq!(about(rust).unwrap(), "Keeps notes in one file. More.");
        let python = "#!/usr/bin/env python\n\"\"\"Reads the weather from a station.\"\"\"\nimport x\nclass Station:\n    def read_wind(self): pass\n";
        assert_eq!(names(python, "Python"), ["Station", "read_wind"]);
        assert_eq!(about(python).unwrap(), "Reads the weather from a station.");
        let long = "'''Reads the weather\nfrom an old station.\n'''\ndef _hidden(): pass\ndef test_it(): pass\ndef shown(): pass\n";
        assert_eq!(names(long, "Python"), ["shown"]);
        assert_eq!(
            about(long).unwrap(),
            "Reads the weather from an old station."
        );
        let web = "// Copyright by someone else here\nexport const useNotes = () => 1\nexport default function App() {}\n";
        assert_eq!(names(web, "TypeScript"), ["useNotes", "App"]);
        assert_eq!(about(web), None);
        let java = "public class Bank {\n  public static List<String> listAccounts(int a) {\n";
        assert_eq!(names(java, "Java"), ["Bank", "listAccounts"]);
        let go = "func (s *Server) Handle(w int) {}\n";
        assert_eq!(names(go, "Go"), ["Handle"]);
        let c = "static int read_disk(const char *p)\n{\n";
        assert_eq!(names(c, "C"), ["read_disk"]);
    }

    #[test]
    fn licences_are_recognised_by_their_words() {
        let mit =
            "Copyright (c) 2026 X\n\nPermission is hereby granted, free\nof charge, to any person";
        assert_eq!(license_name(mit), Some("MIT"));
        let gpl = "GNU GENERAL PUBLIC LICENSE\n Version 3, 29 June 2007";
        assert_eq!(license_name(gpl), Some("GPL-3.0"));
        assert_eq!(license_name("Hello"), None);
    }

    #[test]
    fn asides_are_told_from_the_app() {
        for aside in [
            "tests/a.rs",
            "src/a.test.ts",
            "a/test_x.py",
            "FooTest.java",
            "x.min.js",
        ] {
            assert!(is_aside(aside), "{aside}");
        }
        for own in ["src/latest.rs", "contest/main.py", "src/testimony.ts"] {
            assert!(!is_aside(own), "{own}");
        }
    }
}
