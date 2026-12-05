//! Parsing: JSON in, typed [`Report`] and a list of findings out.
//!
//! In order:
//!
//! 1. Decode the JSON.
//! 2. If it is a XARF v3 report, convert it to v4 and add a deprecation
//!    warning.
//! 3. Validate against the bundled v4 schema.
//! 4. Build the typed [`Report`], even from a report that failed validation
//!    when its core fields are intact.

use serde_json::Value;

use crate::error::{Result, ValidationError, ValidationInfo, ValidationWarning, XarfError};
use crate::model::Report;
use crate::options::Options;
use crate::v3_compat;
use crate::validator::validate;

/// Same type as [`Options`]; kept under its 0.1 name.
pub type ParseOptions = Options;

/// What [`parse`] made of its input.
///
/// A report can be present *and* have errors: parsing is lenient, so a
/// report that breaks the schema but still has its core fields is handed
/// back along with what is wrong with it. Check [`ParseResult::is_valid`],
/// or call [`ParseResult::into_report`] to get a report only when it is
/// valid.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct ParseResult {
    /// The typed report. `None` when its core fields could not be read, or
    /// in strict mode whenever there are errors.
    pub report: Option<Report>,
    /// Schema violations. The report is valid exactly when this is empty.
    pub errors: Vec<ValidationError>,
    /// Unknown fields and notes from v3 conversion.
    pub warnings: Vec<ValidationWarning>,
    /// Absent optional and recommended fields, when
    /// [`Options::show_missing_optional`] was set.
    pub info: Option<Vec<ValidationInfo>>,
}

impl ParseResult {
    /// `true` when there are no errors.
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }

    /// The report if it is valid, otherwise its errors as a
    /// [`XarfError::Validation`]. Warnings and info are dropped.
    ///
    /// ```
    /// # fn main() -> xarf::Result<()> {
    /// # let json = std::fs::read_to_string("tests/spec_samples/messaging-spam.json").unwrap();
    /// let report = xarf::parse(&json)?.into_report()?;
    /// assert_eq!(report.category, "messaging");
    /// # Ok(())
    /// # }
    /// ```
    pub fn into_report(self) -> Result<Report> {
        match self.report {
            Some(report) if self.errors.is_empty() => Ok(report),
            _ => Err(XarfError::Validation(self.errors)),
        }
    }
}

/// Parse a report from JSON, leniently.
///
/// Fails only when the input is not a JSON object, or is a XARF v3 report
/// that cannot be converted. Everything else wrong with the report is
/// listed in [`ParseResult::errors`]. For a plain "valid report or error",
/// use [`Report::from_json`].
///
/// ```
/// let result = xarf::parse(r#"{"xarf_version": "4.2.0", "category": "messaging"}"#).unwrap();
/// assert!(!result.is_valid());
/// for error in &result.errors {
///     eprintln!("{error}");
/// }
/// ```
pub fn parse(json: &str) -> Result<ParseResult> {
    parse_with_options(json, Options::new())
}

/// [`parse`] with explicit [`Options`].
pub fn parse_with_options(json: &str, options: Options) -> Result<ParseResult> {
    let value: Value =
        serde_json::from_str(json).map_err(|e| XarfError::InvalidJson(e.to_string()))?;
    if !value.is_object() {
        return Err(XarfError::InvalidJson(format!(
            "expected a JSON object, got {}",
            value_type_name(&value)
        )));
    }
    parse_value(value, options)
}

/// [`parse`] for JSON that is already a [`serde_json::Value`].
pub fn parse_value(mut value: Value, options: Options) -> Result<ParseResult> {
    let mut warnings: Vec<ValidationWarning> = Vec::new();

    if v3_compat::is_v3_report(&value) {
        let mut notes: Vec<String> = Vec::new();
        value = v3_compat::convert_v3_to_v4(value, &mut notes)?;
        warnings.push(ValidationWarning::new("", v3_compat::deprecation_warning()));
        warnings.extend(notes.into_iter().map(|m| ValidationWarning::new("", m)));
    }

    let validation = validate(&value, options)?;
    let mut errors = validation.errors;
    warnings.extend(validation.warnings);

    if options.strict && !errors.is_empty() {
        return Ok(ParseResult {
            report: None,
            errors,
            warnings,
            info: validation.info,
        });
    }

    let report = match serde_json::from_value::<Report>(value) {
        Ok(report) => Some(report),
        Err(e) => {
            // Say why there is no report. When validation already failed it
            // has named the cause, so this is only extra detail.
            errors.push(ValidationError::new("", format!("deserialize: {e}")));
            None
        }
    };

    Ok(ParseResult {
        report,
        errors,
        warnings,
        info: validation.info,
    })
}

fn value_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
