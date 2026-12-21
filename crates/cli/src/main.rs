use clap::Parser;

/// Basira: a fast, read-only first look at any file.
#[derive(Parser)]
#[command(name = "basira", version = basira_core::version())]
struct Cli {}

fn main() {
    Cli::parse();
    println!(
        "Basira {} is set up. The scan command arrives in phase 3.",
        basira_core::version()
    );
}
