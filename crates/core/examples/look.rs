//! Prints a short first look, or the full report with `--json`.
//! cargo run --release -p basira-core --example look -- FILE [RULES_FOLDER] [--json]

use basira_core::{Options, analyze_file};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = args.iter().any(|a| a == "--json");
    args.retain(|a| a != "--json");
    let Some(file) = args.first() else {
        return Err("usage: look FILE [RULES_FOLDER] [--json]".into());
    };
    let options = Options {
        rule_dirs: args[1..].iter().map(PathBuf::from).collect(),
        ..Options::default()
    };
    let report = analyze_file(&PathBuf::from(file), &options)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!("{}  ({} bytes)", report.file.name, report.file.size);
    println!("Type:    {}", report.identity.description);
    println!("SHA-256: {}", report.hashes.sha256);
    if let Some(s) = &report.structure {
        println!(
            "Inside:  {} sections, {} imports, {} exports, {} resources",
            s.sections.len(),
            s.imports.total,
            s.exports.total,
            s.resources.total
        );
        for (group, names) in &s.imports.groups {
            println!("         {group:?}: {}", names.len());
        }
        for warning in &s.warnings {
            println!("         {warning}");
        }
    }
    println!(
        "Strings: {} found, {:?}",
        report.strings.found, report.strings.counts
    );
    println!(
        "YARA:    {:?}, {} rules (cached: {}), {} files skipped, {} matches",
        report.yara.status,
        report.yara.rules_loaded,
        report.yara.from_cache,
        report.yara.skipped.len(),
        report.yara.matches.len()
    );
    println!(
        "\nRisk score: {}/100 ({:?})",
        report.score.value, report.score.level
    );
    for reason in &report.score.reasons {
        println!("  +{:<3} {}", reason.points, reason.text);
    }
    for note in &report.notes {
        println!("  note {note}");
    }
    println!("\nDone in {} ms", report.elapsed_ms);
    Ok(())
}
