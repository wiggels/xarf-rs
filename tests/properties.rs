//! Property tests: things that must hold for any input, not just the
//! samples someone thought to write down.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use proptest::prelude::*;
use serde_json::{Map, Value, json};
use xarf::schemas::registry;
use xarf::{Evidence, HashAlgorithm, Options, Report, parse, parse_value, validate};

/// Arbitrary JSON, a few levels deep.
fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        // Two decimal places: serde_json only guarantees that long floats
        // survive a round trip with its `float_roundtrip` feature, which this
        // crate leaves for the application to choose.
        (-100_000_000i64..100_000_000).prop_map(|n| Value::from(n as f64 / 100.0)),
        ".{0,12}".prop_map(Value::from),
        // Values that mean something to the schemas.
        prop_oneof![
            Just("messaging"),
            Just("content"),
            Just("spam"),
            Just("ddos"),
            Just("4.2.0"),
            Just("3"),
            Just("192.0.2.1"),
            Just("abuse@acme.example"),
            Just("2024-01-15T14:30:25Z"),
            Just("550e8400-e29b-41d4-a716-446655440000"),
        ]
        .prop_map(Value::from),
    ];
    leaf.prop_recursive(3, 24, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::vec((any_key(), inner), 0..6)
                .prop_map(|kv| Value::Object(kv.into_iter().collect::<Map<_, _>>())),
        ]
    })
}

/// Keys the crate looks at, plus noise.
fn any_key() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => prop::sample::select(vec![
            "xarf_version", "report_id", "timestamp", "reporter", "sender",
            "source_identifier", "source_port", "category", "type", "evidence",
            "evidence_source", "tags", "confidence", "description", "_internal",
            "legacy_version", "protocol", "url", "org", "contact", "domain",
            "content_type", "payload", "hash", "size",
            "Version", "ReporterInfo", "Report", "ReportType", "Source", "IP",
            "SourceIp", "Url", "Date", "Protocol", "Attachment", "Samples", "Data",
            "ReporterOrg", "ReporterOrgEmail", "ReporterContactEmail",
            "AdditionalInfo", "SourcePort", "Port",
        ]).prop_map(String::from),
        1 => "[a-z_]{1,8}",
    ]
}

fn valid_corpus() -> &'static [Value] {
    static CORPUS: OnceLock<Vec<Value>> = OnceLock::new();
    CORPUS.get_or_init(|| {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.push(path);
                }
            }
        }
        let mut paths = Vec::new();
        walk(Path::new("tests/spec_samples"), &mut paths);
        walk(Path::new("tests/parser_test_samples/valid/v4"), &mut paths);
        paths.sort();
        let docs: Vec<Value> = paths
            .iter()
            .map(|p| serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap())
            .filter(|doc| validate(doc, Options::new()).unwrap().is_valid())
            .collect();
        // The shared parser corpus predates spec 4.2, so a good part of its
        // "valid" set no longer validates. All 32 spec samples do.
        assert!(docs.len() >= 32, "only {} valid samples", docs.len());
        docs
    })
}

/// A valid sample with one top-level field overwritten by arbitrary JSON.
fn damaged_sample() -> impl Strategy<Value = Value> {
    (
        any::<prop::sample::Index>(),
        any::<prop::sample::Index>(),
        any_json(),
    )
        .prop_map(|(doc, key, replacement)| {
            let mut doc = doc.get(valid_corpus()).clone();
            let obj = doc.as_object_mut().unwrap();
            let key = key.get(&obj.keys().cloned().collect::<Vec<_>>()).clone();
            obj.insert(key, replacement);
            doc
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// No JSON value makes `validate` or `parse_value` panic, and the two
    /// option flags only ever do what they say.
    #[test]
    fn arbitrary_json_never_panics(doc in any_json()) {
        for strict in [false, true] {
            let options = Options::new().strict(strict).show_missing_optional(true);
            let checked = validate(&doc, options).unwrap();
            prop_assert_eq!(checked.is_valid(), checked.errors.is_empty());
            if strict {
                prop_assert!(checked.warnings.is_empty());
            }
            // Fatal errors are allowed (bad v3 input); panics are not.
            if let Ok(parsed) = parse_value(doc.clone(), options) {
                if strict && !parsed.is_valid() {
                    prop_assert!(parsed.report.is_none());
                }
                if parsed.report.is_none() {
                    prop_assert!(!parsed.is_valid());
                }
            }
        }
    }

    /// Nor does any string make `parse` panic.
    #[test]
    fn arbitrary_text_never_panics(text in ".{0,200}") {
        let _ = parse(&text);
        let _ = Report::from_json(&text);
    }

    /// The per-type validators and the master schema agree on whether a
    /// report is valid, whatever was done to it.
    #[test]
    fn fast_path_agrees_with_master_schema(doc in damaged_sample()) {
        for strict in [false, true] {
            let ours = validate(&doc, Options::new().strict(strict)).unwrap();
            let schema_errors = ours
                .errors
                .iter()
                .filter(|e| !e.message.starts_with("Unknown field '"))
                .count();
            let master = registry().master_validator(strict).unwrap();
            prop_assert_eq!(schema_errors == 0, master.is_valid(&doc), "strict={}", strict);
        }
    }

    /// Whatever `parse` hands back as a report survives being written out
    /// and read back in, by this crate or by serde alone.
    #[test]
    fn reports_round_trip(doc in damaged_sample()) {
        let Ok(parsed) = parse_value(doc, Options::new()) else { return Ok(()) };
        let valid = parsed.is_valid();
        let Some(report) = parsed.report else { return Ok(()) };

        let json = report.to_json();
        let by_serde: Report = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&by_serde, &report);
        let by_value: Report = serde_json::from_value(report.to_json_value()).unwrap();
        prop_assert_eq!(&by_value, &report);

        // Writing a valid report out never makes it invalid. The reverse
        // can happen: a core field set to `null` is an error on the way in
        // and simply absent on the way out.
        if valid {
            prop_assert!(report.validate(Options::new()).unwrap().is_valid());
            prop_assert_eq!(&Report::from_json(&json).unwrap(), &report);
        }
    }

    /// Strict mode only ever adds errors.
    #[test]
    fn strict_is_at_least_as_strict(doc in damaged_sample()) {
        let lenient = validate(&doc, Options::new()).unwrap();
        let strict = validate(&doc, Options::new().strict(true)).unwrap();
        prop_assert!(strict.errors.len() >= lenient.errors.len() + lenient.warnings.len());
        if strict.is_valid() {
            prop_assert!(lenient.is_valid() && lenient.warnings.is_empty());
        }
    }

    /// Evidence built from bytes decodes to those bytes and verifies;
    /// change the payload and it no longer does.
    #[test]
    fn evidence_round_trips_and_detects_tampering(
        bytes in prop::collection::vec(any::<u8>(), 0..512),
        other in prop::collection::vec(any::<u8>(), 0..512),
        algorithm in prop::sample::select(HashAlgorithm::ALL.to_vec()),
    ) {
        let evidence = Evidence::with_hash("application/octet-stream", &bytes, algorithm);
        prop_assert_eq!(evidence.decode().unwrap(), bytes.clone());
        prop_assert!(evidence.verify().is_ok());
        prop_assert_eq!(evidence.size, Some(bytes.len() as u64));

        if other != bytes {
            let mut forged = evidence.clone();
            forged.payload = Evidence::new("application/octet-stream", &other).payload;
            prop_assert!(forged.verify().is_err());
        }

        // And it is acceptable to the schema as part of a report.
        let mut doc = valid_corpus()[0].clone();
        doc["evidence"] = json!([evidence]);
        prop_assert!(validate(&doc, Options::new()).unwrap().is_valid());
    }
}
