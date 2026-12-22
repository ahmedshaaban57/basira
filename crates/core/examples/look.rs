//! Prints a short first look, or the full report with `--json`.
//! cargo run --release -p basira-core --example look -- FILE [RULES_FOLDER] [--tools] [--deep] [--json]

use basira_core::{Config, Options, analyze_file, analyze_with_tools};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json = args.iter().any(|a| a == "--json");
    let deep = args.iter().any(|a| a == "--deep");
    let tools = deep || args.iter().any(|a| a == "--tools");
    args.retain(|a| !a.starts_with("--"));
    let Some(file) = args.first() else {
        return Err("usage: look FILE [RULES_FOLDER] [--tools] [--deep] [--json]".into());
    };
    let options = Options {
        rule_dirs: args[1..].iter().map(PathBuf::from).collect(),
        ..Options::default()
    };
    let file = PathBuf::from(file);
    let report = if tools {
        analyze_with_tools(&file, &options, &Config::load()?, deep)?
    } else {
        analyze_file(&file, &options)?
    };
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
    for tool in &report.tools {
        println!(
            "{}: {:?} in {} ms, version {}: {}",
            tool.tool,
            tool.status,
            tool.elapsed_ms,
            tool.version.as_deref().unwrap_or("?"),
            tool.message
        );
    }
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
