//! Schema validation of raw report JSON.
//!
//! [`validate`] does three things in one pass:
//!
//! 1. Runs the bundled JSON Schema for the report's type.
//! 2. Flags fields the schema does not define, as warnings, or as errors in
//!    strict mode.
//! 3. On request, lists the optional and recommended fields left out.

use std::collections::HashSet;

use jsonschema::error::ValidationErrorKind;
use serde_json::Value;

use crate::error::{Result, ValidationError, ValidationInfo, ValidationWarning};
use crate::options::Options;
use crate::schemas::{FieldMeta, registry};

/// Same type as [`Options`]; kept under its 0.1 name.
pub type ValidateOptions = Options;

/// What [`validate`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct ValidationResult {
    /// Schema violations. The report is valid exactly when this is empty.
    pub errors: Vec<ValidationError>,
    /// Unknown fields. Empty in strict mode, where they are errors.
    pub warnings: Vec<ValidationWarning>,
    /// Absent optional and recommended fields. `Some` only when
    /// [`Options::show_missing_optional`] was set and the report names a
    /// category and type.
    pub info: Option<Vec<ValidationInfo>>,
}

impl ValidationResult {
    /// `true` when there are no errors.
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Validate a report against the bundled XARF v4 schemas.
///
/// Flaws in the report come back in the [`ValidationResult`]. The `Err` case
/// is reserved for a broken bundled schema and does not happen in a
/// published release.
///
/// ```
/// use serde_json::json;
/// use xarf::{Options, validate};
///
/// let result = validate(&json!({"xarf_version": "4.2.0"}), Options::new()).unwrap();
/// assert!(!result.is_valid());
/// assert!(result.errors.iter().any(|e| e.field == "report_id"));
/// ```
pub fn validate(data: &Value, options: Options) -> Result<ValidationResult> {
    let reg = registry();
    let obj = data.as_object();
    let field = |name: &str| obj.and_then(|o| o.get(name)).and_then(Value::as_str);
    let category = field("category").unwrap_or("");
    let type_name = field("type").unwrap_or("");

    // A known (category, type) pair goes straight to that type's validator.
    // Anything else falls back to the master schema, which is what reports
    // the missing or unknown pair.
    let validator = match reg.validator_for(category, type_name, options.strict)? {
        Some(v) => v,
        None => reg.master_validator(options.strict)?,
    };

    let mut errors: Vec<ValidationError> = Vec::new();
    // `is_valid` short-circuits and allocates nothing, so a conforming
    // report never pays for error collection.
    if !validator.is_valid(data) {
        // Type schemas pull in the core schema more than once, so the same
        // violation can be reported several times over.
        let mut seen: HashSet<ValidationError> = HashSet::new();
        for err in validator.iter_errors(data) {
            let error = describe(&err, data);
            if seen.insert(error.clone()) {
                errors.push(error);
            }
        }
    }

    let mut warnings: Vec<ValidationWarning> = Vec::new();
    if !category.is_empty() && !type_name.is_empty() {
        if let Some(obj) = obj {
            let type_fields = reg.type_known_fields(category, type_name);
            for key in obj.keys() {
                if is_known_field(key, type_fields) {
                    continue;
                }
                let message = format!("Unknown field '{key}' is not defined in the XARF schema");
                if options.strict {
                    errors.push(ValidationError::new(key.clone(), message));
                } else {
                    warnings.push(ValidationWarning::new(key.clone(), message));
                }
            }
        }
    }

    let info = match obj {
        Some(obj)
            if options.show_missing_optional && !category.is_empty() && !type_name.is_empty() =>
        {
            let core = reg.core_optional_fields().iter();
            let typed = reg
                .type_optional_fields(category, type_name)
                .unwrap_or_default();
            Some(
                core.chain(typed)
                    .filter(|meta| !obj.contains_key(&meta.name))
                    .map(meta_to_info)
                    .collect(),
            )
        }
        _ => None,
    };

    Ok(ValidationResult {
        errors,
        warnings,
        info,
    })
}

/// Turn a schema error into a [`ValidationError`], pointing `field` at
/// something a person can act on.
fn describe(err: &jsonschema::ValidationError<'_>, data: &Value) -> ValidationError {
    let path = err.instance_path().as_str();
    let mut field = path.trim_start_matches('/').replace('/', ".");
    match err.kind() {
        // A missing property is reported against its parent. Name the
        // property itself.
        ValidationErrorKind::Required { property } => {
            if let Some(name) = property.as_str() {
                if !field.is_empty() {
                    field.push('.');
                }
                field.push_str(name);
            }
        }
        // The master schema's list of valid category/type pairs. The stock
        // message quotes the entire report back.
        ValidationErrorKind::AnyOf { .. }
            if path.is_empty() && err.schema_path().as_str() == COMBINATION_CHECK =>
        {
            let show = |key: &str| match data.get(key) {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            return ValidationError::new(
                "type",
                format!(
                    "'{}' is not a valid type for category '{}'",
                    show("type"),
                    show("category")
                ),
            );
        }
        _ => {}
    }
    ValidationError::new(field, err.to_string())
}

/// Where the master schema keeps its category/type pair check.
const COMBINATION_CHECK: &str = "/allOf/1/anyOf";

/// Whether `key` is defined for the report's type. The per-type list already
/// includes the core fields.
fn is_known_field(key: &str, type_fields: Option<&[String]>) -> bool {
    match type_fields {
        Some(fields) => fields.binary_search_by(|n| n.as_str().cmp(key)).is_ok(),
        None => CORE_FIELD_NAMES.binary_search(&key).is_ok(),
    }
}

/// Core fields, sorted, for reports whose type is not one the spec defines.
const CORE_FIELD_NAMES: &[&str] = &[
    "_internal",
    "category",
    "confidence",
    "description",
    "evidence",
    "evidence_source",
    "legacy_version",
    "report_id",
    "reporter",
    "sender",
    "source_identifier",
    "source_port",
    "tags",
    "timestamp",
    "type",
    "xarf_version",
];

fn meta_to_info(meta: &FieldMeta) -> ValidationInfo {
    let prefix = if meta.recommended {
        "RECOMMENDED"
    } else {
        "OPTIONAL"
    };
    // The schema's own descriptions open with a requirement level too, and
    // not always the one that applies to this report.
    let description = ["REQUIRED: ", "RECOMMENDED: ", "OPTIONAL: "]
        .iter()
        .find_map(|p| meta.description.strip_prefix(p))
        .unwrap_or(&meta.description);
    ValidationInfo::new(meta.name.clone(), format!("{prefix}: {description}"))
}

/// Just the errors from [`validate`].
pub fn quick_errors(data: &Value, strict: bool) -> Result<Vec<ValidationError>> {
    Ok(validate(data, Options::new().strict(strict))?.errors)
}

#[cfg(test)]
mod tests {
    use super::CORE_FIELD_NAMES;

    #[test]
    fn core_field_names_are_sorted_for_binary_search() {
        assert!(CORE_FIELD_NAMES.is_sorted());
    }
}
