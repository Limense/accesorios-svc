use super::cart::CartItem;
use super::customer::Customer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    Pending,
    Confirmed,
    Delivered,
    Cancelled,
}

impl OrderStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Confirmed => "confirmed",
            Self::Delivered => "delivered",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "pending" => Self::Pending,
            "confirmed" => Self::Confirmed,
            "delivered" => Self::Delivered,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }

    /// Locale key for the visible name.
    pub fn key(self) -> &'static str {
        match self {
            Self::Pending => "orders.status.pending",
            Self::Confirmed => "orders.status.confirmed",
            Self::Delivered => "orders.status.delivered",
            Self::Cancelled => "orders.status.cancelled",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewOrder {
    pub customer: Customer,
    pub items: Vec<CartItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub id: i64,
    pub code: String,
    pub total_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLine {
    pub variant_id: i64,
    pub name: String,
    pub label: String,
    pub unit_price_cents: i64,
    pub quantity: i64,
}

impl OrderLine {
    pub fn subtotal_cents(&self) -> i64 {
        self.unit_price_cents * self.quantity
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub id: i64,
    pub code: String,
    pub status: OrderStatus,
    pub customer_name: String,
    pub customer_phone: String,
    pub note: String,
    pub total_cents: i64,
    pub created_at: String,
    pub lines: Vec<OrderLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderRow {
    pub id: i64,
    pub code: String,
    pub status: OrderStatus,
    pub customer_name: String,
    pub total_cents: i64,
    pub created_at: String,
    pub item_count: i64,
}

/// One cart line as shown on `/carrito`: current data from the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartLine {
    pub variant_id: i64,
    pub name: String,
    pub label: String,
    pub photo: Option<String>,
    pub unit_price_cents: i64,
    pub qty: i64,
    pub stock: i64,
}

impl CartLine {
    pub fn subtotal_cents(&self) -> i64 {
        self.unit_price_cents * self.qty
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OrderError {
    /// A variant in the cart does not exist or its product is hidden.
    #[error("an item in the cart is not available")]
    Unavailable,
    #[error("the order total is too large")]
    Overflow,
    #[error("database error: {0}")]
    Db(#[from] tokio_rusqlite::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmOutcome {
    Confirmed,
    /// Already confirmed, delivered or cancelled: nothing was changed.
    NotPending(OrderStatus),
    OutOfStock {
        name: String,
        label: String,
        wanted: i64,
        available: i64,
    },
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelOutcome {
    Cancelled,
    /// Only pending orders can be cancelled in this phase.
    NotPending(OrderStatus),
    NotFound,
}
