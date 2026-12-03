//! Turns a product name into a URL-safe slug ("Aros dorados corazón" ->
//! "aros-dorados-corazon"). Slugs never change after creation, so links last.

use crate::catalog::search::normalize;

pub const MAX_SLUG: usize = 60;

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for c in normalize(name).chars() {
        if c.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(c);
        } else {
            pending_dash = true;
        }
    }
    out.truncate(MAX_SLUG);
    let trimmed = out.trim_end_matches('-');
    if trimmed.is_empty() {
        "producto".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_accents_and_symbols() {
        assert_eq!(slugify("Aros dorados corazón"), "aros-dorados-corazon");
        assert_eq!(slugify("  Collar  «Cruz» (oro)  "), "collar-cruz-oro");
        assert_eq!(slugify("Pulsera Ñandú 2x1"), "pulsera-nandu-2x1");
    }

    #[test]
    fn never_returns_an_empty_or_dashed_slug() {
        assert_eq!(slugify("!!!"), "producto");
        assert_eq!(slugify(""), "producto");
        assert!(!slugify("a---b---").ends_with('-'));
    }

    #[test]
    fn is_limited_in_length_and_valid_for_the_importer() {
        let long = slugify(&"palabra ".repeat(30));
        assert!(long.len() <= MAX_SLUG);
        assert!(!long.ends_with('-'));
        assert!(
            long.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );
    }
}
