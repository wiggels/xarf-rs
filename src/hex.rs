//! Lower-case hex encoding for digests.

const TABLE: &[u8; 16] = b"0123456789abcdef";

/// Encode `bytes` as lower-case hex.
pub(crate) fn encode(bytes: &[u8]) -> String {
    encode_prefixed("", bytes)
}

/// `prefix` followed by `bytes` as lower-case hex, in one allocation.
pub(crate) fn encode_prefixed(prefix: &str, bytes: &[u8]) -> String {
    let mut out = vec![0u8; prefix.len() + bytes.len() * 2];
    let (head, tail) = out.split_at_mut(prefix.len());
    head.copy_from_slice(prefix.as_bytes());
    for (pair, &b) in tail.chunks_exact_mut(2).zip(bytes) {
        pair[0] = TABLE[usize::from(b >> 4)];
        pair[1] = TABLE[usize::from(b & 0x0f)];
    }
    // A str prefix followed by ASCII hex digits is always UTF-8.
    String::from_utf8(out).expect("hex output is ASCII")
}

#[cfg(test)]
mod tests {
    use super::{encode, encode_prefixed};

    #[test]
    fn encodes_every_byte() {
        assert_eq!(encode(&[]), "");
        assert_eq!(encode(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
        assert_eq!(encode_prefixed("é:", &[0xab]), "é:ab");
        let all: Vec<u8> = (0..=255).collect();
        let hex = encode(&all);
        assert_eq!(hex.len(), 512);
        for (i, pair) in hex.as_bytes().chunks(2).enumerate() {
            let s = std::str::from_utf8(pair).unwrap();
            assert_eq!(u8::from_str_radix(s, 16).unwrap() as usize, i);
        }
    }
}
