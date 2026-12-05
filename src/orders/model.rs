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

/// A Yape payment marked by the owner. One per order, always for the full total.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    pub amount_cents: i64,
    pub paid_at: String,
    pub recorded_by: String,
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
    pub confirmed_at: Option<String>,
    pub delivered_at: Option<String>,
    pub cancelled_at: Option<String>,
    pub payment: Option<Payment>,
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
    pub paid: bool,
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
    /// `stock_returned`: the order was confirmed, so its stock went back.
    /// `was_paid`: a Yape payment exists and has to be refunded by hand.
    Cancelled {
        stock_returned: bool,
        was_paid: bool,
    },
    /// Already delivered or already cancelled: nothing was changed.
    NotCancellable(OrderStatus),
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PayOutcome {
    Paid,
    /// A double click or a repeated request: nothing was recorded twice.
    AlreadyPaid,
    /// Only confirmed or delivered orders can be paid.
    NotPayable(OrderStatus),
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliverOutcome {
    Delivered,
    NotConfirmed(OrderStatus),
    NotFound,
}

/// Which orders the admin list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrderFilter {
    #[default]
    All,
    Pending,
    Confirmed,
    /// Confirmed or delivered, but not paid yet.
    Unpaid,
    Delivered,
    Cancelled,
}

impl OrderFilter {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Pending,
        Self::Confirmed,
        Self::Unpaid,
        Self::Delivered,
        Self::Cancelled,
    ];

    /// Value used in the URL (`?f=unpaid`).
    pub fn param(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Pending => "pending",
            Self::Confirmed => "confirmed",
            Self::Unpaid => "unpaid",
            Self::Delivered => "delivered",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(raw: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.param() == raw)
            .unwrap_or_default()
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::All => "orders.filter.all",
            Self::Pending => "orders.filter.pending",
            Self::Confirmed => "orders.filter.confirmed",
            Self::Unpaid => "orders.filter.unpaid",
            Self::Delivered => "orders.filter.delivered",
            Self::Cancelled => "orders.filter.cancelled",
        }
    }

    /// Fixed SQL condition (never built from user input).
    pub fn condition(self) -> &'static str {
        match self {
            Self::All => "1 = 1",
            Self::Pending => "o.status = 'pending'",
            Self::Confirmed => "o.status = 'confirmed'",
            Self::Unpaid => "o.status IN ('confirmed', 'delivered') AND p.id IS NULL",
            Self::Delivered => "o.status = 'delivered'",
            Self::Cancelled => "o.status = 'cancelled'",
        }
    }
}
