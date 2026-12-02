//! Plain data shared by the admin repository, forms and views.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminVariant {
    pub id: i64,
    /// Empty for a product without sizes.
    pub label: String,
    pub stock: i64,
}

#[derive(Debug, Clone)]
pub struct AdminProduct {
    pub id: i64,
    pub slug: String,
    pub category: String,
    pub name: String,
    pub price_cents: i64,
    pub photo: Option<String>,
    pub active: bool,
    pub variants: Vec<AdminVariant>,
}

impl AdminProduct {
    /// A product with no sizes has exactly one variant with an empty label.
    pub fn has_sizes(&self) -> bool {
        self.variants.iter().any(|v| !v.label.is_empty())
    }
}

/// One line of the admin product list.
#[derive(Debug, Clone)]
pub struct AdminRow {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub price_cents: i64,
    pub photo: Option<String>,
    pub active: bool,
    pub total_stock: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProduct {
    pub name: String,
    pub category: String,
    pub price_cents: i64,
    /// `(label, stock)`; a single `("", n)` when the product has no sizes.
    pub variants: Vec<(String, i64)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductEdit {
    pub name: String,
    pub category: String,
    pub price_cents: i64,
    /// `(variant_id, new_stock)` for sizes that already exist.
    pub stocks: Vec<(i64, i64)>,
    /// `(label, stock)` for sizes added now.
    pub additions: Vec<(String, i64)>,
}
