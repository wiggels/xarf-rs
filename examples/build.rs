//! Build a phishing report and print it.
//!
//! ```sh
//! cargo run --example build
//! ```

use xarf::{Category, Contact, Evidence, ReportBuilder};

fn main() -> xarf::Result<()> {
    let reporter = Contact::new(
        "Example Security",
        "abuse@security.example",
        "security.example",
    );

    let screenshot = Evidence::new("text/html", "<html><body>Log in to your bank</body></html>")
        .with_description("Page as served on first visit");

    let mut report =
        ReportBuilder::new(Category::Content, "phishing", "https://phish.example/login")
            .reporter(reporter.clone())
            .sender(reporter)
            .extra("url", "https://phish.example/login")
            .evidence_source("crawler")
            .confidence(0.95)
            .tag("brand:example-bank")
            .add_evidence(screenshot)
            .build()?;

    // Fields can be changed after the fact; validate again when they are.
    report.description = Some("Credential phishing imitating Example Bank".into());
    report.set_extra("_internal_ticket", "ABUSE-1234");
    let check = report.validate(xarf::Options::new())?;
    for warning in &check.warnings {
        eprintln!("warning: {warning}");
    }
    report.extra.remove("_internal_ticket");

    println!("{}", report.to_json_pretty());
    Ok(())
}
