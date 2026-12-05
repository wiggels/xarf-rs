//! `validate` dispatches known `(category, type)` pairs to a per-type
//! validator instead of the master schema. These tests pin the two to the
//! same verdict, error for error, across the whole corpus and a set of
//! mutations of it.

use std::fs;
use std::path::{Path, PathBuf};

use jsonschema::error::ValidationErrorKind;
use serde_json::{Value, json};
use xarf::schemas::registry;
use xarf::{Options, ValidationError, validate};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "json") {
            out.push(path);
        }
    }
}

fn corpus() -> Vec<(PathBuf, Value)> {
    let mut paths = Vec::new();
    collect(Path::new("tests/spec_samples"), &mut paths);
    collect(Path::new("tests/parser_test_samples"), &mut paths);
    paths.sort();
    // Some invalid samples are not JSON at all; those never reach a schema.
    let docs: Vec<(PathBuf, Value)> = paths
        .into_iter()
        .filter_map(|p| {
            let v = serde_json::from_str(&fs::read_to_string(&p).unwrap()).ok()?;
            Some((p, v))
        })
        .collect();
    assert!(docs.len() > 70, "corpus went missing: {}", docs.len());
    docs
}

/// Stands in for the category/type pair error, whose wording `validate`
/// replaces.
const BAD_PAIR: &str = "<bad category/type pair>";

/// What the master schema alone says, with `field` and duplicates handled
/// the way `validate` handles them.
fn master_errors(data: &Value, strict: bool) -> Vec<ValidationError> {
    let validator = registry().master_validator(strict).unwrap();
    let mut out: Vec<ValidationError> = Vec::new();
    for err in validator.iter_errors(data) {
        let mut field = err
            .instance_path()
            .as_str()
            .trim_start_matches('/')
            .replace('/', ".");
        let mut message = err.to_string();
        match err.kind() {
            ValidationErrorKind::Required { property } => {
                if !field.is_empty() {
                    field.push('.');
                }
                field.push_str(property.as_str().unwrap());
            }
            ValidationErrorKind::AnyOf { .. } if field.is_empty() => {
                field = "type".into();
                message = BAD_PAIR.into();
            }
            _ => {}
        }
        let e = ValidationError::new(field, message);
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// Schema errors only: strict mode appends unknown-field errors after them.
fn schema_errors(data: &Value, strict: bool) -> Vec<ValidationError> {
    validate(data, Options::new().strict(strict))
        .unwrap()
        .errors
        .into_iter()
        .filter(|e| !e.message.starts_with("Unknown field '"))
        .map(|mut e| {
            if e.message.contains("is not a valid type for category") {
                e.message = BAD_PAIR.into();
            }
            e
        })
        .collect()
}

fn assert_agrees(label: &str, data: &Value) {
    for strict in [false, true] {
        assert_eq!(
            schema_errors(data, strict),
            master_errors(data, strict),
            "{label} (strict={strict})"
        );
    }
}

/// Every single-step corruption of `doc` worth checking.
fn mutations(doc: &Value) -> Vec<(String, Value)> {
    let obj = doc.as_object().unwrap();
    let mut out = Vec::new();
    for key in obj.keys() {
        let mut removed = doc.clone();
        removed.as_object_mut().unwrap().remove(key);
        out.push((format!("remove {key}"), removed));

        for (name, bad) in [
            ("null", Value::Null),
            ("number", json!(-7.5)),
            ("string", json!("not a valid value")),
            ("array", json!([1, "two", null])),
            ("object", json!({"nested": true})),
        ] {
            let mut swapped = doc.clone();
            swapped[key.as_str()] = bad;
            out.push((format!("{key} = {name}"), swapped));
        }
    }
    for (name, extra) in [
        ("unknown field", json!({"definitely_not_in_the_spec": 1})),
        ("bad port", json!({"source_port": 70000})),
        ("bad confidence", json!({"confidence": 2})),
        ("bad evidence", json!({"evidence": [{"payload": 3}]})),
        ("foreign type", json!({"type": "spam"})),
        ("foreign category", json!({"category": "reputation"})),
        ("unknown type", json!({"type": "nope"})),
        ("unknown category", json!({"category": "nope"})),
    ] {
        let mut patched = doc.clone();
        for (k, v) in extra.as_object().unwrap() {
            patched[k.as_str()] = v.clone();
        }
        out.push((name.to_string(), patched));
    }
    out
}

#[test]
fn corpus_matches_master_schema() {
    for (path, doc) in corpus() {
        assert_agrees(&path.display().to_string(), &doc);
    }
}

#[test]
fn mutated_corpus_matches_master_schema() {
    let mut checked = 0;
    for (path, doc) in corpus() {
        if !doc.is_object() {
            continue;
        }
        for (what, mutated) in mutations(&doc) {
            assert_agrees(&format!("{}: {what}", path.display()), &mutated);
            checked += 1;
        }
    }
    assert!(checked > 5000, "only {checked} mutations checked");
}

#[test]
fn every_known_pair_has_a_validator() {
    let reg = registry();
    let pairs: Vec<_> = reg.known_combinations().collect();
    assert_eq!(pairs.len(), 32);
    for (category, type_name) in pairs {
        for strict in [false, true] {
            assert!(
                reg.validator_for(category, type_name, strict)
                    .unwrap()
                    .is_some(),
                "{category}/{type_name} strict={strict}"
            );
        }
    }
    assert!(
        reg.validator_for("messaging", "ddos", false)
            .unwrap()
            .is_none()
    );
    assert!(reg.validator_for("", "", true).unwrap().is_none());
}

#[test]
fn non_object_input_still_reports_through_master() {
    for doc in [json!([]), json!("report"), json!(4), Value::Null] {
        assert_agrees("non-object", &doc);
        assert!(!schema_errors(&doc, false).is_empty());
    }
}
