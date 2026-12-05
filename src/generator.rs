//! Creating new reports and evidence.

use std::fmt;
use std::str::FromStr;

use md5::Md5;
use serde_json::{Map, Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use uuid::Uuid;

use crate::error::{Result, ValidationError, XarfError};
use crate::model::{Contact, Evidence, Report};
use crate::options::Options;
use crate::parser::{ParseResult, parse_value};

/// The XARF specification version this crate targets.
pub const SPEC_VERSION: &str = "4.2.0";

/// Digest used for an evidence hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HashAlgorithm {
    /// SHA-256. The default.
    #[default]
    Sha256,
    /// SHA-512.
    Sha512,
    /// SHA-1. Broken; only for matching systems that still use it.
    Sha1,
    /// MD5. Broken; only for matching systems that still use it.
    Md5,
}

impl HashAlgorithm {
    /// Every algorithm the spec allows.
    pub const ALL: [HashAlgorithm; 4] = [Self::Sha256, Self::Sha512, Self::Sha1, Self::Md5];

    /// The name used in the `algorithm:hex` form.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Sha256 => "sha256",
            Self::Sha512 => "sha512",
            Self::Sha1 => "sha1",
            Self::Md5 => "md5",
        }
    }

    /// Lower-case hex digest of `bytes`.
    pub fn hex_digest(self, bytes: &[u8]) -> String {
        match self {
            Self::Sha256 => crate::hex::encode(Sha256::digest(bytes).as_slice()),
            Self::Sha512 => crate::hex::encode(Sha512::digest(bytes).as_slice()),
            Self::Sha1 => crate::hex::encode(Sha1::digest(bytes).as_slice()),
            Self::Md5 => crate::hex::encode(Md5::digest(bytes).as_slice()),
        }
    }

    /// Digest of `bytes` in the `algorithm:hex` form evidence uses.
    ///
    /// ```
    /// use xarf::HashAlgorithm;
    ///
    /// assert_eq!(
    ///     HashAlgorithm::Md5.hash(b""),
    ///     "md5:d41d8cd98f00b204e9800998ecf8427e"
    /// );
    /// ```
    pub fn hash(self, bytes: &[u8]) -> String {
        match self {
            Self::Sha256 => crate::hex::encode_prefixed("sha256:", &Sha256::digest(bytes)),
            Self::Sha512 => crate::hex::encode_prefixed("sha512:", &Sha512::digest(bytes)),
            Self::Sha1 => crate::hex::encode_prefixed("sha1:", &Sha1::digest(bytes)),
            Self::Md5 => crate::hex::encode_prefixed("md5:", &Md5::digest(bytes)),
        }
    }
}

impl fmt::Display for HashAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.prefix())
    }
}

impl FromStr for HashAlgorithm {
    type Err = XarfError;

    fn from_str(s: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|a| a.prefix().eq_ignore_ascii_case(s))
            .ok_or_else(|| XarfError::Evidence(format!("unsupported hash algorithm '{s}'")))
    }
}

/// Same as [`Evidence::new`].
pub fn create_evidence(content_type: impl Into<String>, payload: &[u8]) -> Evidence {
    Evidence::new(content_type, payload)
}

/// Options for [`create_evidence_with_options`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvidenceOptions {
    /// What the evidence shows.
    pub description: Option<String>,
    /// Digest to hash the payload with.
    pub hash_algorithm: HashAlgorithm,
}

/// [`create_evidence`] with a description and a choice of hash.
///
/// [`Evidence::with_hash`] and [`Evidence::with_description`] do the same.
pub fn create_evidence_with_options(
    content_type: impl Into<String>,
    payload: &[u8],
    options: EvidenceOptions,
) -> Evidence {
    let mut evidence = Evidence::with_hash(content_type, payload, options.hash_algorithm);
    evidence.description = options.description;
    evidence
}

/// Builds a new report, filling in `report_id`, `timestamp`, and
/// `xarf_version` unless told otherwise.
///
/// ```
/// use xarf::{Contact, Evidence, ReportBuilder};
///
/// # fn main() -> xarf::Result<()> {
/// let abuse_desk = Contact::new("Acme", "abuse@acme.example", "acme.example");
/// let report = ReportBuilder::new("messaging", "spam", "192.0.2.1")
///     .reporter(abuse_desk.clone())
///     .sender(abuse_desk)
///     .source_port(25)
///     .extra("protocol", "smtp")
///     .extra("smtp_from", "spam@bad.example")
///     .add_evidence(Evidence::new("text/plain", "Received: from ..."))
///     .build()?;
///
/// assert_eq!(report.type_, "spam");
/// assert_eq!(report.extra_str("protocol"), Some("smtp"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
#[must_use = "a builder does nothing until `build` is called"]
pub struct ReportBuilder {
    category: String,
    type_name: String,
    source_identifier: String,
    reporter: Option<Contact>,
    sender: Option<Contact>,
    timestamp: Option<String>,
    report_id: Option<String>,
    xarf_version: Option<String>,
    evidence_source: Option<String>,
    evidence: Vec<Evidence>,
    tags: Vec<String>,
    confidence: Option<f64>,
    description: Option<String>,
    source_port: Option<u16>,
    internal: Option<Map<String, Value>>,
    extras: Map<String, Value>,
}

impl ReportBuilder {
    /// Start a report of the given category and type about
    /// `source_identifier`, the IP address, domain, or URL the abuse came
    /// from. [`crate::Category`] and plain strings both work for `category`.
    pub fn new(
        category: impl Into<String>,
        type_name: impl Into<String>,
        source_identifier: impl Into<String>,
    ) -> Self {
        Self {
            category: category.into(),
            type_name: type_name.into(),
            source_identifier: source_identifier.into(),
            reporter: None,
            sender: None,
            timestamp: None,
            report_id: None,
            xarf_version: None,
            evidence_source: None,
            evidence: Vec::new(),
            tags: Vec::new(),
            confidence: None,
            description: None,
            source_port: None,
            internal: None,
            extras: Map::new(),
        }
    }

    /// Who observed the abuse. Required.
    pub fn reporter(mut self, contact: Contact) -> Self {
        self.reporter = Some(contact);
        self
    }

    /// Who is sending the report. Required.
    pub fn sender(mut self, contact: Contact) -> Self {
        self.sender = Some(contact);
        self
    }

    /// When the abuse happened, RFC 3339. Defaults to now.
    pub fn timestamp(mut self, ts: impl Into<String>) -> Self {
        self.timestamp = Some(ts.into());
        self
    }

    /// The report's UUID. Defaults to a fresh random one.
    pub fn report_id(mut self, id: impl Into<String>) -> Self {
        self.report_id = Some(id.into());
        self
    }

    /// Spec version to declare. Defaults to [`SPEC_VERSION`].
    pub fn xarf_version(mut self, v: impl Into<String>) -> Self {
        self.xarf_version = Some(v.into());
        self
    }

    /// How the evidence was gathered.
    pub fn evidence_source(mut self, s: impl Into<String>) -> Self {
        self.evidence_source = Some(s.into());
        self
    }

    /// Attach a piece of evidence. May be called repeatedly.
    pub fn add_evidence(mut self, evidence: Evidence) -> Self {
        self.evidence.push(evidence);
        self
    }

    /// Replace the tags.
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Confidence in the report, from 0.0 to 1.0.
    pub fn confidence(mut self, c: f64) -> Self {
        self.confidence = Some(c);
        self
    }

    /// Human-readable summary.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }

    /// Source port, where the source is behind NAT.
    pub fn source_port(mut self, p: u16) -> Self {
        self.source_port = Some(p);
        self
    }

    /// Set a category-specific field such as `protocol` or `url`. Takes
    /// anything that converts to JSON: `"smtp"`, `25`, `true`, `json!(...)`.
    pub fn extra(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.extras.insert(key.into(), value.into());
        self
    }

    /// Add one tag, keeping the ones already set.
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    /// Internal bookkeeping to carry in `_internal`.
    pub fn internal(mut self, internal: Map<String, Value>) -> Self {
        self.internal = Some(internal);
        self
    }

    /// Build the report and validate it, returning it only if it is valid.
    ///
    /// A report that breaks the schema, or lacks a reporter or sender, is a
    /// [`XarfError::Validation`] listing what is wrong.
    ///
    /// A field the schema does not define, such as a misspelled
    /// [`extra`](Self::extra) key, is only a warning and does not fail the
    /// build. Use [`build_with_options`](Self::build_with_options) to see
    /// warnings, or to turn them into errors with [`Options::strict`].
    pub fn build(self) -> Result<Report> {
        self.build_with_options(Options::new())?.into_report()
    }

    /// Build the report and return everything validation had to say about
    /// it: errors, warnings, and with
    /// [`Options::show_missing_optional`] the fields left out. As with
    /// [`crate::parse`], the result can hold a report and errors at once.
    ///
    /// A missing reporter or sender is still an outright
    /// [`XarfError::Validation`].
    pub fn build_with_options(self, options: Options) -> Result<ParseResult> {
        let reporter = self.reporter.ok_or_else(|| {
            XarfError::Validation(vec![ValidationError::new(
                "reporter",
                "reporter contact is required",
            )])
        })?;
        let sender = self.sender.ok_or_else(|| {
            XarfError::Validation(vec![ValidationError::new(
                "sender",
                "sender contact is required",
            )])
        })?;

        let timestamp = self.timestamp.unwrap_or_else(crate::time::now_rfc3339);
        let report_id = self.report_id.unwrap_or_else(|| Uuid::new_v4().to_string());
        let xarf_version = self
            .xarf_version
            .unwrap_or_else(|| SPEC_VERSION.to_string());

        let mut data = Map::new();
        data.insert("xarf_version".into(), Value::String(xarf_version));
        data.insert("report_id".into(), Value::String(report_id));
        data.insert("timestamp".into(), Value::String(timestamp));
        data.insert(
            "reporter".into(),
            serde_json::to_value(&reporter).expect("Contact serialises"),
        );
        data.insert(
            "sender".into(),
            serde_json::to_value(&sender).expect("Contact serialises"),
        );
        data.insert(
            "source_identifier".into(),
            Value::String(self.source_identifier),
        );
        data.insert("category".into(), Value::String(self.category));
        data.insert("type".into(), Value::String(self.type_name));

        if let Some(p) = self.source_port {
            data.insert("source_port".into(), json!(p));
        }
        if let Some(s) = self.evidence_source {
            data.insert("evidence_source".into(), Value::String(s));
        }
        if !self.evidence.is_empty() {
            data.insert(
                "evidence".into(),
                serde_json::to_value(self.evidence).expect("Vec<Evidence> serialises"),
            );
        }
        if !self.tags.is_empty() {
            data.insert(
                "tags".into(),
                Value::Array(self.tags.into_iter().map(Value::String).collect()),
            );
        }
        if let Some(c) = self.confidence {
            data.insert("confidence".into(), json!(c));
        }
        if let Some(d) = self.description {
            data.insert("description".into(), Value::String(d));
        }
        if let Some(internal) = self.internal {
            data.insert("_internal".into(), Value::Object(internal));
        }
        for (k, v) in self.extras {
            data.insert(k, v);
        }

        parse_value(Value::Object(data), options)
    }
}

/// [`ReportBuilder`] as a single call, for code ported from the Python and
/// JavaScript libraries.
///
/// Core fields found in `extras` (`timestamp`, `evidence`, `tags`, ...) are
/// treated as if set through the matching builder method.
pub fn create_report(
    category: &str,
    type_name: &str,
    source_identifier: &str,
    reporter: Contact,
    sender: Contact,
    extras: Map<String, Value>,
    options: Options,
) -> Result<ParseResult> {
    let mut builder = ReportBuilder::new(category, type_name, source_identifier)
        .reporter(reporter)
        .sender(sender);
    for (k, v) in extras {
        // Route well-known keys through dedicated setters so caller intent
        // matches builder semantics (timestamp generation, etc.). Unknown
        // keys flow through `.extra()` verbatim.
        match k.as_str() {
            "timestamp" => {
                if let Some(s) = v.as_str() {
                    builder = builder.timestamp(s);
                }
            }
            "report_id" => {
                if let Some(s) = v.as_str() {
                    builder = builder.report_id(s);
                }
            }
            "xarf_version" => {
                if let Some(s) = v.as_str() {
                    builder = builder.xarf_version(s);
                }
            }
            "evidence_source" => {
                if let Some(s) = v.as_str() {
                    builder = builder.evidence_source(s);
                }
            }
            "evidence" => {
                if let Value::Array(arr) = &v {
                    for item in arr {
                        if let Ok(ev) = serde_json::from_value::<Evidence>(item.clone()) {
                            builder = builder.add_evidence(ev);
                        } else {
                            builder = builder.extra(k.clone(), v.clone());
                            break;
                        }
                    }
                }
            }
            "tags" => {
                if let Value::Array(arr) = &v {
                    let tags: Vec<String> = arr
                        .iter()
                        .filter_map(|t| t.as_str().map(String::from))
                        .collect();
                    builder = builder.tags(tags);
                }
            }
            "confidence" => {
                if let Some(c) = v.as_f64() {
                    builder = builder.confidence(c);
                }
            }
            "description" => {
                if let Some(s) = v.as_str() {
                    builder = builder.description(s);
                }
            }
            "source_port" => {
                if let Some(n) = v.as_u64() {
                    if n <= u16::MAX as u64 {
                        builder = builder.source_port(n as u16);
                    }
                }
            }
            "_internal" => {
                if let Value::Object(obj) = v {
                    builder = builder.internal(obj);
                }
            }
            _ => {
                builder = builder.extra(k, v);
            }
        }
    }
    builder.build_with_options(options)
}

/// Same type as [`Options`]; kept under its 0.1 name.
pub type CreateReportOptions = Options;
