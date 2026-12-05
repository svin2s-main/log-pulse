mod cli;
mod dedup;
mod export;
mod level;
mod normalizer;
mod reader;

use clap::Parser;
use cli::Cli;

fn main() {
    let cli = Cli::parse();

    if let Err(err) = reader::run(&cli) {
        eprintln!("log-pulse error: {err}");
        std::process::exit(1);
    }
}
