//! Parse, validate, and generate [XARF v4](https://xarf.org/) abuse reports.
//!
//! XARF, the eXtended Abuse Reporting Format, is a JSON format for telling
//! a network operator about abuse coming from their network: spam, phishing,
//! DDoS, compromised hosts, copyright infringement. This crate reads and
//! writes it, checks reports against the official JSON Schemas, and converts
//! the older v3 format on the way in.
//!
//! The schemas are compiled into the crate. Nothing here touches the network
//! or the filesystem, and every call is synchronous.
//!
//! # Reading a report
//!
//! [`Report::from_json`] gives you a valid report or an error:
//!
//! ```
//! use xarf::{Category, Report};
//!
//! # fn main() -> xarf::Result<()> {
//! let json = r#"{
//!     "xarf_version": "4.2.0",
//!     "report_id": "550e8400-e29b-41d4-a716-446655440000",
//!     "timestamp": "2025-01-15T14:30:25Z",
//!     "reporter": {"org": "Acme", "contact": "abuse@acme.example", "domain": "acme.example"},
//!     "sender": {"org": "Acme", "contact": "abuse@acme.example", "domain": "acme.example"},
//!     "source_identifier": "192.0.2.1",
//!     "source_port": 25,
//!     "category": "messaging",
//!     "type": "spam",
//!     "protocol": "smtp",
//!     "smtp_from": "spam@bad.example"
//! }"#;
//!
//! let report = Report::from_json(json)?;
//! assert_eq!(report.category, Category::Messaging);
//! assert_eq!(report.type_, "spam");
//! assert_eq!(report.extra_str("smtp_from"), Some("spam@bad.example"));
//! # Ok(())
//! # }
//! ```
//!
//! Abuse desks rarely get to be that picky. [`parse`] is lenient: it returns
//! whatever it could read together with everything wrong with it, and leaves
//! the decision to you.
//!
//! ```
//! let result = xarf::parse(r#"{"xarf_version": "4.2.0", "category": "messaging"}"#).unwrap();
//!
//! assert!(!result.is_valid());
//! assert!(result.report.is_none()); // too little here to build one
//! for error in &result.errors {
//!     println!("{error}"); // report_id: "report_id" is a required property
//! }
//! ```
//!
//! # Writing a report
//!
//! [`ReportBuilder`] fills in the report ID, timestamp, and spec version, and
//! validates the result before handing it over:
//!
//! ```
//! use xarf::{Contact, Evidence, ReportBuilder};
//!
//! # fn main() -> xarf::Result<()> {
//! let abuse_desk = Contact::new("Acme", "abuse@acme.example", "acme.example");
//!
//! let report = ReportBuilder::new("messaging", "spam", "192.0.2.1")
//!     .reporter(abuse_desk.clone())
//!     .sender(abuse_desk)
//!     .source_port(25)
//!     .extra("protocol", "smtp")
//!     .extra("smtp_from", "spam@bad.example")
//!     .add_evidence(Evidence::new("message/rfc822", "Received: from ..."))
//!     .build()?;
//!
//! println!("{}", report.to_json_pretty());
//! # Ok(())
//! # }
//! ```
//!
//! # How strict
//!
//! [`Options`] sets how much is enforced and how much is reported:
//!
//! | | default | [`strict`](Options::strict) |
//! |---|---|---|
//! | required field missing | error | error |
//! | recommended field missing | fine | error |
//! | unknown field | warning | error |
//!
//! [`show_missing_optional`](Options::show_missing_optional) additionally
//! lists every optional and recommended field the report left out, which is
//! what a linter or a review tool wants.
//!
//! ```
//! use xarf::Options;
//!
//! # let json = std::fs::read_to_string("tests/spec_samples/messaging-spam.json").unwrap();
//! let result = xarf::parse_with_options(&json, Options::new().strict(true)).unwrap();
//! ```
//!
//! # What validation does not cover
//!
//! Validation is the JSON Schema and nothing more. It does not decode
//! evidence or check it against its hash; [`Evidence::verify`] does. It does
//! not strip `_internal`, which must never leave your systems;
//! [`Report::strip_internal`] does.
//!
//! # XARF v3
//!
//! [`parse`] and [`Report::from_json`] recognize a v3 report, convert it,
//! and add a deprecation warning. [`is_v3_report`] and [`convert_v3_to_v4`]
//! do the same by hand. See [`v3_compat`].
//!
//! # Threads and async
//!
//! Everything is `Send + Sync`. Parsing a typical report takes a few
//! microseconds, so calling straight from an async task is fine. The schemas
//! are compiled on first use, one report type at a time, which takes on the
//! order of a millisecond; [`schemas::warm_up`] moves that cost to startup if
//! the first request matters.

#![forbid(unsafe_code)]
#![warn(missing_docs, missing_debug_implementations)]

pub mod error;
pub mod generator;
mod hex;
pub mod model;
mod options;
pub mod parser;
pub mod schemas;
mod time;
pub mod v3_compat;
pub mod validator;

pub use error::{Result, ValidationError, ValidationInfo, ValidationWarning, XarfError};
pub use generator::{
    CreateReportOptions, EvidenceOptions, HashAlgorithm, ReportBuilder, SPEC_VERSION,
    create_evidence, create_evidence_with_options, create_report,
};
pub use model::{Category, Contact, Evidence, Report};
pub use options::Options;
pub use parser::{ParseOptions, ParseResult, parse, parse_value, parse_with_options};
pub use v3_compat::{convert_v3_to_v4, deprecation_warning, is_v3_report};
pub use validator::{ValidateOptions, ValidationResult, quick_errors, validate};

/// Compiles and runs the examples in the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
