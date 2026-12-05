//! Check XARF reports and say what is wrong with them.
//!
//! ```sh
//! cargo run --example lint -- tests/spec_samples/messaging-spam.json
//! cargo run --example lint -- --strict report.json other.json
//! cat report.json | cargo run --example lint
//! ```

use std::io::Read;
use std::process::ExitCode;

use xarf::Options;

fn main() -> ExitCode {
    let mut options = Options::new().show_missing_optional(true);
    let mut paths = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--strict" => options = options.strict(true),
            _ => paths.push(arg),
        }
    }
    if paths.is_empty() {
        paths.push("-".into());
    }

    let mut failed = false;
    for path in &paths {
        let json = match read(path) {
            Ok(json) => json,
            Err(e) => {
                eprintln!("{path}: {e}");
                failed = true;
                continue;
            }
        };
        let result = match xarf::parse_with_options(&json, options) {
            Ok(result) => result,
            Err(e) => {
                println!("{path}: {e}");
                failed = true;
                continue;
            }
        };

        match &result.report {
            Some(report) => println!(
                "{path}: {}/{} about {}",
                report.category, report.type_, report.source_identifier
            ),
            None => println!("{path}: no usable report"),
        }
        for error in &result.errors {
            println!("  error    {error}");
        }
        for warning in &result.warnings {
            println!("  warning  {warning}");
        }
        for info in result.info.iter().flatten() {
            println!("  missing  {info}");
        }
        for evidence in result
            .report
            .iter()
            .flat_map(|r| r.evidence.iter().flatten())
        {
            if let Err(e) = evidence.verify() {
                println!("  evidence {e}");
            }
        }
        failed |= !result.is_valid();
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn read(path: &str) -> std::io::Result<String> {
    if path == "-" {
        let mut json = String::new();
        std::io::stdin().read_to_string(&mut json)?;
        Ok(json)
    } else {
        std::fs::read_to_string(path)
    }
}
