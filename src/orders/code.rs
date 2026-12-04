//! Short order codes the shopper can read out on WhatsApp ("A7K2QX").

/// No `0/O` or `1/I`: they are easy to confuse when dictated or handwritten.
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 6;

pub fn generate() -> String {
    let mut raw = [0u8; CODE_LEN];
    getrandom::fill(&mut raw).expect("system randomness is available");
    raw.iter()
        .map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char)
        .collect()
}

/// True for strings that could be a code (used before touching the database).
pub fn looks_valid(code: &str) -> bool {
    code.len() == CODE_LEN && code.bytes().all(|b| ALPHABET.contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_have_the_right_shape_and_vary() {
        let a = generate();
        assert!(looks_valid(&a), "{a}");
        let many: std::collections::HashSet<_> = (0..50).map(|_| generate()).collect();
        assert!(many.len() > 45);
    }

    #[test]
    fn lookalike_or_malformed_codes_are_rejected() {
        for bad in [
            "", "A7K2Q", "A7K2QXX", "A7K2Q0", "a7k2qx", "A7K 2Q", "A7K2Q'",
        ] {
            assert!(!looks_valid(bad), "{bad}");
        }
    }
}
