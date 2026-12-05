//! Read a XARF v3 report and print the v4 report it converts to.
//!
//! ```sh
//! cargo run --example v3
//! ```

fn main() -> xarf::Result<()> {
    let v3 = r#"{
        "Version": "3",
        "ReporterInfo": {
            "ReporterOrg": "Example CERT",
            "ReporterOrgEmail": "abuse@cert.example"
        },
        "Report": {
            "ReportType": "Login-Attack",
            "Date": "2024-01-15T14:30:25Z",
            "SourceIp": "192.0.2.1",
            "SourcePort": 51234,
            "DestinationIp": "198.51.100.7",
            "DestinationPort": 22,
            "Protocol": "tcp",
            "AttackCount": 412
        }
    }"#;

    // `parse` converts v3 on its own; nothing special to call.
    let result = xarf::parse(v3)?;
    for warning in &result.warnings {
        eprintln!("warning: {warning}");
    }

    let mut report = result.into_report()?;
    // Conversion records where the report came from in `_internal`, which
    // is for your eyes only. Drop it before passing the report on.
    report.strip_internal();
    println!("{}", report.to_json_pretty());
    Ok(())
}
