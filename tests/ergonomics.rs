//! The conveniences layered over parse/validate/build: one-call entry
//! points, conversions, and how findings read when printed.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use xarf::{
    Category, Contact, Options, Report, ReportBuilder, ValidationError, ValidationInfo,
    ValidationWarning, XarfError, parse, parse_value, validate,
};

fn spam() -> Value {
    json!({
        "xarf_version": "4.2.0",
        "report_id": "550e8400-e29b-41d4-a716-446655440000",
        "timestamp": "2024-01-15T14:30:25Z",
        "reporter": {"org": "Acme", "contact": "abuse@acme.example", "domain": "acme.example"},
        "sender": {"org": "Acme", "contact": "abuse@acme.example", "domain": "acme.example"},
        "source_identifier": "192.0.2.1",
        "source_port": 25,
        "category": "messaging",
        "type": "spam",
        "protocol": "smtp",
        "smtp_from": "spam@bad.example",
    })
}

fn desk() -> Contact {
    Contact::new("Acme", "abuse@acme.example", "acme.example")
}

fn builder() -> ReportBuilder {
    ReportBuilder::new("messaging", "spam", "192.0.2.1")
        .reporter(desk())
        .sender(desk())
        .source_port(25)
        .extra("protocol", "smtp")
        .extra("smtp_from", "spam@bad.example")
}

// --- Options ---------------------------------------------------------------

#[test]
fn options_builder_matches_struct_literal() {
    assert_eq!(Options::new(), Options::default());
    assert_eq!(
        Options::new().strict(true),
        Options {
            strict: true,
            show_missing_optional: false
        }
    );
    assert_eq!(
        Options::new()
            .strict(true)
            .show_missing_optional(true)
            .strict(false),
        Options {
            strict: false,
            show_missing_optional: true
        }
    );
    const STRICT: Options = Options::new().strict(true);
    const { assert!(STRICT.strict) };
}

#[test]
fn old_option_names_are_the_same_type() {
    let options: xarf::ParseOptions = xarf::ValidateOptions {
        strict: true,
        ..Default::default()
    };
    let options: xarf::CreateReportOptions = options;
    let _: Options = options;
}

// --- parse → report --------------------------------------------------------

#[test]
fn from_json_returns_a_valid_report() {
    let report = Report::from_json(&spam().to_string()).unwrap();
    assert_eq!(report.category, Category::Messaging);
    assert_eq!(report.type_, "spam");
    assert_eq!(report.source_port, Some(25));
    assert_eq!(report.extra_str("protocol"), Some("smtp"));
    assert_eq!(report.extra_str("source_port"), None);
    assert_eq!(report.extra_str("missing"), None);
}

#[test]
fn from_str_is_from_json() {
    let json = spam().to_string();
    let parsed: Report = json.parse().unwrap();
    assert_eq!(parsed, Report::from_json(&json).unwrap());
}

#[test]
fn from_json_refuses_an_invalid_report() {
    let mut doc = spam();
    doc.as_object_mut().unwrap().remove("protocol");
    let err = Report::from_json(&doc.to_string()).unwrap_err();
    let XarfError::Validation(errors) = &err else {
        panic!("expected Validation, got {err:?}");
    };
    assert!(errors.iter().any(|e| e.field == "protocol"));
    assert_eq!(err.validation_errors(), errors.as_slice());
}

#[test]
fn from_json_passes_through_json_errors() {
    assert!(matches!(
        Report::from_json("{"),
        Err(XarfError::InvalidJson(_))
    ));
    assert!(matches!(
        Report::from_json("[]"),
        Err(XarfError::InvalidJson(_))
    ));
    let err = Report::from_json("{").unwrap_err();
    assert!(err.validation_errors().is_empty());
}

#[test]
fn into_report_needs_both_a_report_and_no_errors() {
    // Valid: a report.
    assert!(
        parse_value(spam(), Options::new())
            .unwrap()
            .into_report()
            .is_ok()
    );

    // Lenient parse of a flawed report keeps the report but it is not valid.
    let mut doc = spam();
    doc["protocol"] = json!("carrier-pigeon");
    let result = parse_value(doc.clone(), Options::new()).unwrap();
    assert!(result.report.is_some());
    assert!(!result.is_valid());
    assert!(matches!(result.into_report(), Err(XarfError::Validation(e)) if !e.is_empty()));

    // Strict parse of the same drops the report.
    let result = parse_value(doc, Options::new().strict(true)).unwrap();
    assert!(result.report.is_none());
    assert!(result.into_report().is_err());
}

#[test]
fn unknown_fields_warn_but_still_yield_a_report() {
    let mut doc = spam();
    doc["made_up"] = json!(1);
    let result = parse_value(doc, Options::new()).unwrap();
    assert!(result.is_valid());
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(result.warnings[0].field, "made_up");
    let report = result.into_report().unwrap();
    assert_eq!(report.extra("made_up"), Some(&json!(1)));
}

// --- error reporting -------------------------------------------------------

#[test]
fn missing_properties_are_named_in_field() {
    let result = validate(
        &json!({"category": "messaging", "type": "spam"}),
        Options::new(),
    )
    .unwrap();
    let fields: Vec<&str> = result.errors.iter().map(|e| e.field.as_str()).collect();
    for required in [
        "xarf_version",
        "report_id",
        "timestamp",
        "reporter",
        "sender",
        "protocol",
    ] {
        assert!(fields.contains(&required), "{required} not in {fields:?}");
    }
    assert!(!fields.contains(&""), "{:?}", result.errors);
}

#[test]
fn nested_missing_properties_get_a_dotted_path() {
    let mut doc = spam();
    doc["reporter"].as_object_mut().unwrap().remove("domain");
    doc["evidence"] = json!([{"content_type": "text/plain"}]);
    let result = validate(&doc, Options::new()).unwrap();
    let mut fields: Vec<&str> = result.errors.iter().map(|e| e.field.as_str()).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["evidence.0.payload", "reporter.domain"]);
}

#[test]
fn bad_category_type_pair_gets_a_short_message() {
    let mut doc = spam();
    doc["evidence"] = json!([{"content_type": "text/plain", "payload": "QUFB".repeat(5000)}]);
    for (category, type_name) in [
        ("messaging", "ddos"),
        ("nonsense", "spam"),
        ("content", "nope"),
    ] {
        doc["category"] = json!(category);
        doc["type"] = json!(type_name);
        let result = validate(&doc, Options::new()).unwrap();
        let expected = ValidationError::new(
            "type",
            format!("'{type_name}' is not a valid type for category '{category}'"),
        );
        assert!(result.errors.contains(&expected), "{:?}", result.errors);
        // The stock message for this quotes the whole report, evidence and all.
        for error in &result.errors {
            assert!(error.message.len() < 200, "{error}");
        }
    }
}

#[test]
fn non_string_category_is_reported_not_panicked_on() {
    let mut doc = spam();
    doc["category"] = json!(7);
    let result = validate(&doc, Options::new()).unwrap();
    assert!(!result.is_valid());
    assert!(result.errors.iter().any(|e| e.field == "category"));
    assert!(
        result.errors.iter().all(|e| e.message.len() < 200),
        "{:?}",
        result.errors
    );
}

#[test]
fn findings_display_as_field_colon_message() {
    assert_eq!(
        ValidationError::new("a.b", "is wrong").to_string(),
        "a.b: is wrong"
    );
    assert_eq!(ValidationError::new("", "is wrong").to_string(), "is wrong");
    assert_eq!(ValidationWarning::new("x", "odd").to_string(), "x: odd");
    assert_eq!(ValidationInfo::new("x", "absent").to_string(), "x: absent");
}

#[test]
fn findings_serialize_to_json() {
    let e = ValidationError::new("reporter.contact", "not an email");
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        json!({"field": "reporter.contact", "message": "not an email"})
    );
}

#[test]
fn validation_error_display_leads_with_the_first_problem() {
    let none = XarfError::Validation(vec![]);
    assert_eq!(none.to_string(), "validation failed");
    let one = XarfError::Validation(vec![ValidationError::new("a", "bad")]);
    assert_eq!(one.to_string(), "validation failed: a: bad");
    let three = XarfError::Validation(vec![
        ValidationError::new("a", "bad"),
        ValidationError::new("b", "worse"),
        ValidationError::new("c", "worst"),
    ]);
    assert_eq!(three.to_string(), "validation failed: a: bad (and 2 more)");
}

#[test]
fn errors_work_with_question_mark_and_boxed_errors() {
    fn run() -> Result<Report, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Report::from_json("{}")?)
    }
    assert!(
        run()
            .unwrap_err()
            .to_string()
            .starts_with("validation failed")
    );
    let boxed: Box<dyn std::error::Error> = Box::new(ValidationError::new("a", "bad"));
    assert_eq!(boxed.to_string(), "a: bad");
}

#[test]
fn info_messages_carry_one_requirement_level() {
    let result = validate(&spam(), Options::new().show_missing_optional(true)).unwrap();
    let info = result.info.unwrap();
    assert!(!info.is_empty());
    for item in &info {
        let levels = ["REQUIRED: ", "RECOMMENDED: ", "OPTIONAL: "]
            .iter()
            .map(|level| item.message.matches(level).count())
            .sum::<usize>();
        assert_eq!(levels, 1, "{item}");
    }
    let names: Vec<&str> = info.iter().map(|i| i.field.as_str()).collect();
    assert!(names.contains(&"confidence") && names.contains(&"smtp_to"));
    assert!(!names.contains(&"protocol"));
}

// --- Category --------------------------------------------------------------

#[test]
fn category_converts_both_ways() {
    for category in Category::ALL {
        let name = category.as_str();
        assert!(category.is_known());
        assert_eq!(Category::from(name), category);
        assert_eq!(Category::from(name.to_string()), category);
        assert_eq!(name.parse::<Category>().unwrap(), category);
        assert_eq!(category.to_string(), name);
        assert_eq!(String::from(category.clone()), name);
        assert_eq!(AsRef::<str>::as_ref(&category), name);
        assert!(category == name && category == *name);
        assert_eq!(serde_json::to_value(&category).unwrap(), json!(name));
    }
}

#[test]
fn category_all_matches_the_schemas() {
    let from_schemas: std::collections::BTreeSet<&str> = xarf::schemas::registry()
        .known_combinations()
        .map(|(category, _)| category)
        .collect();
    let from_enum: std::collections::BTreeSet<&str> =
        Category::ALL.iter().map(Category::as_str).collect();
    assert_eq!(from_enum, from_schemas);
}

#[test]
fn unknown_category_keeps_its_text() {
    let other = Category::from("Messaging");
    assert_eq!(other, Category::Other("Messaging".into()));
    assert!(!other.is_known());
    assert_eq!(other.to_string(), "Messaging");
    assert_eq!(String::from(other), "Messaging");
    #[allow(deprecated)]
    let old = Category::from_str_value("content");
    assert_eq!(old, Category::Content);
}

#[test]
fn categories_work_as_map_keys() {
    let mut counts: BTreeMap<Category, usize> = BTreeMap::new();
    for name in ["content", "messaging", "content"] {
        *counts.entry(name.into()).or_default() += 1;
    }
    assert_eq!(counts[&Category::Content], 2);
    assert_eq!(counts[&Category::Messaging], 1);
}

// --- ReportBuilder ---------------------------------------------------------

#[test]
fn build_returns_the_report() {
    let report = builder().build().unwrap();
    assert_eq!(report.category, "messaging");
    assert_eq!(report.xarf_version, xarf::SPEC_VERSION);
    assert!(report.validate(Options::new()).unwrap().is_valid());
}

#[test]
fn build_accepts_a_category_enum() {
    let report = ReportBuilder::new(Category::Messaging, "spam", "192.0.2.1")
        .reporter(desk())
        .sender(desk())
        .source_port(25)
        .extra("protocol", "smtp")
        .extra("smtp_from", "spam@bad.example")
        .build()
        .unwrap();
    assert_eq!(report.category, Category::Messaging);
}

#[test]
fn extra_takes_any_json_convertible_value() {
    let report = builder()
        .extra("subject", String::from("Cheap meds"))
        .extra("recipient_count", 1200)
        .extra(
            "spam_indicators",
            json!({"suspicious_links": ["http://bad.example"]}),
        )
        .build()
        .unwrap();
    assert_eq!(report.extra("subject"), Some(&json!("Cheap meds")));
    assert_eq!(report.extra("recipient_count"), Some(&json!(1200)));
    assert!(report.extra("spam_indicators").unwrap().is_object());
}

#[test]
fn tag_appends_and_tags_replaces() {
    let report = builder().tag("a:1").tag("b:2").build().unwrap();
    assert_eq!(report.tags.unwrap(), ["a:1", "b:2"]);
    let report = builder()
        .tag("a:1")
        .tags(["c:3"])
        .tag("d:4")
        .build()
        .unwrap();
    assert_eq!(report.tags.unwrap(), ["c:3", "d:4"]);
}

#[test]
fn build_refuses_an_invalid_report() {
    let err = builder()
        .extra("protocol", "carrier-pigeon")
        .build()
        .unwrap_err();
    assert!(
        err.validation_errors()
            .iter()
            .any(|e| e.field == "protocol"),
        "{err}"
    );

    let err = builder().confidence(1.5).build().unwrap_err();
    assert!(
        err.validation_errors()
            .iter()
            .any(|e| e.field == "confidence"),
        "{err}"
    );
}

#[test]
fn build_names_the_missing_contact() {
    let no_reporter = ReportBuilder::new("messaging", "spam", "192.0.2.1").sender(desk());
    let err = no_reporter.build().unwrap_err();
    assert_eq!(err.validation_errors()[0].field, "reporter");

    let no_sender = ReportBuilder::new("messaging", "spam", "192.0.2.1").reporter(desk());
    let err = no_sender.build_with_options(Options::new()).unwrap_err();
    assert_eq!(err.validation_errors()[0].field, "sender");
}

#[test]
fn build_with_options_reports_instead_of_failing() {
    let result = builder()
        .extra("made_up", true)
        .build_with_options(Options::new().show_missing_optional(true))
        .unwrap();
    assert!(result.is_valid());
    assert_eq!(result.warnings.len(), 1);
    assert!(result.info.is_some());

    let strict = builder()
        .build_with_options(Options::new().strict(true))
        .unwrap();
    assert!(!strict.is_valid());
    assert!(strict.report.is_none());
}

// --- Report ----------------------------------------------------------------

#[test]
fn report_json_helpers_agree() {
    let report = builder().build().unwrap();
    let compact = report.to_json();
    let pretty = report.to_json_pretty();
    assert!(!compact.contains('\n') && pretty.contains('\n'));
    let from_compact: Value = serde_json::from_str(&compact).unwrap();
    let from_pretty: Value = serde_json::from_str(&pretty).unwrap();
    assert_eq!(from_compact, from_pretty);
    assert_eq!(from_compact, report.to_json_value());
    assert_eq!(Report::from_json(&compact).unwrap(), report);
}

#[test]
fn serialized_reports_lead_with_core_fields() {
    let json = builder().build().unwrap().to_json();
    assert!(
        json.starts_with(r#"{"xarf_version":"4.2.0","report_id":""#),
        "{json}"
    );
    let protocol = json.find("\"protocol\"").unwrap();
    let smtp_from = json.find("\"smtp_from\"").unwrap();
    assert!(json.find("\"type\"").unwrap() < protocol && protocol < smtp_from);
}

#[test]
fn validate_sees_changes_made_after_parsing() {
    let mut report = Report::from_json(&spam().to_string()).unwrap();
    assert!(report.validate(Options::new()).unwrap().is_valid());

    assert_eq!(
        report.set_extra("protocol", "carrier-pigeon"),
        Some(json!("smtp"))
    );
    let result = report.validate(Options::new()).unwrap();
    assert_eq!(result.errors.len(), 1);
    assert_eq!(result.errors[0].field, "protocol");

    report.set_extra("protocol", "smtp");
    report.category = Category::Other("nonsense".into());
    assert!(!report.validate(Options::new()).unwrap().is_valid());
}

#[test]
fn strip_internal_removes_it_from_output() {
    let mut internal = serde_json::Map::new();
    internal.insert("ticket".into(), json!("ABUSE-1"));
    let mut report = builder().internal(internal).build().unwrap();
    assert!(report.to_json().contains("_internal"));
    let taken = report.strip_internal().unwrap();
    assert_eq!(taken["ticket"], "ABUSE-1");
    assert!(!report.to_json().contains("_internal"));
    assert_eq!(report.strip_internal(), None);
}

// --- serde -----------------------------------------------------------------

#[test]
fn report_deserialize_reports_missing_and_mistyped_fields() {
    let mut doc = spam();
    doc.as_object_mut().unwrap().remove("timestamp");
    let err = serde_json::from_value::<Report>(doc)
        .unwrap_err()
        .to_string();
    assert!(err.contains("missing field `timestamp`"), "{err}");

    let mut doc = spam();
    doc["source_port"] = json!(70000);
    assert!(serde_json::from_value::<Report>(doc).is_err());

    let err = serde_json::from_value::<Report>(json!([1, 2]))
        .unwrap_err()
        .to_string();
    assert!(err.contains("a XARF report object"), "{err}");
}

#[test]
fn report_deserialize_rejects_duplicate_core_fields() {
    let json = r#"{"xarf_version": "4.2.0", "xarf_version": "4.2.0"}"#;
    let err = serde_json::from_str::<Report>(json)
        .unwrap_err()
        .to_string();
    assert!(err.contains("duplicate field `xarf_version`"), "{err}");
}

#[test]
fn report_deserialize_treats_null_optionals_as_absent() {
    let mut doc = spam();
    for key in [
        "source_port",
        "evidence",
        "tags",
        "confidence",
        "description",
        "_internal",
    ] {
        doc[key] = Value::Null;
    }
    let report: Report = serde_json::from_value(doc).unwrap();
    assert_eq!(report.source_port, None);
    assert_eq!(report.evidence, None);
    assert_eq!(report.tags, None);
    assert_eq!(report.internal, None);
    assert!(report.extra.keys().eq(["protocol", "smtp_from"]));
    assert!(!report.to_json().contains("null"));
}

#[test]
fn report_deserialize_reads_straight_from_text() {
    let json = serde_json::to_string_pretty(&spam()).unwrap();
    let direct: Report = serde_json::from_str(&json).unwrap();
    assert_eq!(direct, parse(&json).unwrap().into_report().unwrap());
    let from_bytes: Report = serde_json::from_slice(json.as_bytes()).unwrap();
    assert_eq!(from_bytes, direct);
}

#[test]
fn warm_up_is_idempotent_and_leaves_validation_working() {
    xarf::schemas::warm_up();
    xarf::schemas::warm_up();
    assert!(
        validate(&spam(), Options::new().strict(false))
            .unwrap()
            .is_valid()
    );
}
