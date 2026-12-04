//! Public pages: cart, checkout form and the "order placed" page.

use maud::{Markup, html};

use super::cart::{self, CartItem};
use super::customer::{NAME_MAX, NOTE_MAX};
use super::model::{CartLine, Order};
use crate::catalog::model::CategoryCount;
use crate::catalog::views::category_links;
use crate::products::photos::thumb_name;
use crate::web::layout::{View, layout};

/// What the checkout form shows back after a mistake.
#[derive(Default)]
pub struct CheckoutForm {
    pub name: String,
    pub phone: String,
    pub note: String,
    pub items: String,
    pub error: Option<String>,
}

pub fn cart_page(
    v: &View<'_>,
    categories: &[CategoryCount],
    form: &CheckoutForm,
    lines: &[CartLine],
) -> Markup {
    let links = category_links(v, categories);
    let body = html! {
        div class="wrap cart-page" {
            h1 class="page-title" { (v.t("cart.title")) }
            @if let Some(error) = &form.error {
                p class="alert alert-error" role="alert" { (error) }
            }
            div id="cart-root" data-lines-url="/carrito/lineas"
                data-msg-error=(v.t("cart.load_error")) {
                (cart_fragment(v, lines))
            }
            form id="checkout" class="form panel" method="post" action="/pedido"
                hidden[lines.is_empty()] {
                h2 class="panel-title" { (v.t("checkout.title")) }
                input type="hidden" name="items" value=(form.items) data-cart-field;
                label class="field" {
                    (v.t("checkout.name"))
                    input class="input" type="text" name="name" value=(form.name)
                        required minlength="2" maxlength=(NAME_MAX) autocomplete="name";
                }
                label class="field" {
                    (v.t("checkout.phone"))
                    input class="input" type="tel" inputmode="tel" name="phone" value=(form.phone)
                        required maxlength="20" autocomplete="tel";
                    span class="hint" { (v.t("checkout.phone_hint")) }
                }
                label class="field" {
                    (v.t("checkout.note"))
                    textarea class="input" name="note" rows="3" maxlength=(NOTE_MAX) { (form.note) }
                    span class="hint" { (v.t("checkout.note_hint")) }
                }
                button class="btn btn-block" type="submit" { (v.t("checkout.submit")) }
                p class="hint" { (v.t("checkout.promise")) }
            }
        }
    };
    layout(v, Some(v.t("cart.title")), &links, body)
}

/// The cart lines and total. Also returned alone by `/carrito/lineas`, so the
/// browser can refresh it: every name, price and total is rendered here.
pub fn cart_fragment(v: &View<'_>, lines: &[CartLine]) -> Markup {
    let valid = lines
        .iter()
        .map(|l| l.variant_id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let total: i64 = lines.iter().map(CartLine::subtotal_cents).sum();
    html! {
        div class="cart-lines" data-valid=(valid) {
            @if lines.is_empty() {
                div class="panel cart-empty" {
                    p { (v.t("cart.empty")) }
                    a class="btn" href="/tienda" { (v.t("cart.keep_shopping")) }
                }
            } @else {
                ul class="cart-list" {
                    @for l in lines {
                        li class="cart-line" {
                            span class="cart-thumb" {
                                @if let Some(file) = &l.photo {
                                    img src={"/uploads/" (thumb_name(file))} alt="" width="64" height="80" loading="lazy";
                                }
                            }
                            div class="cart-info" {
                                strong { (l.name) }
                                @if !l.label.is_empty() {
                                    span class="hint" { (v.t("product.size")) ": " (l.label) }
                                }
                                span class="hint" { (v.money(l.unit_price_cents)) }
                                @if l.qty > l.stock {
                                    span class="cart-warn" {
                                        @if l.stock <= 0 { (v.t("cart.sold_out")) }
                                        @else { (v.tf("cart.only_left", &[("count", &l.stock.to_string())])) }
                                    }
                                }
                            }
                            div class="cart-qty" {
                                button class="qty-btn" type="button" data-qty="-1" data-variant=(l.variant_id)
                                    aria-label=(v.t("cart.less")) { "−" }
                                span aria-live="polite" { (l.qty) }
                                button class="qty-btn" type="button" data-qty="1" data-variant=(l.variant_id)
                                    disabled[l.qty >= cart::MAX_QTY] aria-label=(v.t("cart.more")) { "+" }
                            }
                            strong class="cart-sub" { (v.money(l.subtotal_cents())) }
                            button class="btn-link cart-remove" type="button" data-remove data-variant=(l.variant_id) {
                                (v.t("cart.remove"))
                            }
                        }
                    }
                }
                p class="cart-total" { span { (v.t("cart.total")) } strong { (v.money(total)) } }
            }
        }
    }
}

pub fn order_placed(
    v: &View<'_>,
    categories: &[CategoryCount],
    order: &Order,
    whatsapp_link: &str,
) -> Markup {
    let links = category_links(v, categories);
    let body = html! {
        div class="wrap cart-page" data-clear-cart {
            h1 class="page-title" { (v.t("placed.title")) }
            div class="panel placed" {
                p { (v.t("placed.code_label")) }
                p class="placed-code" { (order.code) }
                p { (v.t("placed.next")) }
                a class="btn btn-block" href=(whatsapp_link) rel="noopener" { (v.t("placed.whatsapp")) }
                p class="hint" { (v.t("placed.pending_note")) }
            }
            div class="panel" {
                h2 class="panel-title" { (v.t("placed.summary")) }
                ul class="cart-list" {
                    @for l in &order.lines {
                        li class="placed-line" {
                            span { (l.quantity) " × " (l.name) @if !l.label.is_empty() { " (" (l.label) ")" } }
                            strong { (v.money(l.subtotal_cents())) }
                        }
                    }
                }
                p class="cart-total" { span { (v.t("cart.total")) } strong { (v.money(order.total_cents)) } }
                @if !order.note.is_empty() {
                    p class="hint" { (v.t("checkout.note")) ": " (order.note) }
                }
            }
            a class="btn btn-ghost" href="/tienda" { (v.t("cart.keep_shopping")) }
        }
    };
    layout(v, Some(v.t("placed.title")), &links, body)
}

/// The text the shopper sends us on WhatsApp, in the store's language.
pub fn whatsapp_text(v: &View<'_>, order: &Order) -> String {
    let mut text = v.tf("whatsapp.greeting", &[("code", &order.code)]);
    for l in &order.lines {
        let name = if l.label.is_empty() {
            l.name.clone()
        } else {
            format!("{} ({})", l.name, l.label)
        };
        text.push('\n');
        text.push_str(&v.tf(
            "whatsapp.line",
            &[
                ("qty", &l.quantity.to_string()),
                ("name", &name),
                ("subtotal", &v.money(l.subtotal_cents())),
            ],
        ));
    }
    text.push('\n');
    text.push_str(&v.tf("whatsapp.total", &[("total", &v.money(order.total_cents))]));
    text
}

pub fn whatsapp_link(shop_number: &str, text: &str) -> String {
    // `+` would mean "plus sign", not space, so spaces become %20.
    let encoded: String = form_urlencoded::byte_serialize(text.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    format!("https://wa.me/{shop_number}?text={encoded}")
}

/// Cart items from the posted field, for re-rendering the form after an error.
pub fn items_field(items: &[CartItem]) -> String {
    cart::encode(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatsapp_links_are_percent_encoded() {
        let link = whatsapp_link(
            "51900000000",
            "Hola, pedido A7K2QX\n2 × Aros & más (S/ 10.00) +1",
        );
        assert!(
            link.starts_with("https://wa.me/51900000000?text=Hola%2C%20pedido%20A7K2QX%0A2%20")
        );
        assert!(!link.contains(' ') && !link.contains('\n') && !link.contains('+'));
        assert!(link.contains("%26"), "& must not end the text early");
        assert!(link.ends_with("%2B1"), "a literal plus stays a plus");
    }
}
