mod dispatch;
mod tools;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;

use crate::dispatch::{Config, generate_thumbnail};
use crate::tools::Toolset;

#[derive(Parser, Debug)]
#[command(name = "generate-thumbnail")]
#[command(about = "Generate a PNG thumbnail for a file", version)]
struct Cli {
    /// Path to input file
    input_path: PathBuf,
    /// Path to output PNG file
    output_path: PathBuf,
    /// Max side length in pixels
    #[arg(long, default_value_t = 320, value_parser = clap::value_parser!(u32).range(1..))]
    size: u32,
    /// Per-command timeout in seconds
    #[arg(long, default_value_t = 15, value_parser = clap::value_parser!(u64).range(1..))]
    timeout: u64,
    /// 1-indexed page number for PDFs/Office docs
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    page: u32,
    /// Print handler and command details
    #[arg(long)]
    verbose: bool,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(message) = run(cli).await {
        eprintln!("{message}");
        std::process::exit(4);
    }
}

async fn run(cli: Cli) -> Result<(), String> {
    validate_input(&cli.input_path)?;
    validate_output(&cli.output_path)?;

    let config = Config {
        input_path: cli.input_path,
        output_path: cli.output_path,
        size: cli.size,
        timeout: Duration::from_secs(cli.timeout),
        page: cli.page,
        verbose: cli.verbose,
    };

    let tools = Toolset::discover();
    generate_thumbnail(&config, &tools)
        .await
        .map_err(|err| err.to_string())
}

fn validate_input(path: &Path) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|err| format!("input not readable: {err}"))?;
    if !metadata.is_file() {
        return Err("input path must be a file".to_string());
    }
    fs::File::open(path).map_err(|err| format!("input not readable: {err}"))?;
    Ok(())
}

fn validate_output(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        return Err("output path is a directory".to_string());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("cannot create output dir: {err}"))?;
    }
    Ok(())
}
