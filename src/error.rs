//! Error and result types.

use std::fmt;

use serde::Serialize;
use thiserror::Error;

/// Everything that makes an operation fail outright.
///
/// Problems with the *content* of a report are not errors at this level:
/// [`crate::parse`] and [`crate::validate`] hand those back as a list of
/// [`ValidationError`]s so the caller can decide what to do with a flawed
/// report. They only become a [`XarfError::Validation`] when the caller asks
/// for a report or nothing, as with [`crate::ParseResult::into_report`].
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum XarfError {
    /// The input was not syntactically valid JSON, or not a JSON object.
    #[error("invalid JSON: {0}")]
    InvalidJson(String),

    /// The report broke the schema. Carries every violation found.
    #[error("{}", summarize(.0))]
    Validation(Vec<ValidationError>),

    /// A bundled schema failed to parse or compile. Not reachable from a
    /// published release; it means the crate itself is broken.
    #[error("schema error: {0}")]
    Schema(String),

    /// A v3 report could not be converted to v4 (unknown `ReportType`,
    /// missing source identifier, malformed reporter email).
    #[error("v3 conversion failed: {0}")]
    V3Conversion(String),

    /// An evidence payload could not be decoded, or did not match its
    /// declared hash or size.
    #[error("evidence error: {0}")]
    Evidence(String),
}

impl XarfError {
    /// The schema violations behind a [`XarfError::Validation`]; empty for
    /// every other variant.
    pub fn validation_errors(&self) -> &[ValidationError] {
        match self {
            Self::Validation(errors) => errors,
            _ => &[],
        }
    }
}

fn summarize(errors: &[ValidationError]) -> String {
    match errors {
        [] => "validation failed".to_string(),
        [only] => format!("validation failed: {only}"),
        [first, rest @ ..] => {
            format!("validation failed: {first} (and {} more)", rest.len())
        }
    }
}

macro_rules! issue {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
        pub struct $name {
            /// Dotted path to the offending value (`reporter.contact`,
            /// `evidence.0.hash`). Empty when the issue concerns the report
            /// as a whole.
            pub field: String,
            /// Human-readable description.
            pub message: String,
        }

        impl $name {
            /// Build one from a field path and a message.
            pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
                Self {
                    field: field.into(),
                    message: message.into(),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                if self.field.is_empty() {
                    f.write_str(&self.message)
                } else {
                    write!(f, "{}: {}", self.field, self.message)
                }
            }
        }
    };
}

issue! {
    /// A schema violation. A report with any of these is not valid XARF.
    ValidationError
}

issue! {
    /// Something worth knowing that does not make the report invalid: an
    /// unknown field, or a note from the v3 conversion.
    ValidationWarning
}

issue! {
    /// An optional or recommended field the report left out. Only produced
    /// when [`crate::Options::show_missing_optional`] is set.
    ValidationInfo
}

impl std::error::Error for ValidationError {}

/// `Result` with [`XarfError`] as the error.
pub type Result<T, E = XarfError> = std::result::Result<T, E>;
