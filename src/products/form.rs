//! Reads and validates the product form. Everything arrives as text; this is
//! where "13,50" becomes 1350 cents, so the rest of the code never sees `f64`.

use super::model::{AdminVariant, NewProduct, ProductEdit};
use crate::web::form::FormData;

pub const NAME_MAX: usize = 80;
pub const LABEL_MAX: usize = 20;
pub const STOCK_MAX: i64 = 100_000;
pub const PRICE_MAX_CENTS: i64 = 9_999_999;
/// Size rows shown on the "new product" form.
pub const NEW_SIZE_ROWS: usize = 6;
/// Extra size rows shown when editing a product that already has sizes.
pub const EXTRA_SIZE_ROWS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormError {
    Name,
    Category,
    Price,
    Stock,
    SizeLabel,
    DuplicateSize,
}

impl FormError {
    /// Locale key of the message shown to the owner.
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "admin.products.error.name",
            Self::Category => "admin.products.error.category",
            Self::Price => "admin.products.error.price",
            Self::Stock => "admin.products.error.stock",
            Self::SizeLabel => "admin.products.error.size_label",
            Self::DuplicateSize => "admin.products.error.duplicate_size",
        }
    }
}

/// "13", "13.5", "13.50" or "13,50" -> cents. Rejects zero, negatives,
/// more than two decimals, thousands separators and anything non-numeric.
pub fn parse_price(text: &str) -> Option<i64> {
    let text = text.trim();
    let (whole, frac, has_separator) = match text.split_once(['.', ',']) {
        Some((w, f)) => (w, f, true),
        None => (text, "", false),
    };
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    // "13." (a separator with nothing after it) is a typo, not a price.
    if whole.is_empty()
        || !digits(whole)
        || !digits(frac)
        || frac.len() > 2
        || whole.len() > 7
        || (has_separator && frac.is_empty())
    {
        return None;
    }
    let cents_part: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac.parse().ok()?,
    };
    let cents = whole.parse::<i64>().ok()? * 100 + cents_part;
    (1..=PRICE_MAX_CENTS).contains(&cents).then_some(cents)
}

/// A whole number from 0 to 100 000. Empty counts as 0.
pub fn parse_stock(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0);
    }
    if !text.chars().all(|c| c.is_ascii_digit()) || text.len() > 6 {
        return None;
    }
    text.parse().ok().filter(|n| (0..=STOCK_MAX).contains(n))
}

/// Trims and collapses inner spaces ("  M   chica " -> "M chica").
fn clean_label(text: &str) -> Option<String> {
    let label = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (label.chars().count() <= LABEL_MAX && !label.chars().any(char::is_control)).then_some(label)
}

fn name_and_category(
    form: &FormData,
    categories: &[String],
) -> Result<(String, String), FormError> {
    let name = form
        .text("name")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() || name.chars().count() > NAME_MAX || name.chars().any(char::is_control) {
        return Err(FormError::Name);
    }
    let category = form.text("category");
    if !categories.iter().any(|c| c == category) {
        return Err(FormError::Category);
    }
    Ok((name, category.to_string()))
}

/// Size rows named `{prefix}label_N` / `{prefix}stock_N`. Rows with no label
/// are skipped, unless they carry a stock (the owner forgot the label).
fn size_rows(form: &FormData, prefix: &str, rows: usize) -> Result<Vec<(String, i64)>, FormError> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for i in 1..=rows {
        let label = form.text(&format!("{prefix}label_{i}"));
        let stock_text = form.text(&format!("{prefix}stock_{i}"));
        if label.is_empty() {
            if !stock_text.is_empty() && parse_stock(stock_text) != Some(0) {
                return Err(FormError::SizeLabel);
            }
            continue;
        }
        let label = clean_label(label).ok_or(FormError::SizeLabel)?;
        let stock = parse_stock(stock_text).ok_or(FormError::Stock)?;
        out.push((label, stock));
    }
    Ok(out)
}

fn has_duplicates<'a>(labels: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::HashSet::new();
    labels.map(str::to_lowercase).any(|l| !seen.insert(l))
}

pub fn parse_new(form: &FormData, categories: &[String]) -> Result<NewProduct, FormError> {
    let (name, category) = name_and_category(form, categories)?;
    let price_cents = parse_price(form.text("price")).ok_or(FormError::Price)?;
    let sizes = size_rows(form, "size_", NEW_SIZE_ROWS)?;
    let variants = if sizes.is_empty() {
        vec![(
            String::new(),
            parse_stock(form.text("stock")).ok_or(FormError::Stock)?,
        )]
    } else {
        if has_duplicates(sizes.iter().map(|(l, _)| l.as_str())) {
            return Err(FormError::DuplicateSize);
        }
        sizes
    };
    Ok(NewProduct {
        name,
        category,
        price_cents,
        variants,
    })
}

/// `categories` must include the product's current category, so an old
/// product keeps working even if its category is no longer in the list.
pub fn parse_edit(
    form: &FormData,
    categories: &[String],
    existing: &[AdminVariant],
) -> Result<ProductEdit, FormError> {
    let (name, category) = name_and_category(form, categories)?;
    let price_cents = parse_price(form.text("price")).ok_or(FormError::Price)?;

    let mut stocks = Vec::new();
    for variant in existing {
        // A missing field leaves that size untouched.
        if let Some(text) = form.get(&format!("stock_{}", variant.id)) {
            stocks.push((variant.id, parse_stock(text).ok_or(FormError::Stock)?));
        }
    }

    // A product without sizes cannot gain sizes later: it would mix a
    // "no size" variant with real ones.
    let can_add = existing.iter().any(|v| !v.label.is_empty());
    let additions = if can_add {
        size_rows(form, "new_", EXTRA_SIZE_ROWS)?
    } else {
        Vec::new()
    };
    let all_labels = existing
        .iter()
        .map(|v| v.label.as_str())
        .chain(additions.iter().map(|(l, _)| l.as_str()));
    if has_duplicates(all_labels) {
        return Err(FormError::DuplicateSize);
    }
    Ok(ProductEdit {
        name,
        category,
        price_cents,
        stocks,
        additions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cats() -> Vec<String> {
        vec!["rings".into(), "earrings".into()]
    }

    #[test]
    fn prices_become_integer_cents() {
        for (text, cents) in [
            ("13", 1300),
            ("13.5", 1350),
            ("13.50", 1350),
            (" 13,50 ", 1350),
            ("0.05", 5),
            ("99999.99", 9_999_999),
        ] {
            assert_eq!(parse_price(text), Some(cents), "{text}");
        }
    }

    #[test]
    fn bad_prices_are_rejected() {
        for text in [
            "", "0", "0.00", "-5", "abc", "13.505", "1,300.00", "1 300", "13.", ".5", "1e3",
            "100000", "13..5", "S/ 13",
        ] {
            assert_eq!(parse_price(text), None, "{text:?}");
        }
    }

    #[test]
    fn stock_is_a_small_whole_number() {
        assert_eq!(parse_stock("12"), Some(12));
        assert_eq!(parse_stock(""), Some(0));
        assert_eq!(parse_stock("100000"), Some(100_000));
        for text in ["100001", "-1", "1.5", "abc", "1 2", "9999999"] {
            assert_eq!(parse_stock(text), None, "{text:?}");
        }
    }

    fn form(pairs: &[(&str, &str)]) -> FormData {
        FormData::parse(crate::web::form::tests_support::encode(pairs).as_bytes())
    }

    #[test]
    fn new_product_without_sizes_uses_the_single_stock() {
        let f = form(&[
            ("name", "  Anillo   flor "),
            ("category", "rings"),
            ("price", "16"),
            ("stock", "7"),
        ]);
        let p = parse_new(&f, &cats()).unwrap();
        assert_eq!(p.name, "Anillo flor");
        assert_eq!(p.price_cents, 1600);
        assert_eq!(p.variants, vec![(String::new(), 7)]);
    }

    #[test]
    fn new_product_with_sizes_ignores_the_single_stock() {
        let f = form(&[
            ("name", "Anillo"),
            ("category", "rings"),
            ("price", "16"),
            ("stock", "99"),
            ("size_label_1", "8"),
            ("size_stock_1", "3"),
            ("size_label_2", " 9 "),
            ("size_stock_2", "4"),
            ("size_label_3", ""),
            ("size_stock_3", ""),
        ]);
        let p = parse_new(&f, &cats()).unwrap();
        assert_eq!(p.variants, vec![("8".to_string(), 3), ("9".to_string(), 4)]);
    }

    #[test]
    fn new_product_errors() {
        let base = [
            ("name", "Anillo"),
            ("category", "rings"),
            ("price", "16"),
            ("stock", "1"),
        ];
        let with = |k: &str, v: &str| {
            let mut pairs: Vec<(&str, &str)> =
                base.iter().filter(|(key, _)| *key != k).copied().collect();
            pairs.push((k, v));
            parse_new(&form(&pairs), &cats()).unwrap_err()
        };
        let too_long = "x".repeat(81);
        assert_eq!(with("name", "   "), FormError::Name);
        assert_eq!(with("name", &too_long), FormError::Name);
        assert_eq!(with("category", "hats"), FormError::Category);
        assert_eq!(with("price", "gratis"), FormError::Price);
        assert_eq!(with("stock", "-3"), FormError::Stock);

        let dup = form(&[
            ("name", "A"),
            ("category", "rings"),
            ("price", "1"),
            ("size_label_1", "M"),
            ("size_stock_1", "1"),
            ("size_label_2", "m"),
            ("size_stock_2", "1"),
        ]);
        assert_eq!(
            parse_new(&dup, &cats()).unwrap_err(),
            FormError::DuplicateSize
        );

        let no_label = form(&[
            ("name", "A"),
            ("category", "rings"),
            ("price", "1"),
            ("size_stock_1", "4"),
        ]);
        assert_eq!(
            parse_new(&no_label, &cats()).unwrap_err(),
            FormError::SizeLabel
        );
    }

    fn variants() -> Vec<AdminVariant> {
        vec![
            AdminVariant {
                id: 10,
                label: "8".into(),
                stock: 3,
            },
            AdminVariant {
                id: 11,
                label: "9".into(),
                stock: 0,
            },
        ]
    }

    #[test]
    fn edit_updates_stock_and_adds_sizes() {
        let f = form(&[
            ("name", "Anillo"),
            ("category", "rings"),
            ("price", "17,5"),
            ("stock_10", "5"),
            ("stock_11", "2"),
            ("new_label_1", "10"),
            ("new_stock_1", "6"),
        ]);
        let e = parse_edit(&f, &cats(), &variants()).unwrap();
        assert_eq!(e.price_cents, 1750);
        assert_eq!(e.stocks, vec![(10, 5), (11, 2)]);
        assert_eq!(e.additions, vec![("10".to_string(), 6)]);
    }

    #[test]
    fn edit_rejects_a_size_that_already_exists() {
        let f = form(&[
            ("name", "A"),
            ("category", "rings"),
            ("price", "1"),
            ("new_label_1", "8"),
            ("new_stock_1", "1"),
        ]);
        assert_eq!(
            parse_edit(&f, &cats(), &variants()).unwrap_err(),
            FormError::DuplicateSize
        );
    }

    #[test]
    fn a_product_without_sizes_cannot_gain_sizes() {
        let single = vec![AdminVariant {
            id: 1,
            label: String::new(),
            stock: 4,
        }];
        let f = form(&[
            ("name", "A"),
            ("category", "rings"),
            ("price", "1"),
            ("stock_1", "9"),
            ("new_label_1", "M"),
            ("new_stock_1", "1"),
        ]);
        let e = parse_edit(&f, &cats(), &single).unwrap();
        assert_eq!(e.stocks, vec![(1, 9)]);
        assert!(e.additions.is_empty());
    }

    #[test]
    fn edit_ignores_stock_fields_of_other_products() {
        // Only ids that belong to this product are read.
        let f = form(&[
            ("name", "A"),
            ("category", "rings"),
            ("price", "1"),
            ("stock_99", "5"),
        ]);
        assert!(
            parse_edit(&f, &cats(), &variants())
                .unwrap()
                .stocks
                .is_empty()
        );
    }
}
