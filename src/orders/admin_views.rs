//! Admin screens for orders: list and detail.

use maud::{Markup, html};

use super::customer::whatsapp_number;
use super::model::{Order, OrderFilter, OrderRow, OrderStatus};
use crate::auth::extract::AdminUser;
use crate::time::local_minute;
use crate::web::admin_layout::admin_shell;
use crate::web::layout::View;

/// Message shown on top of the detail page.
#[derive(Debug, Clone)]
pub enum Notice {
    Confirmed,
    Paid,
    AlreadyPaid,
    Delivered,
    Cancelled,
    CancelledStockReturned,
    /// Cancelled, stock returned, and a Yape payment that must be refunded.
    CancelledPaid,
    /// Already in another state: `status` is what it is now.
    NotPending(OrderStatus),
    NotPayable(OrderStatus),
    OutOfStock {
        name: String,
        label: String,
        wanted: i64,
        available: i64,
    },
}

fn status_pill(v: &View<'_>, status: OrderStatus) -> Markup {
    html! { span class={"pill pill-" (status.as_str())} { (v.t(status.key())) } }
}

fn pay_pill(v: &View<'_>, status: OrderStatus, paid: bool) -> Markup {
    html! {
        @if matches!(status, OrderStatus::Confirmed | OrderStatus::Delivered) {
            @if paid {
                span class="pill pill-confirmed" { (v.t("orders.paid")) }
            } @else {
                span class="pill pill-pending" { (v.t("orders.unpaid")) }
            }
        }
    }
}

fn when(v: &View<'_>, utc: &str) -> String {
    local_minute(utc, &v.cfg.store.timezone)
}

pub fn order_list(
    v: &View<'_>,
    user: &AdminUser,
    rows: &[OrderRow],
    filter: OrderFilter,
) -> Markup {
    let pending = rows
        .iter()
        .filter(|r| r.status == OrderStatus::Pending)
        .count();
    let body = html! {
        div class="admin-head" {
            h1 class="page-title" { (v.t("orders.title")) }
            @if pending > 0 && filter == OrderFilter::All {
                span class="pill pill-pending" { (v.tf("orders.pending_count", &[("count", &pending.to_string())])) }
            }
        }
        nav class="filters" aria-label=(v.t("orders.filter.label")) {
            @for f in OrderFilter::ALL {
                a href={"/admin/pedidos?f=" (f.param())} aria-current=[(f == filter).then_some("page")] {
                    (v.t(f.key()))
                }
            }
        }
        @if rows.is_empty() {
            p class="empty" { (v.t(if filter == OrderFilter::All { "orders.empty" } else { "orders.empty_filter" })) }
        } @else {
            ul class="admin-list" {
                @for row in rows {
                    li class="order-row" {
                        div class="order-row-main" {
                            a class="order-code" href={"/admin/pedidos/" (row.id)} { (row.code) }
                            p class="admin-row-meta" {
                                (row.customer_name) " · "
                                (v.tf("orders.item_count", &[("count", &row.item_count.to_string())])) " · "
                                (when(v, &row.created_at))
                            }
                        }
                        (status_pill(v, row.status))
                        (pay_pill(v, row.status, row.paid))
                        strong { (v.money(row.total_cents)) }
                    }
                }
            }
        }
    };
    admin_shell(v, v.t("orders.title"), Some(user), body)
}

fn action(user: &AdminUser, order: &Order, path: &str, label: &str, class: &str) -> Markup {
    html! {
        form method="post" action={"/admin/pedidos/" (order.id) "/" (path)} {
            input type="hidden" name="csrf" value=(user.csrf);
            button class=(class) type="submit" { (label) }
        }
    }
}

fn notice_box(v: &View<'_>, notice: &Notice) -> Markup {
    html! {
        @match notice {
            Notice::Confirmed => p class="alert alert-ok" role="status" { (v.t("orders.confirmed_ok")) },
            Notice::Paid => p class="alert alert-ok" role="status" { (v.t("orders.paid_ok")) },
            Notice::AlreadyPaid => p class="alert" role="status" { (v.t("orders.already_paid")) },
            Notice::Delivered => p class="alert alert-ok" role="status" { (v.t("orders.delivered_ok")) },
            Notice::Cancelled => p class="alert alert-ok" role="status" { (v.t("orders.cancelled_ok")) },
            Notice::CancelledStockReturned => p class="alert alert-ok" role="status" { (v.t("orders.cancelled_stock_ok")) },
            Notice::CancelledPaid => p class="alert alert-error" role="alert" { (v.t("orders.cancelled_paid")) },
            Notice::NotPending(status) => p class="alert" role="status" {
                (v.tf("orders.not_pending", &[("status", &v.t(status.key()).to_lowercase())]))
            },
            Notice::NotPayable(status) => p class="alert alert-error" role="alert" {
                (v.tf("orders.not_payable", &[("status", &v.t(status.key()).to_lowercase())]))
            },
            Notice::OutOfStock { name, label, wanted, available } => p class="alert alert-error" role="alert" {
                (v.tf("orders.out_of_stock", &[
                    ("name", name),
                    ("label", label),
                    ("wanted", &wanted.to_string()),
                    ("available", &available.to_string()),
                ]))
            },
        }
    }
}

pub fn order_detail(
    v: &View<'_>,
    user: &AdminUser,
    order: &Order,
    notice: Option<&Notice>,
) -> Markup {
    let contact = format!(
        "https://wa.me/{}",
        whatsapp_number(&order.customer_phone, &v.cfg.store.whatsapp)
    );
    let can_pay = matches!(
        order.status,
        OrderStatus::Confirmed | OrderStatus::Delivered
    ) && order.payment.is_none();
    let body = html! {
        p { a class="btn-link" href="/admin/pedidos" { "‹ " (v.t("orders.back")) } }
        @if let Some(notice) = notice { (notice_box(v, notice)) }
        div class="admin-head" {
            h1 class="page-title" { (v.t("orders.code")) " " span class="order-code" { (order.code) } }
            div class="pills" {
                (status_pill(v, order.status))
                (pay_pill(v, order.status, order.payment.is_some()))
            }
        }
        div class="panel" {
            dl class="order-facts" {
                dt { (v.t("orders.customer")) } dd { (order.customer_name) }
                dt { (v.t("orders.phone")) }
                dd { a href=(contact) rel="noopener" { (order.customer_phone) } }
                @if !order.note.is_empty() {
                    dt { (v.t("orders.note")) } dd { (order.note) }
                }
                dt { (v.t("orders.date")) } dd { (when(v, &order.created_at)) }
                @if let Some(at) = &order.confirmed_at { dt { (v.t("orders.confirmed_at")) } dd { (when(v, at)) } }
                @if let Some(at) = &order.delivered_at { dt { (v.t("orders.delivered_at")) } dd { (when(v, at)) } }
                @if let Some(at) = &order.cancelled_at { dt { (v.t("orders.cancelled_at")) } dd { (when(v, at)) } }
            }
            p { a class="btn btn-ghost btn-sm" href=(contact) rel="noopener" { (v.t("orders.contact")) } }
        }
        div class="panel" {
            h2 class="panel-title" { (v.t("orders.items")) }
            ul class="cart-list" {
                @for l in &order.lines {
                    li class="placed-line" {
                        span {
                            (l.quantity) " × " (l.name)
                            @if !l.label.is_empty() { " (" (l.label) ")" }
                            " " span class="hint" { (v.money(l.unit_price_cents)) }
                        }
                        strong { (v.money(l.subtotal_cents())) }
                    }
                }
            }
            p class="cart-total" { span { (v.t("orders.total")) } strong { (v.money(order.total_cents)) } }
        }
        @if let Some(p) = &order.payment {
            div class="panel" {
                h2 class="panel-title" { (v.t("orders.payment")) }
                p {
                    (v.tf("orders.paid_detail", &[
                        ("amount", &v.money(p.amount_cents)),
                        ("when", &when(v, &p.paid_at)),
                        ("who", &p.recorded_by),
                    ]))
                }
            }
        }
        div class="order-actions" {
            @match order.status {
                OrderStatus::Pending => {
                    (action(user, order, "confirmar", v.t("orders.confirm"), "btn"))
                    (action(user, order, "anular", v.t("orders.cancel"), "btn btn-ghost"))
                }
                OrderStatus::Confirmed => {
                    (action(user, order, "entregar", v.t("orders.deliver"), "btn"))
                    @if can_pay { (action(user, order, "pagado", v.t("orders.mark_paid"), "btn btn-ghost")) }
                    (action(user, order, "anular", v.t("orders.cancel"), "btn btn-ghost"))
                }
                OrderStatus::Delivered => {
                    @if can_pay { (action(user, order, "pagado", v.t("orders.mark_paid"), "btn")) }
                }
                OrderStatus::Cancelled => {}
            }
        }
        @if order.status == OrderStatus::Confirmed {
            p class="hint" { (v.t("orders.cancel_returns_stock")) }
        }
    };
    admin_shell(v, &order.code, Some(user), body)
}
