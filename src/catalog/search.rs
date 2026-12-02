//! Accent- and case-insensitive matching for the search box.
//!
//! SQLite's `LIKE` only ignores case for ASCII, so "corazon" would not find
//! "corazón". The catalog is small (tens of products), so we fetch the list
//! and filter it here with a normalized comparison instead.

/// Lowercases and strips the Spanish accents so "Corazón" matches "corazon".
pub fn normalize(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// True when every word of `query` appears somewhere in `name`.
pub fn matches(name: &str, query: &str) -> bool {
    let haystack = normalize(name);
    normalize(query)
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_accents_and_case() {
        assert!(matches("Aros dorados corazón", "CORAZON"));
        assert!(matches("Collar piña", "pina"));
    }

    #[test]
    fn every_word_must_match() {
        assert!(matches("Aros perla colgante", "perla aros"));
        assert!(!matches("Aros perla", "perla collar"));
    }

    #[test]
    fn empty_query_matches_everything() {
        assert!(matches("Anillo flor", "   "));
    }
}
