//! Evidence creation, decoding, and integrity checks.

use xarf::{Evidence, HashAlgorithm, XarfError};

#[test]
fn new_encodes_sizes_and_hashes() {
    let e = Evidence::new("text/plain", b"hello");
    assert_eq!(e.content_type, "text/plain");
    assert_eq!(e.payload, "aGVsbG8=");
    assert_eq!(e.size, Some(5));
    assert_eq!(
        e.hash.as_deref(),
        Some("sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824")
    );
    assert_eq!(e.description, None);
}

#[test]
fn new_accepts_anything_byte_like() {
    let from_str = Evidence::new("text/plain", "hello");
    assert_eq!(from_str, Evidence::new("text/plain", b"hello"));
    assert_eq!(
        from_str,
        Evidence::new("text/plain", vec![104, 101, 108, 108, 111])
    );
    assert_eq!(from_str, Evidence::new("text/plain", String::from("hello")));
    assert_eq!(from_str, xarf::create_evidence("text/plain", b"hello"));
}

#[test]
fn known_digests_for_every_algorithm() {
    // Digests of "abc" from the algorithms' own specifications.
    let expected = [
        (
            HashAlgorithm::Sha256,
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            HashAlgorithm::Sha512,
            "sha512:ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ),
        (
            HashAlgorithm::Sha1,
            "sha1:a9993e364706816aba3e25717850c26c9cd0d89d",
        ),
        (HashAlgorithm::Md5, "md5:900150983cd24fb0d6963f7d28e17f72"),
    ];
    for (algorithm, hash) in expected {
        assert_eq!(algorithm.hash(b"abc"), hash);
        let e = Evidence::with_hash("text/plain", b"abc", algorithm);
        assert_eq!(e.hash.as_deref(), Some(hash));
        e.verify().unwrap();
    }
    assert_eq!(HashAlgorithm::ALL.len(), expected.len());
}

#[test]
fn algorithm_names_round_trip() {
    for algorithm in HashAlgorithm::ALL {
        assert_eq!(algorithm.to_string(), algorithm.prefix());
        assert_eq!(
            algorithm.prefix().parse::<HashAlgorithm>().unwrap(),
            algorithm
        );
        assert_eq!(
            algorithm
                .prefix()
                .to_uppercase()
                .parse::<HashAlgorithm>()
                .unwrap(),
            algorithm
        );
    }
    assert_eq!(HashAlgorithm::default(), HashAlgorithm::Sha256);
    let err = "crc32".parse::<HashAlgorithm>().unwrap_err();
    assert!(matches!(err, XarfError::Evidence(_)));
    assert!(err.to_string().contains("crc32"));
}

#[test]
fn decode_returns_the_original_bytes() {
    let bytes: Vec<u8> = (0..=255).collect();
    assert_eq!(
        Evidence::new("application/octet-stream", &bytes)
            .decode()
            .unwrap(),
        bytes
    );
    assert_eq!(Evidence::new("text/plain", b"").decode().unwrap(), b"");
}

#[test]
fn decode_rejects_bad_base64() {
    let mut e = Evidence::new("text/plain", b"hello");
    e.payload = "not base64!".into();
    assert!(matches!(e.decode(), Err(XarfError::Evidence(_))));
    assert!(matches!(e.verify(), Err(XarfError::Evidence(_))));
}

#[test]
fn verify_catches_a_tampered_payload() {
    let mut e = Evidence::new("text/plain", b"hello");
    e.payload = Evidence::new("text/plain", b"jello").payload;
    let err = e.verify().unwrap_err().to_string();
    assert!(err.contains("sha256 mismatch"), "{err}");
}

#[test]
fn verify_catches_a_wrong_size() {
    let mut e = Evidence::new("text/plain", b"hello");
    e.size = Some(6);
    let err = e.verify().unwrap_err().to_string();
    assert!(err.contains("size mismatch"), "{err}");
}

#[test]
fn verify_rejects_malformed_and_unknown_hashes() {
    let mut e = Evidence::new("text/plain", b"hello");
    e.hash = Some("2cf24dba5fb0a30e26e83b2ac5b9e29e".into());
    assert!(
        e.verify()
            .unwrap_err()
            .to_string()
            .contains("algorithm:hex")
    );
    e.hash = Some("crc32:deadbeef".into());
    assert!(e.verify().unwrap_err().to_string().contains("crc32"));
}

#[test]
fn verify_ignores_hex_case_and_absent_fields() {
    let mut e = Evidence::new("text/plain", b"hello");
    e.hash = e.hash.map(|h| {
        let (algorithm, hex) = h.split_once(':').unwrap();
        format!("{algorithm}:{}", hex.to_uppercase())
    });
    e.verify().unwrap();

    e.hash = None;
    e.size = None;
    e.verify().unwrap();
}

#[test]
fn with_description_sets_only_the_description() {
    let plain = Evidence::new("text/plain", b"hello");
    let described = plain.clone().with_description("greeting");
    assert_eq!(described.description.as_deref(), Some("greeting"));
    assert_eq!(
        Evidence {
            description: None,
            ..described
        },
        plain
    );
}

#[test]
fn every_corpus_evidence_item_decodes_or_is_reported() {
    // Sample payloads are placeholders more often than real base64. The
    // point is that neither call panics on whatever is in there.
    let mut seen = 0;
    for dir in ["tests/spec_samples", "tests/parser_test_samples/valid/v4"] {
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                stack.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            let json = std::fs::read_to_string(&path).unwrap();
            let Some(report) = xarf::parse(&json).unwrap().report else {
                continue;
            };
            for e in report.evidence.iter().flatten() {
                let _ = e.decode();
                let _ = e.verify();
                seen += 1;
            }
        }
    }
    assert!(seen > 30, "only {seen} evidence items in the corpus");
}
