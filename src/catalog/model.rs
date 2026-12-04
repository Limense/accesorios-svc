//! Plain data types for the public catalog.

/// At or below this many units in total, a product shows "last units".
pub const LOW_STOCK_THRESHOLD: i64 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductSummary {
    pub id: i64,
    pub slug: String,
    pub category: String,
    pub name: String,
    pub price_cents: i64,
    pub photo: Option<String>,
    /// Sum of the stock of all variants.
    pub total_stock: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    InStock,
    Low,
    SoldOut,
}

impl ProductSummary {
    pub fn availability(&self) -> Availability {
        match self.total_stock {
            s if s <= 0 => Availability::SoldOut,
            s if s <= LOW_STOCK_THRESHOLD => Availability::Low,
            _ => Availability::InStock,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub id: i64,
    /// `None` for products without sizes (stored as an empty label).
    pub label: Option<String>,
    pub stock: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductDetail {
    pub summary: ProductSummary,
    pub variants: Vec<Variant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryCount {
    pub key: String,
    pub count: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(stock: i64) -> ProductSummary {
        ProductSummary {
            id: 1,
            slug: "x".into(),
            category: "rings".into(),
            name: "X".into(),
            price_cents: 100,
            photo: None,
            total_stock: stock,
        }
    }

    #[test]
    fn availability_thresholds() {
        assert_eq!(product(0).availability(), Availability::SoldOut);
        assert_eq!(product(1).availability(), Availability::Low);
        assert_eq!(product(3).availability(), Availability::Low);
        assert_eq!(product(4).availability(), Availability::InStock);
    }
}
