//! The cart lives in the shopper's browser as `variant_id.quantity` pairs
//! ("12.1,15.2"). The server never trusts it beyond those two numbers: names,
//! prices and totals are always read from the database.

pub const MAX_LINES: usize = 30;
pub const MAX_QTY: i64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CartItem {
    pub variant_id: i64,
    pub qty: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CartError {
    Empty,
    Invalid,
    TooMany,
}

/// Parses `"12.1,15.2"`. Repeated variants are merged; quantities are
/// clamped to `MAX_QTY`; anything malformed rejects the whole cart.
pub fn parse(raw: &str) -> Result<Vec<CartItem>, CartError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(CartError::Empty);
    }
    if raw.len() > 600 {
        return Err(CartError::TooMany);
    }
    let mut items: Vec<CartItem> = Vec::new();
    for part in raw.split(',') {
        let (id, qty) = part.split_once('.').ok_or(CartError::Invalid)?;
        let variant_id: i64 = id.parse().map_err(|_| CartError::Invalid)?;
        let qty: i64 = qty.parse().map_err(|_| CartError::Invalid)?;
        if variant_id <= 0 || qty <= 0 {
            return Err(CartError::Invalid);
        }
        match items.iter_mut().find(|i| i.variant_id == variant_id) {
            Some(existing) => existing.qty = (existing.qty + qty).min(MAX_QTY),
            None => items.push(CartItem {
                variant_id,
                qty: qty.min(MAX_QTY),
            }),
        }
        if items.len() > MAX_LINES {
            return Err(CartError::TooMany);
        }
    }
    Ok(items)
}

/// Back to the wire format (used to render links and hidden fields).
pub fn encode(items: &[CartItem]) -> String {
    items
        .iter()
        .map(|i| format!("{}.{}", i.variant_id, i.qty))
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pairs_and_merges_repeats() {
        let items = parse("12.1,15.2,12.3").unwrap();
        assert_eq!(
            items,
            vec![
                CartItem {
                    variant_id: 12,
                    qty: 4
                },
                CartItem {
                    variant_id: 15,
                    qty: 2
                }
            ]
        );
        assert_eq!(encode(&items), "12.4,15.2");
    }

    #[test]
    fn quantities_are_clamped() {
        assert_eq!(parse("1.999").unwrap()[0].qty, MAX_QTY);
        assert_eq!(parse("1.15,1.15").unwrap()[0].qty, MAX_QTY);
    }

    #[test]
    fn malformed_carts_are_rejected() {
        assert_eq!(parse(""), Err(CartError::Empty));
        assert_eq!(parse("   "), Err(CartError::Empty));
        for bad in [
            "12",
            "12.",
            ".1",
            "a.1",
            "12.b",
            "0.1",
            "-3.1",
            "12.0",
            "12.-1",
            "12.1,",
            "12.1;15.2",
            "12.1.1",
            "1.1e3",
        ] {
            assert_eq!(parse(bad), Err(CartError::Invalid), "{bad}");
        }
    }

    #[test]
    fn too_many_lines_are_rejected() {
        let many = (1..=31)
            .map(|i| format!("{i}.1"))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(parse(&many), Err(CartError::TooMany));
        let ok = (1..=30)
            .map(|i| format!("{i}.1"))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(parse(&ok).unwrap().len(), 30);
        assert_eq!(parse(&"1.1,".repeat(200)), Err(CartError::TooMany));
    }
}
