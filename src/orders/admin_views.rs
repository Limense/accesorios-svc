//! Admin screens for orders: list and detail.

use maud::{Markup, html};

use super::customer::whatsapp_number;
use super::model::{Order, OrderRow, OrderStatus};
use crate::auth::extract::AdminUser;
use crate::web::admin_layout::admin_shell;
use crate::web::layout::View;

/// Message shown on top of the detail page.
#[derive(Debug, Clone)]
pub enum Notice {
    Confirmed,
    Cancelled,
    /// Already handled: `status` is what it is now.
    NotPending(OrderStatus),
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

/// `2026-12-04 02:31:07` → `2026-12-04 02:31` (stored in UTC).
fn short_date(raw: &str) -> &str {
    raw.get(..16).unwrap_or(raw)
}

pub fn order_list(v: &View<'_>, user: &AdminUser, rows: &[OrderRow]) -> Markup {
    let pending = rows
        .iter()
        .filter(|r| r.status == OrderStatus::Pending)
        .count();
    let body = html! {
        div class="admin-head" {
            h1 class="page-title" { (v.t("orders.title")) }
            @if pending > 0 {
                span class="pill pill-pending" { (v.tf("orders.pending_count", &[("count", &pending.to_string())])) }
            }
        }
        @if rows.is_empty() {
            p class="empty" { (v.t("orders.empty")) }
        } @else {
            ul class="admin-list" {
                @for row in rows {
                    li class="order-row" {
                        div class="order-row-main" {
                            a class="order-code" href={"/admin/pedidos/" (row.id)} { (row.code) }
                            p class="admin-row-meta" {
                                (row.customer_name) " · "
                                (v.tf("orders.item_count", &[("count", &row.item_count.to_string())])) " · "
                                (short_date(&row.created_at))
                            }
                        }
                        (status_pill(v, row.status))
                        strong { (v.money(row.total_cents)) }
                    }
                }
            }
        }
    };
    admin_shell(v, v.t("orders.title"), Some(user), body)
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
    let pending = order.status == OrderStatus::Pending;
    let body = html! {
        p { a class="btn-link" href="/admin/pedidos" { "‹ " (v.t("orders.back")) } }
        @match notice {
            Some(Notice::Confirmed) => p class="alert alert-ok" role="status" { (v.t("orders.confirmed_ok")) },
            Some(Notice::Cancelled) => p class="alert alert-ok" role="status" { (v.t("orders.cancelled_ok")) },
            Some(Notice::NotPending(status)) => p class="alert" role="status" {
                (v.tf("orders.not_pending", &[("status", &v.t(status.key()).to_lowercase())]))
            },
            Some(Notice::OutOfStock { name, label, wanted, available }) => p class="alert alert-error" role="alert" {
                (v.tf("orders.out_of_stock", &[
                    ("name", name),
                    ("label", label),
                    ("wanted", &wanted.to_string()),
                    ("available", &available.to_string()),
                ]))
            },
            None => {},
        }
        div class="admin-head" {
            h1 class="page-title" { (v.t("orders.code")) " " span class="order-code" { (order.code) } }
            (status_pill(v, order.status))
        }
        div class="panel" {
            dl class="order-facts" {
                dt { (v.t("orders.customer")) } dd { (order.customer_name) }
                dt { (v.t("orders.phone")) }
                dd { a href=(contact) rel="noopener" { (order.customer_phone) } }
                dt { (v.t("orders.date")) } dd { (short_date(&order.created_at)) }
                @if !order.note.is_empty() {
                    dt { (v.t("orders.note")) } dd { (order.note) }
                }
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
        @if pending {
            div class="order-actions" {
                form method="post" action={"/admin/pedidos/" (order.id) "/confirmar"} {
                    input type="hidden" name="csrf" value=(user.csrf);
                    button class="btn" type="submit" { (v.t("orders.confirm")) }
                }
                form method="post" action={"/admin/pedidos/" (order.id) "/anular"} {
                    input type="hidden" name="csrf" value=(user.csrf);
                    button class="btn btn-ghost" type="submit" { (v.t("orders.cancel")) }
                }
            }
        } @else if order.status == OrderStatus::Confirmed {
            p class="hint" { (v.t("orders.cancel_later")) }
        }
    };
    admin_shell(v, &order.code, Some(user), body)
}
