//! Short, coloured output. `anstream` drops the colours when the output is
//! saved to a file or `NO_COLOR` is set.

use anstream::{eprintln, println};
use basira_core::RuleSet;
use basira_core::report::{ImportGroup, Level, Report, StringKind, YaraStatus};
use basira_core::tools::{Status, ToolReport};
use serde::Serialize;
use std::io::Write;

const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const OFF: &str = "\x1b[0m";
const LISTED: usize = 5;

/// Text from a file could hold codes that control the terminal, or invisible
/// characters that reverse the text around them.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' | '\t' => ' ',
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '?',
            c if c.is_control() => '?',
            c => c,
        })
        .collect()
}

fn short(text: &str) -> String {
    let text = clean(text);
    match text.char_indices().nth(100) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    }
}

pub fn error(message: &str) {
    eprintln!("{RED}Error:{OFF} {}", clean(message));
}

pub fn json(value: &impl Serialize) -> Result<(), Box<dyn std::error::Error>> {
    // Not `println!`: a reader that stops early must not cause a crash.
    let mut out = std::io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, value)?;
    writeln!(out)?;
    Ok(())
}

pub fn apps(apps: &[basira_core::installed::App]) {
    for app in apps {
        let version = app.version.as_deref().unwrap_or_default();
        println!(
            "{BOLD}{}{OFF}  {DIM}{}{OFF}",
            short(&app.name),
            short(version)
        );
        println!("    {}", clean(&app.folder.to_string_lossy()));
    }
    println!("{} app(s)", apps.len());
}

pub fn first_look(report: &Report) {
    let file = &report.file;
    println!(
        "{BOLD}{}{OFF}  {DIM}{}{OFF}",
        clean(&file.name),
        size(file.size)
    );
    println!("Type:     {}", clean(&report.identity.description));
    println!("SHA-256:  {}", report.hashes.sha256);

    let (colour, level) = match report.score.level {
        Level::Low => (GREEN, "low"),
        Level::Medium => (YELLOW, "medium"),
        Level::High => (RED, "high"),
    };
    println!(
        "\n{BOLD}Risk score: {colour}{}/100 ({level}){OFF}",
        report.score.value
    );
    for reason in &report.score.reasons {
        println!(
            "  {colour}+{:<3}{OFF} {}",
            reason.points,
            clean(&reason.text)
        );
    }
    for note in &report.notes {
        println!("  {DIM}note{OFF} {}", clean(note));
    }

    if let Some(s) = &report.structure {
        println!(
            "\n{BOLD}Inside:{OFF} {} sections, {} imports, {} exports, {} resources",
            s.sections.len(),
            s.imports.total,
            s.exports.total,
            s.resources.total
        );
        let groups: Vec<String> = s
            .imports
            .groups
            .iter()
            .filter(|(group, _)| **group != ImportGroup::Other)
            .map(|(group, names)| format!("{} {}", group_name(*group), names.len()))
            .collect();
        if !groups.is_empty() {
            println!("  Windows functions by purpose: {}", groups.join(", "));
        }
    }

    let strings = &report.strings;
    println!("\n{BOLD}Strings:{OFF} {} found", strings.found);
    for (kind, name) in [
        (StringKind::Command, "commands"),
        (StringKind::Url, "links"),
        (StringKind::Ip, "IP addresses"),
        (StringKind::Domain, "domains"),
        (StringKind::Email, "emails"),
        (StringKind::RegistryKey, "registry keys"),
    ] {
        let Some(count) = strings.counts.get(&kind).filter(|n| **n > 0) else {
            continue;
        };
        println!("  {name} ({count}):");
        for item in strings.items.iter().filter(|i| i.kind == kind).take(LISTED) {
            println!("    {DIM}{}{OFF}", short(&item.text));
        }
        if *count > LISTED {
            println!("    {DIM}and {} more{OFF}", count - LISTED);
        }
    }

    let yara = &report.yara;
    match yara.status {
        YaraStatus::NoRules if yara.skipped.is_empty() => {
            println!("\n{BOLD}YARA rules:{OFF} none set up. Add a folder with --rules DIR.");
        }
        _ => {
            let problem = yara.error.as_deref().unwrap_or_default();
            println!(
                "\n{BOLD}YARA rules:{OFF} {} matched out of {}, {} broken. {}",
                yara.matches.len(),
                yara.rules_loaded,
                yara.skipped.len(),
                clean(problem)
            );
            for found in yara.matches.iter().take(LISTED * 2) {
                println!(
                    "  {YELLOW}{}{OFF} {DIM}{}{OFF}",
                    found.rule,
                    clean(&found.file)
                );
            }
            if yara.matches.len() > LISTED * 2 {
                println!("  {DIM}and {} more{OFF}", yara.matches.len() - LISTED * 2);
            }
        }
    }
}

fn group_name(group: ImportGroup) -> &'static str {
    match group {
        ImportGroup::Network => "network",
        ImportGroup::File => "files",
        ImportGroup::Registry => "registry",
        ImportGroup::ProcessInjection => "other programs",
        ImportGroup::Crypto => "encryption",
        ImportGroup::AntiDebug => "debugger checks",
        ImportGroup::Other => "other",
    }
}

pub fn tools_heading(deep: bool) {
    let wait = if deep {
        "deep mode, this can take minutes"
    } else {
        "a few seconds, up to 2 minutes for big files"
    };
    println!("\n{BOLD}Outside tools:{OFF} {DIM}{wait}{OFF}");
}

pub fn tool(report: &ToolReport) {
    let (colour, status) = match report.status {
        Status::Ok => (GREEN, "ok"),
        Status::NotInstalled => (DIM, "not installed"),
        Status::Skipped => (DIM, "left out"),
        Status::Timeout => (YELLOW, "too slow"),
        Status::Failed => (RED, "failed"),
    };
    let name = match report.tool.as_str() {
        "die" => "Detect It Easy",
        "rea" => "REA",
        "rea_analyze" => "REA deep",
        "floss" => "FLOSS",
        "7zip" => "7-Zip",
        "rea_managed" => "REA .NET",
        "kuna" => "Kuna",
        other => other,
    };
    let version = report.version.as_deref().unwrap_or_default();
    println!(
        "  {BOLD}{name}{OFF} {DIM}{}{OFF} {colour}{status}{OFF}: {}",
        clean(version),
        clean(&report.message)
    );
}

pub fn rules(set: &RuleSet) {
    println!("{GREEN}Working rules: {}{OFF}", set.count);
    if set.skipped.is_empty() {
        return;
    }
    println!("{RED}Broken: {}{OFF}", set.skipped.len());
    for skipped in &set.skipped {
        let reason = skipped.error.lines().next().unwrap_or_default();
        println!("  {}: {}", clean(&skipped.file), clean(reason));
    }
}

pub fn done(elapsed_ms: u64) {
    println!("\n{DIM}Done in {:.1} s{OFF}", elapsed_ms as f64 / 1000.0);
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_files_cannot_control_the_terminal() {
        assert_eq!(clean("a\x1b[2Jb\u{202e}c\u{9b}"), "a?[2Jb?c?");
        assert_eq!(clean("بصيرة"), "بصيرة");
        assert_eq!(short(&"é".repeat(150)).chars().count(), 103);
    }
}
