//! Argon2id hashing and the rules a new password/username must meet.

use std::sync::LazyLock;

use argon2::password_hash::phc::PasswordHash;
use argon2::{Argon2, PasswordHasher, PasswordVerifier};

pub const MIN_PASSWORD_CHARS: usize = 10;
pub const MAX_PASSWORD_CHARS: usize = 128;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RuleError {
    #[error("username must be 3-32 characters: lowercase letters, digits, '.', '_' or '-'")]
    Username,
    #[error("password must have between {MIN_PASSWORD_CHARS} and {MAX_PASSWORD_CHARS} characters")]
    PasswordLength,
    #[error("password must not be the same as the username")]
    PasswordIsUsername,
}

/// Lowercases and validates a username. Returns the form stored in the database.
pub fn normalize_username(raw: &str) -> Result<String, RuleError> {
    let name = raw.trim().to_lowercase();
    let ok_len = (3..=32).contains(&name.chars().count());
    let ok_chars = name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
    if ok_len && ok_chars {
        Ok(name)
    } else {
        Err(RuleError::Username)
    }
}

pub fn check_new_password(username: &str, password: &str) -> Result<(), RuleError> {
    let len = password.chars().count();
    if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&len) {
        return Err(RuleError::PasswordLength);
    }
    if password.eq_ignore_ascii_case(username) {
        return Err(RuleError::PasswordIsUsername);
    }
    Ok(())
}

/// Argon2id with the crate defaults (19 MiB, 2 passes, 1 lane: the OWASP
/// minimum). Hashing is slow on purpose, so call it from `spawn_blocking`.
pub fn hash(password: &str) -> Result<String, argon2::password_hash::Error> {
    Ok(Argon2::default()
        .hash_password(password.as_bytes())?
        .to_string())
}

/// True when `password` matches the stored PHC string. A malformed stored
/// hash counts as "no match" rather than an error.
pub fn verify(password: &str, stored: &str) -> bool {
    match PasswordHash::new(stored) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// A hash nobody knows the password of. Logging in with an unknown username
/// still verifies against it, so "wrong user" and "wrong password" take the
/// same time and cannot be told apart.
static DUMMY_HASH: LazyLock<String> =
    LazyLock::new(|| hash("not-a-real-password").expect("argon2 can hash a constant"));

pub fn verify_against_dummy(password: &str) {
    let _ = verify(password, &DUMMY_HASH);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_then_verify() {
        let h = hash("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify("correct horse battery", &h));
        assert!(!verify("wrong horse battery", &h));
    }

    #[test]
    fn same_password_gets_different_hashes() {
        assert_ne!(
            hash("same password 1").unwrap(),
            hash("same password 1").unwrap()
        );
    }

    #[test]
    fn garbage_stored_hash_never_matches() {
        assert!(!verify("anything", "not a hash"));
        assert!(!verify("anything", ""));
    }

    #[test]
    fn username_rules() {
        assert_eq!(normalize_username("  Carla.Admin ").unwrap(), "carla.admin");
        assert!(normalize_username("ab").is_err());
        assert!(normalize_username("con espacio").is_err());
        assert!(normalize_username("ñandú").is_err());
        assert!(normalize_username(&"a".repeat(33)).is_err());
    }

    #[test]
    fn password_rules() {
        assert_eq!(
            check_new_password("carla", "short"),
            Err(RuleError::PasswordLength)
        );
        // Same as the username (ignoring case) and long enough to pass the length rule.
        assert_eq!(
            check_new_password("carla.admin", "Carla.Admin"),
            Err(RuleError::PasswordIsUsername)
        );
        assert!(check_new_password("carla", "a-long-enough-pass").is_ok());
        assert_eq!(
            check_new_password("carla", &"x".repeat(129)),
            Err(RuleError::PasswordLength)
        );
    }
}
