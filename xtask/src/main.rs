//! Build and release helpers for Folio.
//!
//! ```text
//! cargo xtask bundle [--universal] [--sign <identity>]
//! ```

mod bundle;
mod icns;
mod plist;

use std::process::ExitCode;

const USAGE: &str = "\
Usage: cargo xtask <command>

Commands:
  bundle    Build Folio.app for macOS into target/bundle/macos

Options for bundle:
  --universal          Build for Apple Silicon and Intel in one app
  --sign <identity>    Sign with this identity (default: ad-hoc)
  -h, --help           Show this help";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("bundle") => {
            bundle::Options::parse(&args[1..]).and_then(|options| bundle::run(&options))
        }
        Some("-h" | "--help") | None => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
