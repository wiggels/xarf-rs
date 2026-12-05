//! The typed view of a XARF v4 report.
//!
//! A [`Report`] types the fields every report shares and keeps everything
//! category-specific in [`Report::extra`], verbatim. The spec defines 32
//! report types and keeps adding fields to them; encoding each as a Rust
//! type would pin the crate to one revision of the spec and drop whatever it
//! did not know about. This way the rules live in the bundled JSON Schemas,
//! unknown fields survive a round trip, and a schema update is not an API
//! break.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::error::{Result, XarfError};
use crate::generator::HashAlgorithm;
use crate::options::Options;
use crate::validator::ValidationResult;

/// Who is reporting, or on whose behalf. `reporter` and `sender` share this
/// shape.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Contact {
    /// Organization name.
    pub org: String,
    /// Contact email address.
    pub contact: String,
    /// Organization domain, used to verify the contact.
    pub domain: String,
}

impl Contact {
    /// Build a contact from its three fields.
    pub fn new(
        org: impl Into<String>,
        contact: impl Into<String>,
        domain: impl Into<String>,
    ) -> Self {
        Self {
            org: org.into(),
            contact: contact.into(),
            domain: domain.into(),
        }
    }
}

/// One piece of evidence attached to a report.
///
/// ```
/// use xarf::Evidence;
///
/// let evidence = Evidence::new("text/plain", b"hello").with_description("greeting");
/// assert_eq!(evidence.payload, "aGVsbG8=");
/// assert_eq!(evidence.size, Some(5));
/// assert_eq!(evidence.decode().unwrap(), b"hello");
/// evidence.verify().unwrap();
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Evidence {
    /// MIME type of the decoded payload.
    pub content_type: String,
    /// The evidence itself, base64-encoded (RFC 4648, standard alphabet).
    pub payload: String,
    /// What this evidence shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Digest of the decoded payload as `algorithm:hex`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// Size of the decoded payload in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

impl Evidence {
    /// Wrap raw bytes: base64-encode them, record their size, and hash them
    /// with SHA-256.
    pub fn new(content_type: impl Into<String>, payload: impl AsRef<[u8]>) -> Self {
        Self::with_hash(content_type, payload, HashAlgorithm::default())
    }

    /// Like [`Evidence::new`], hashing with `algorithm` instead of SHA-256.
    pub fn with_hash(
        content_type: impl Into<String>,
        payload: impl AsRef<[u8]>,
        algorithm: HashAlgorithm,
    ) -> Self {
        let payload = payload.as_ref();
        Self {
            content_type: content_type.into(),
            payload: BASE64.encode(payload),
            description: None,
            hash: Some(algorithm.hash(payload)),
            size: Some(payload.len() as u64),
        }
    }

    /// Set the description.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The payload as raw bytes.
    ///
    /// Fails with [`XarfError::Evidence`] when the payload is not valid
    /// base64. Schema validation does not check this.
    pub fn decode(&self) -> Result<Vec<u8>> {
        BASE64
            .decode(&self.payload)
            .map_err(|e| XarfError::Evidence(format!("payload is not valid base64: {e}")))
    }

    /// Check the payload against the `size` and `hash` it was sent with.
    ///
    /// A field that is absent is not checked, so evidence carrying neither
    /// passes as long as its payload decodes. Schema validation never does
    /// this; call it before trusting evidence from another party.
    pub fn verify(&self) -> Result<()> {
        let bytes = self.decode()?;
        if let Some(size) = self.size {
            if size != bytes.len() as u64 {
                return Err(XarfError::Evidence(format!(
                    "size mismatch: declared {size} bytes, payload is {}",
                    bytes.len()
                )));
            }
        }
        if let Some(hash) = &self.hash {
            let (algorithm, expected) = hash.split_once(':').ok_or_else(|| {
                XarfError::Evidence(format!("hash '{hash}' is not in 'algorithm:hex' form"))
            })?;
            let algorithm: HashAlgorithm = algorithm.parse()?;
            let actual = algorithm.hex_digest(&bytes);
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(XarfError::Evidence(format!(
                    "{algorithm} mismatch: declared {expected}, payload hashes to {actual}"
                )));
            }
        }
        Ok(())
    }
}

/// The seven XARF v4 categories.
///
/// [`Category::Other`] is not a category. It holds whatever string a
/// malformed report carried so the report can still be inspected and
/// written back out; validation always rejects it.
///
/// ```
/// use xarf::Category;
///
/// let category: Category = "messaging".into();
/// assert_eq!(category, Category::Messaging);
/// assert_eq!(category, "messaging");
/// assert_eq!(category.to_string(), "messaging");
/// assert!(!Category::from("nonsense").is_known());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    /// Spam and other unwanted messages.
    Messaging,
    /// Network-level abuse: scans, login attacks, DDoS.
    Connection,
    /// Abusive hosted content: phishing, malware, fraud.
    Content,
    /// Copyright and trademark infringement.
    Copyright,
    /// Vulnerable or misconfigured systems.
    Vulnerability,
    /// Compromised infrastructure: botnets, hacked servers.
    Infrastructure,
    /// Blocklist and threat-intelligence notices.
    Reputation,
    /// Anything else. Never valid.
    Other(String),
}

impl Category {
    /// Every category the spec defines.
    pub const ALL: [Category; 7] = [
        Self::Messaging,
        Self::Connection,
        Self::Content,
        Self::Copyright,
        Self::Vulnerability,
        Self::Infrastructure,
        Self::Reputation,
    ];

    /// The category as it appears on the wire.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Messaging => "messaging",
            Self::Connection => "connection",
            Self::Content => "content",
            Self::Copyright => "copyright",
            Self::Vulnerability => "vulnerability",
            Self::Infrastructure => "infrastructure",
            Self::Reputation => "reputation",
            Self::Other(s) => s.as_str(),
        }
    }

    /// Use `Category::from` or `str::parse` instead.
    #[deprecated(since = "0.2.0", note = "use `Category::from` or `str::parse`")]
    pub fn from_str_value(s: &str) -> Self {
        Self::from(s)
    }

    /// `false` only for [`Category::Other`].
    pub fn is_known(&self) -> bool {
        !matches!(self, Self::Other(_))
    }

    fn known(s: &str) -> Option<Self> {
        Some(match s {
            "messaging" => Self::Messaging,
            "connection" => Self::Connection,
            "content" => Self::Content,
            "copyright" => Self::Copyright,
            "vulnerability" => Self::Vulnerability,
            "infrastructure" => Self::Infrastructure,
            "reputation" => Self::Reputation,
            _ => return None,
        })
    }
}

impl From<&str> for Category {
    fn from(s: &str) -> Self {
        Self::known(s).unwrap_or_else(|| Self::Other(s.to_string()))
    }
}

impl From<String> for Category {
    fn from(s: String) -> Self {
        Self::known(&s).unwrap_or(Self::Other(s))
    }
}

impl From<Category> for String {
    fn from(category: Category) -> Self {
        match category {
            Category::Other(s) => s,
            known => known.as_str().to_string(),
        }
    }
}

impl FromStr for Category {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Infallible> {
        Ok(Self::from(s))
    }
}

impl AsRef<str> for Category {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl PartialEq<str> for Category {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for Category {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl Serialize for Category {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Category {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::from)
    }
}

/// A XARF v4 report.
///
/// Fields shared by every report are typed. Fields that belong to one
/// category or type (`protocol`, `smtp_from`, `url`, ...) are in
/// [`Report::extra`], keyed by their JSON name and sorted, so serializing a
/// report is deterministic.
///
/// Deserializing with serde only checks the shape of the typed fields. To
/// check a report against the spec, go through [`crate::parse`],
/// [`Report::from_json`], or [`Report::validate`].
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Report {
    /// Version of the XARF spec the report follows, such as `4.2.0`.
    pub xarf_version: String,
    /// Unique identifier, a UUID.
    pub report_id: String,
    /// When the abuse happened, RFC 3339.
    pub timestamp: String,
    /// Who observed the abuse.
    pub reporter: Contact,
    /// Who is sending the report. Often the same as the reporter.
    pub sender: Contact,
    /// IP address, domain, or URL the abuse came from.
    pub source_identifier: String,
    /// Abuse category.
    pub category: Category,
    /// Abuse type within the category. `type` on the wire.
    #[serde(rename = "type")]
    pub type_: String,

    /// Source port, where the source is behind NAT.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_port: Option<u16>,
    /// How the evidence was gathered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_source: Option<String>,
    /// Supporting evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Vec<Evidence>>,
    /// Reporter's confidence, from 0.0 to 1.0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,

    /// Free-form `namespace:value` tags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// Human-readable summary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Set to `3` on reports converted from XARF v3.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legacy_version: Option<String>,
    /// Internal bookkeeping, `_internal` on the wire. Never meant to leave
    /// your systems: call [`Report::strip_internal`] before sending a report
    /// anywhere.
    #[serde(rename = "_internal", skip_serializing_if = "Option::is_none")]
    pub internal: Option<Map<String, Value>>,

    /// Every field not listed above: the category- and type-specific ones,
    /// and any the crate does not know about.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Report {
    /// Parse and validate a report, returning it only if it is valid.
    ///
    /// Shorthand for [`crate::parse`] followed by
    /// [`ParseResult::into_report`](crate::ParseResult::into_report). XARF v3
    /// input is converted. Use [`crate::parse`] instead when you want the
    /// warnings, or want to look at a report that failed validation.
    ///
    /// ```
    /// use xarf::{Report, XarfError};
    ///
    /// let err = Report::from_json(r#"{"xarf_version": "4.2.0"}"#).unwrap_err();
    /// assert!(matches!(err, XarfError::Validation(_)));
    /// ```
    pub fn from_json(json: &str) -> Result<Self> {
        crate::parser::parse(json)?.into_report()
    }

    /// Validate the report as it stands now, including any changes made
    /// since it was parsed.
    pub fn validate(&self, options: Options) -> Result<ValidationResult> {
        crate::validator::validate(&self.to_json_value(), options)
    }

    /// Take the `_internal` block out of the report and return it.
    pub fn strip_internal(&mut self) -> Option<Map<String, Value>> {
        self.internal.take()
    }

    /// A category-specific field, by its JSON name.
    pub fn extra(&self, key: &str) -> Option<&Value> {
        self.extra.get(key)
    }

    /// A category-specific field, if it is present and a string.
    pub fn extra_str(&self, key: &str) -> Option<&str> {
        self.extra.get(key).and_then(Value::as_str)
    }

    /// Set a category-specific field, returning the value it replaced.
    pub fn set_extra(&mut self, key: impl Into<String>, value: impl Into<Value>) -> Option<Value> {
        self.extra.insert(key.into(), value.into())
    }

    /// The report as compact JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a Report always serializes")
    }

    /// The report as indented JSON.
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).expect("a Report always serializes")
    }

    /// The report as a [`serde_json::Value`] object.
    pub fn to_json_value(&self) -> Value {
        serde_json::to_value(self).expect("a Report always serializes")
    }
}

impl FromStr for Report {
    type Err = XarfError;

    /// Same as [`Report::from_json`].
    fn from_str(json: &str) -> Result<Self> {
        Self::from_json(json)
    }
}

// Hand-written so each known field is read straight into its slot and the
// rest go straight into `extra`. Deriving this with `#[serde(flatten)]`
// buffers the whole object first, which roughly doubled the cost.
impl<'de> Deserialize<'de> for Report {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ReportVisitor;

        impl<'de> Visitor<'de> for ReportVisitor {
            type Value = Report;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a XARF report object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Report, A::Error> {
                macro_rules! fill {
                    ($slot:ident, $name:literal) => {{
                        if $slot.is_some() {
                            return Err(de::Error::duplicate_field($name));
                        }
                        $slot = Some(map.next_value()?);
                    }};
                }
                macro_rules! require {
                    ($slot:ident, $name:literal) => {
                        $slot.ok_or_else(|| de::Error::missing_field($name))?
                    };
                }

                let mut xarf_version: Option<String> = None;
                let mut report_id: Option<String> = None;
                let mut timestamp: Option<String> = None;
                let mut reporter: Option<Contact> = None;
                let mut sender: Option<Contact> = None;
                let mut source_identifier: Option<String> = None;
                let mut category: Option<Category> = None;
                let mut type_: Option<String> = None;
                let mut source_port: Option<Option<u16>> = None;
                let mut evidence_source: Option<Option<String>> = None;
                let mut evidence: Option<Option<Vec<Evidence>>> = None;
                let mut confidence: Option<Option<f64>> = None;
                let mut tags: Option<Option<Vec<String>>> = None;
                let mut description: Option<Option<String>> = None;
                let mut legacy_version: Option<Option<String>> = None;
                let mut internal: Option<Option<Map<String, Value>>> = None;
                let mut extra: BTreeMap<String, Value> = BTreeMap::new();

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "xarf_version" => fill!(xarf_version, "xarf_version"),
                        "report_id" => fill!(report_id, "report_id"),
                        "timestamp" => fill!(timestamp, "timestamp"),
                        "reporter" => fill!(reporter, "reporter"),
                        "sender" => fill!(sender, "sender"),
                        "source_identifier" => fill!(source_identifier, "source_identifier"),
                        "category" => fill!(category, "category"),
                        "type" => fill!(type_, "type"),
                        "source_port" => fill!(source_port, "source_port"),
                        "evidence_source" => fill!(evidence_source, "evidence_source"),
                        "evidence" => fill!(evidence, "evidence"),
                        "confidence" => fill!(confidence, "confidence"),
                        "tags" => fill!(tags, "tags"),
                        "description" => fill!(description, "description"),
                        "legacy_version" => fill!(legacy_version, "legacy_version"),
                        "_internal" => fill!(internal, "_internal"),
                        _ => {
                            extra.insert(key, map.next_value()?);
                        }
                    }
                }

                Ok(Report {
                    xarf_version: require!(xarf_version, "xarf_version"),
                    report_id: require!(report_id, "report_id"),
                    timestamp: require!(timestamp, "timestamp"),
                    reporter: require!(reporter, "reporter"),
                    sender: require!(sender, "sender"),
                    source_identifier: require!(source_identifier, "source_identifier"),
                    category: require!(category, "category"),
                    type_: require!(type_, "type"),
                    source_port: source_port.flatten(),
                    evidence_source: evidence_source.flatten(),
                    evidence: evidence.flatten(),
                    confidence: confidence.flatten(),
                    tags: tags.flatten(),
                    description: description.flatten(),
                    legacy_version: legacy_version.flatten(),
                    internal: internal.flatten(),
                    extra,
                })
            }
        }

        deserializer.deserialize_map(ReportVisitor)
    }
}
