# xarf-rs

[![CI](https://github.com/wiggels/xarf-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/wiggels/xarf-rs/actions/workflows/ci.yml)
[![Audit](https://github.com/wiggels/xarf-rs/actions/workflows/audit.yml/badge.svg)](https://github.com/wiggels/xarf-rs/actions/workflows/audit.yml)
[![Benchmarks](https://github.com/wiggels/xarf-rs/actions/workflows/bench.yml/badge.svg)](https://github.com/wiggels/xarf-rs/actions/workflows/bench.yml)
[![Coverage](https://codecov.io/gh/wiggels/xarf-rs/branch/main/graph/badge.svg)](https://codecov.io/gh/wiggels/xarf-rs)
[![Crates.io](https://img.shields.io/crates/v/xarf-rs.svg)](https://crates.io/crates/xarf-rs)
[![Docs.rs](https://docs.rs/xarf-rs/badge.svg)](https://docs.rs/xarf-rs)
[![MSRV](https://img.shields.io/badge/rustc-1.86+-blue.svg)](https://blog.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Parse, validate, and generate [XARF v4](https://xarf.org/) abuse reports in
Rust.

XARF, the eXtended Abuse Reporting Format, is a JSON format for telling a
network operator about abuse coming from their network: spam, phishing, DDoS,
compromised hosts, copyright infringement. This crate reads and writes it,
checks reports against the official JSON Schemas, and converts the older v3
format on the way in.

- **Complete.** All 32 report types in the 4.2.0 spec, validated against the
  official schemas.
- **Self-contained.** The schemas are compiled into the crate. No network, no
  filesystem, no async runtime, no `unsafe`.
- **Fast.** A typical report parses and validates in about 3 µs.
- **Forgiving when you need it.** Get a valid report or an error, or get
  whatever could be read along with everything wrong with it.

```toml
[dependencies]
xarf-rs = "0.2"
```

The package is `xarf-rs`; the crate you import is `xarf`.

## Reading a report

`Report::from_json` returns a valid report or an error:

```rust
use xarf::{Category, Report};

fn main() -> xarf::Result<()> {
    let json = r#"{
        "xarf_version": "4.2.0",
        "report_id": "550e8400-e29b-41d4-a716-446655440000",
        "timestamp": "2025-01-15T14:30:25Z",
        "reporter": {"org": "Acme", "contact": "abuse@acme.example", "domain": "acme.example"},
        "sender": {"org": "Acme", "contact": "abuse@acme.example", "domain": "acme.example"},
        "source_identifier": "192.0.2.1",
        "source_port": 25,
        "category": "messaging",
        "type": "spam",
        "protocol": "smtp",
        "smtp_from": "spam@bad.example"
    }"#;

    let report = Report::from_json(json)?;

    assert_eq!(report.category, Category::Messaging);
    assert_eq!(report.type_, "spam");
    assert_eq!(report.source_identifier, "192.0.2.1");
    // Fields specific to a category or type are in `extra`.
    assert_eq!(report.extra_str("smtp_from"), Some("spam@bad.example"));
    Ok(())
}
```

An abuse desk rarely gets to be that picky. `parse` is lenient: it returns
what it could read together with everything wrong with it, and leaves the
decision to you.

```rust
let result = xarf::parse(r#"{"xarf_version": "4.2.0", "category": "messaging"}"#).unwrap();

assert!(!result.is_valid());
for error in &result.errors {
    println!("{error}"); // report_id: "report_id" is a required property
}
for warning in &result.warnings {
    println!("{warning}"); // unknown fields, notes from v3 conversion
}
if let Some(report) = &result.report {
    // Present whenever the core fields could be read, valid or not.
    println!("{}/{}", report.category, report.type_);
}
```

`parse` itself fails only when the input is not a JSON object, or is a v3
report that cannot be converted.

## Writing a report

`ReportBuilder` fills in the report ID, timestamp, and spec version, and
validates the result before handing it over.

```rust
use xarf::{Contact, Evidence, ReportBuilder};

fn main() -> xarf::Result<()> {
    let abuse_desk = Contact::new("Acme", "abuse@acme.example", "acme.example");

    let report = ReportBuilder::new("messaging", "spam", "192.0.2.1")
        .reporter(abuse_desk.clone())
        .sender(abuse_desk)
        .source_port(25)
        .extra("protocol", "smtp")
        .extra("smtp_from", "spam@bad.example")
        .tag("campaign:cheap-meds")
        .add_evidence(Evidence::new("message/rfc822", "Received: from ..."))
        .build()?;

    println!("{}", report.to_json_pretty());
    Ok(())
}
```

`build` returns `Err(XarfError::Validation(..))` listing every problem if the
report is not valid. `build_with_options` returns the full result instead,
warnings included.

## Evidence

`Evidence::new` base64-encodes the payload and records its size and SHA-256.
On the receiving side, schema validation checks none of that; `verify` does.

```rust
use xarf::{Evidence, HashAlgorithm};

let evidence = Evidence::new("text/plain", "GET /wp-login.php HTTP/1.1")
    .with_description("First request of the run");

assert_eq!(evidence.size, Some(26));
assert_eq!(evidence.decode().unwrap(), b"GET /wp-login.php HTTP/1.1");
evidence.verify().unwrap(); // payload decodes and matches its size and hash

let legacy = Evidence::with_hash("text/plain", "...", HashAlgorithm::Sha1);
assert!(legacy.hash.unwrap().starts_with("sha1:"));
```

## How strict

| | default | `strict` |
|---|---|---|
| required field missing | error | error |
| recommended field missing | fine | error |
| unknown field | warning | error |

```rust
use xarf::Options;

let json = r#"{"xarf_version": "4.2.0", "category": "messaging", "type": "spam"}"#;
let options = Options::new().strict(true).show_missing_optional(true);
let result = xarf::parse_with_options(json, options).unwrap();

// With `show_missing_optional`, every optional and recommended field the
// report left out is listed. Useful for linting your own output.
for missing in result.info.iter().flatten() {
    println!("{missing}");
}
```

`validate` runs the same checks on a `serde_json::Value` without building a
`Report`, and `Report::validate` re-checks a report you have modified.

## XARF v3

`parse` and `Report::from_json` recognize a v3 report, convert it, and add a
deprecation warning to the result. Converted reports carry
`legacy_version: "3"`. `is_v3_report` and `convert_v3_to_v4` do the same by
hand. Conversion follows the reference
[Python](https://github.com/xarf/xarf-python) and
[JavaScript](https://github.com/xarf/xarf-javascript) libraries.

## Things validation does not do

- **Check evidence.** Payloads are not decoded or compared with their hash.
  Call `Evidence::verify`.
- **Strip `_internal`.** That block is for your own bookkeeping and must not
  leave your systems. Call `Report::strip_internal` before sending.
- **Guarantee float round trips.** Enable serde_json's `float_roundtrip`
  feature in your application if you carry 17-digit floats in custom fields.

## Design

A `Report` types the fields every report shares and keeps the rest, verbatim,
in `extra: BTreeMap<String, serde_json::Value>`. The spec defines 32 types and
keeps adding fields to them; a Rust type per report type would pin the crate
to one revision of the spec and drop whatever it did not know about. This way
the rules live in the bundled schemas, unknown fields survive a round trip,
and a schema update is not an API break.

Validation dispatches on `category` and `type` to a validator compiled for
that one type, rather than running the spec's master schema with its 32
`if`/`then` branches. The test suite checks the two agree, error for error,
on the whole sample corpus and thousands of corruptions of it.

## Performance

Criterion, single thread, AMD Ryzen 9 9955HX 16-Core Processor, Rust 1.99:

| Operation | 0.1.4 | 0.2 |
|---|---|---|
| `parse`, small spam report | 7.8 µs | 2.8 µs |
| `parse`, DDoS report | 6.9 µs | 2.6 µs |
| `parse`, report with 40 KB of evidence | 21.8 µs | 9.9 µs |
| `validate`, spam report | 5.6 µs | 1.2 µs |
| `ReportBuilder::build` | 5.7 µs | 1.9 µs |
| `ReportBuilder::build` with evidence | 7.2 µs | 2.4 µs |
| v3 report, converted and parsed | 9.9 µs | 4.4 µs |
| parse, then serialize | 8.2 µs | 3.3 µs |
| `Evidence::new`, 64 KB, SHA-256 | 39 µs | 39 µs |

Hashing dominates evidence creation and is unchanged.

Validators are compiled on first use, one report type at a time: about 2 ms
for the first report a process sees, a fraction of a millisecond for the
first of each further type. `xarf::schemas::warm_up()` compiles everything up
front (about 25 ms) if the first request matters.

Reproduce with `cargo bench`. CI runs the same benchmarks on every pull
request and fails on a regression.

## Threads and async

Everything is `Send + Sync` and nothing blocks, so call it from wherever you
are: a CLI, a thread pool, a `tokio` task. At a few microseconds per report
there is no need for `spawn_blocking`.

## Examples

```sh
cargo run --example lint -- --strict tests/spec_samples/*.json
cargo run --example build
cargo run --example v3
```

`lint` is a small but complete report checker: errors, warnings, missing
fields, and evidence integrity.

## Upgrading from 0.1

- `ReportBuilder::build()` returns `Result<Report>`, not a `ParseResult`.
  Drop the `.report.unwrap()`, or switch to `build_with_options` to keep the
  old shape.
- `ValidationResult.valid` is now `is_valid()`. `ParseResult` has it too.
- `ParseOptions`, `ValidateOptions`, and `CreateReportOptions` are one type,
  `Options`. The old names still work as aliases.
- `Category::from_str_value(s)` is deprecated for `Category::from(s)`.
- The error for a missing property names it in `field` (`"report_id"`, or
  `"reporter.domain"`) instead of leaving `field` empty or pointing at the
  parent.
- An invalid category/type pair is reported as `'x' is not a valid type for
  category 'y'` on field `type`, instead of a message quoting the whole
  report.
- `info` messages carry one `RECOMMENDED:`/`OPTIONAL:` prefix, not two, and
  are sorted by field name within core and type fields.
- `serde_json`'s `preserve_order` feature is no longer enabled. If your
  application does not enable it either, `Report::to_json_value()` and
  `convert_v3_to_v4` output have sorted keys. `Report::to_json()` is
  unaffected: core fields first, then the rest in alphabetical order.
- `XarfError` is `#[non_exhaustive]`; add a wildcard arm when matching.
- `Report::set_extra` and `ReportBuilder::extra` take `impl Into<Value>`, so
  `.extra("protocol", "smtp")` works without `json!`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). `cargo test` runs everything: the
shared [`xarf-parser-tests`](https://github.com/xarf/xarf-parser-tests)
corpus, the spec's own samples, snapshot tests, property tests, and every
example in this README.

## License

MIT. See [LICENSE](LICENSE).
