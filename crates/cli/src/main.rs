//! The `basira` command.

mod mcp;
mod print;
mod study;

use basira_core::scan::Request;
use basira_core::{RuleSet, tools};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

/// Basira: a fast, read-only first look at any file. It never runs the file.
#[derive(Parser)]
#[command(name = "basira", version = basira_core::version())]
struct Cli {
    /// Use this settings file instead of %APPDATA%\Basira\basira.toml
    #[arg(long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Study one file
    Scan {
        file: PathBuf,
        /// Print the full report as JSON
        #[arg(long)]
        json: bool,
        /// Run the slow tools too (FLOSS, REA with Ghidra, Kuna)
        #[arg(long, conflicts_with = "fast")]
        deep: bool,
        /// Only Basira's own first look, without outside tools
        #[arg(long)]
        fast: bool,
        /// Folder with YARA rules, instead of the ones in the settings file. Can be repeated
        #[arg(long, value_name = "DIR")]
        rules: Vec<PathBuf>,
    },
    /// Describe how an app is built: a file, or the folder of an installed app
    Blueprint {
        path: PathBuf,
        /// What the app is for, in your own words. It goes into the prompt for an AI
        #[arg(long, value_name = "TEXT", default_value = "")]
        about: String,
        /// Print the blueprint and the prompt as JSON, for other apps
        #[arg(long, conflicts_with = "out")]
        json: bool,
        /// Save the report and the blueprint in this folder instead of printing
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// Run the slow tools too
        #[arg(long, conflicts_with = "fast")]
        deep: bool,
        /// Only Basira's own look, without outside tools
        #[arg(long)]
        fast: bool,
    },
    /// Put two files or folders side by side
    Compare {
        a: PathBuf,
        b: PathBuf,
        /// Print the comparison as JSON, for other apps
        #[arg(long, conflicts_with = "out")]
        json: bool,
        /// Save the comparison in this folder instead of printing it
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// Only Basira's own look, without outside tools
        #[arg(long)]
        fast: bool,
    },
    /// List the installed apps and their folders, to know what to study
    Apps {
        /// Only apps with these words in their name or maker
        name: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Show which outside tools are installed
    Tools {
        #[arg(long)]
        json: bool,
    },
    /// Let an AI app such as Claude call Basira by itself (MCP over standard input and output)
    Mcp,
    /// Work with YARA rules
    Rules {
        #[command(subcommand)]
        command: RulesCommand,
    },
}

impl Command {
    fn wants_json(&self) -> bool {
        match self {
            Self::Scan { json, .. }
            | Self::Blueprint { json, .. }
            | Self::Compare { json, .. }
            | Self::Apps { json, .. }
            | Self::Tools { json }
            | Self::Rules {
                command: RulesCommand::Check { json, .. },
            } => *json,
            Self::Mcp => false,
        }
    }
}

#[derive(Subcommand)]
enum RulesCommand {
    /// Check that every rule in a folder works. Exits with 1 if one is broken
    Check {
        dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.command.wants_json();
    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            // An app that asked for JSON gets JSON, also when something fails.
            if json {
                let _ = print::json(&serde_json::json!({ "error": error.to_string() }));
            }
            print::error(&error.to_string());
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, Box<dyn std::error::Error>> {
    let config = cli.config;
    match cli.command {
        Command::Scan {
            file,
            json,
            deep,
            fast,
            rules,
        } => {
            let scan = Request {
                deep: if fast {
                    Some(false)
                } else {
                    deep.then_some(true)
                },
                tools: Some(!fast),
                rules: (!rules.is_empty()).then_some(rules),
                config,
                ..Request::default()
            }
            .prepare()?;
            if json {
                let report = scan.run(&file, |_| {}, &|_| {})?;
                print::json(&report)?;
            } else {
                let report = scan.run(
                    &file,
                    |report| {
                        print::first_look(report);
                        if scan.tools {
                            print::tools_heading(scan.deep);
                        }
                    },
                    &print::tool,
                )?;
                print::done(report.elapsed_ms);
            }
        }
        Command::Blueprint {
            path,
            about,
            json,
            out,
            deep,
            fast,
        } => {
            let request = Request {
                deep: if fast {
                    Some(false)
                } else {
                    deep.then_some(true)
                },
                tools: Some(!fast),
                config,
                ..Request::default()
            };
            study::blueprint(
                &path,
                &request.prepare()?,
                &about,
                study::To::new(json, out),
            )?;
        }
        Command::Compare {
            a,
            b,
            json,
            out,
            fast,
        } => {
            let request = Request {
                deep: Some(false),
                tools: Some(!fast),
                config,
                ..Request::default()
            };
            study::compare(&a, &b, &request.prepare()?, study::To::new(json, out))?;
        }
        Command::Apps { name, json } => {
            let apps = basira_core::installed::apps(&name.join(" "));
            if json {
                print::json(&apps)?;
            } else {
                print::apps(&apps);
            }
        }
        Command::Mcp => mcp::serve(config)?,
        Command::Tools { json } => {
            let request = Request {
                config,
                ..Request::default()
            };
            let list = tools::status(&request.load_config()?);
            if json {
                print::json(&list)?;
            } else {
                list.iter().for_each(print::tool);
            }
        }
        Command::Rules {
            command: RulesCommand::Check { dir, json },
        } => {
            if !dir.is_dir() {
                return Err(format!("{} is not a folder", dir.display()).into());
            }
            let set = RuleSet::load(&[dir], None);
            if json {
                print::json(&serde_json::json!({
                    "rules": set.count,
                    "broken": set.skipped,
                }))?;
            } else {
                print::rules(&set);
            }
            if !set.skipped.is_empty() {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
