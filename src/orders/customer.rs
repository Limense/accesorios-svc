//! Checks the contact details typed on the checkout form.

pub const NAME_MIN: usize = 2;
pub const NAME_MAX: usize = 60;
pub const NOTE_MAX: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Customer {
    pub name: String,
    /// Digits only, as typed (no country code is added here).
    pub phone: String,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomerError {
    Name,
    Phone,
}

impl CustomerError {
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "checkout.error.name",
            Self::Phone => "checkout.error.phone",
        }
    }
}

pub fn parse(name: &str, phone: &str, note: &str) -> Result<Customer, CustomerError> {
    let name = clean(name);
    let n = name.chars().count();
    if !(NAME_MIN..=NAME_MAX).contains(&n) {
        return Err(CustomerError::Name);
    }
    let phone = digits(phone).ok_or(CustomerError::Phone)?;
    if !(8..=15).contains(&phone.len()) {
        return Err(CustomerError::Phone);
    }
    let note: String = clean(note).chars().take(NOTE_MAX).collect();
    Ok(Customer { name, phone, note })
}

/// Collapses whitespace and drops control characters (keeps accents and emoji).
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// "+51 987-654-321" → "51987654321". Letters make the number invalid.
fn digits(s: &str) -> Option<String> {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '0'..='9' => out.push(c),
            ' ' | '-' | '+' | '(' | ')' | '.' => {}
            _ => return None,
        }
    }
    Some(out)
}

/// Number to use in a `wa.me` link. A 9-digit local number gets the shop's
/// country code (the shop number is "country code + 9 digits" in Peru).
pub fn whatsapp_number(customer_digits: &str, shop_whatsapp: &str) -> String {
    if customer_digits.len() == 9 && shop_whatsapp.len() > 9 {
        let prefix = &shop_whatsapp[..shop_whatsapp.len() - 9];
        return format!("{prefix}{customer_digits}");
    }
    customer_digits.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_normal_contact() {
        let c = parse(
            "  Lucía   Pérez ",
            "+51 987-654-321",
            "Talla 8,\n para regalo",
        )
        .unwrap();
        assert_eq!(c.name, "Lucía Pérez");
        assert_eq!(c.phone, "51987654321");
        assert_eq!(c.note, "Talla 8, para regalo");
    }

    #[test]
    fn rejects_bad_names_and_phones() {
        assert_eq!(parse("", "987654321", ""), Err(CustomerError::Name));
        assert_eq!(parse("A", "987654321", ""), Err(CustomerError::Name));
        assert_eq!(
            parse(&"x".repeat(61), "987654321", ""),
            Err(CustomerError::Name)
        );
        assert_eq!(parse("Ana", "98765", ""), Err(CustomerError::Phone));
        assert_eq!(
            parse("Ana", "98765432123456789", ""),
            Err(CustomerError::Phone)
        );
        assert_eq!(parse("Ana", "98765abc1", ""), Err(CustomerError::Phone));
        assert_eq!(parse("Ana", "", ""), Err(CustomerError::Phone));
    }

    #[test]
    fn the_note_is_cut_and_cleaned() {
        let c = parse("Ana", "987654321", &"ñ".repeat(500)).unwrap();
        assert_eq!(c.note.chars().count(), NOTE_MAX);
        let c = parse("Ana", "987654321", "a\u{0}b\u{7}c").unwrap();
        assert_eq!(c.note, "a b c");
    }

    #[test]
    fn local_numbers_get_the_shop_country_code() {
        assert_eq!(whatsapp_number("987654321", "51900000000"), "51987654321");
        assert_eq!(whatsapp_number("51987654321", "51900000000"), "51987654321");
        assert_eq!(whatsapp_number("987654321", "900000000"), "987654321");
    }
}
