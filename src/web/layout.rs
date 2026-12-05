//! Page shell (header, footer, menu) and pieces shared by every page.
//!
//! No literal user-facing text lives here: everything goes through
//! `View::t` so it can be translated (see `locales/`).

use maud::{DOCTYPE, Markup, PreEscaped, html};

use crate::catalog::model::{Availability, ProductSummary};
use crate::config::Config;
use crate::i18n::Translator;
use crate::money::format_money;

/// Everything a template needs: store settings and the translator.
pub struct View<'a> {
    pub cfg: &'a Config,
    pub tr: Translator<'a>,
}

impl<'a> View<'a> {
    pub fn t(&self, key: &str) -> &'a str {
        self.tr.t(key)
    }

    pub fn tf(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.tr.tf(key, args)
    }

    pub fn money(&self, cents: i64) -> String {
        format_money(cents, &self.cfg.store.currency_symbol)
    }

    /// Display name of a category key; unknown keys fall back to the key.
    pub fn category_name(&self, key: &str) -> String {
        self.tr
            .get(&format!("category.{key}"))
            .map_or_else(|| key.to_string(), str::to_string)
    }

    pub fn count_label(&self, n: usize) -> String {
        let key = if n == 1 {
            "shop.count_one"
        } else {
            "shop.count_other"
        };
        self.tf(key, &[("count", &n.to_string())])
    }

    pub fn whatsapp_url(&self) -> String {
        format!("https://wa.me/{}", self.cfg.store.whatsapp)
    }
}

/// Theme colors come from the (validated) store config.
pub(crate) fn theme_css(cfg: &Config) -> String {
    format!(
        ":root{{--color-pri:{};--color-gold:{}}}",
        cfg.theme.primary, cfg.theme.accent
    )
}

pub fn layout(
    v: &View<'_>,
    title: Option<&str>,
    categories: &[(String, String)],
    body: Markup,
) -> Markup {
    let store = &v.cfg.store.name;
    html! {
        (DOCTYPE)
        html lang=(v.tr.locale()) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title {
                    @if let Some(t) = title { (t) " · " }
                    (store)
                }
                link rel="preload" href="/static/fonts/manrope.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href=(crate::web::asset_url("app.css"));
                style { (PreEscaped(theme_css(v.cfg))) }
                script src=(crate::web::asset_url("cart.js")) defer {}
            }
            body {
                div class="strip" { (v.t("strip.text")) }
                (header(v, categories))
                main { (body) }
                (footer(v, categories))
            }
        }
    }
}

fn icon_bag() -> Markup {
    html! {
        svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor"
            stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" {
            path d="M5 8h14l-1 12H6L5 8Z" {}
            path d="M9 8a3 3 0 0 1 6 0" {}
        }
    }
}

fn icon_search() -> Markup {
    html! {
        svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor"
            stroke-width="2" stroke-linecap="round" aria-hidden="true" {
            circle cx="11" cy="11" r="7" {}
            path d="M20 20l-4-4" {}
        }
    }
}

fn header(v: &View<'_>, categories: &[(String, String)]) -> Markup {
    html! {
        header class="site-header" {
            div class="header-bar" {
                button class="icon-btn menu-btn" type="button" popovertarget="menu"
                    aria-label=(v.t("nav.open_menu")) {
                    svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor"
                        stroke-width="2" stroke-linecap="round" aria-hidden="true" {
                        path d="M4 7h16M4 12h16M4 17h16" {}
                    }
                }
                a class="logo" href="/" { (v.cfg.store.name) }
                nav class="main-nav" aria-label=(v.t("nav.main")) {
                    a href="/tienda" { (v.t("nav.all")) }
                    @for (key, name) in categories {
                        a href={"/tienda?cat=" (key)} { (name) }
                    }
                }
                a class="icon-btn" href="/tienda#buscar" aria-label=(v.t("nav.search")) { (icon_search()) }
                a class="icon-btn cart-link" href="/carrito" aria-label=(v.t("nav.cart")) {
                    (icon_bag())
                    span class="cart-count" data-cart-count hidden { "0" }
                }
            }
            // Mobile menu: a native popover, so it needs no JavaScript.
            nav id="menu" popover class="menu-pop" aria-label=(v.t("nav.menu")) {
                div class="menu-head" {
                    strong { (v.t("nav.menu")) }
                    button class="icon-btn" type="button" popovertarget="menu"
                        popovertargetaction="hide" aria-label=(v.t("nav.close_menu")) { "✕" }
                }
                a href="/" { (v.t("nav.home")) }
                a href="/tienda" { (v.t("nav.all")) }
                @for (key, name) in categories {
                    a href={"/tienda?cat=" (key)} { (name) }
                }
            }
        }
    }
}

fn footer(v: &View<'_>, categories: &[(String, String)]) -> Markup {
    html! {
        footer class="site-footer" {
            div class="wrap footer-grid" {
                div {
                    h3 { (v.cfg.store.name) }
                    p { (v.t("footer.blurb")) }
                    a class="btn btn-light" href=(v.whatsapp_url()) { (v.t("footer.whatsapp")) }
                }
                div {
                    h3 { (v.t("footer.shop_title")) }
                    @for (key, name) in categories {
                        a href={"/tienda?cat=" (key)} { (name) }
                    }
                }
            }
            div class="wrap copyright" { (v.tf("footer.rights", &[("store", &v.cfg.store.name)])) }
        }
    }
}

/// Simple gold line drawing used as a placeholder when a product has no photo.
pub fn illustration(kind: &str) -> Markup {
    let stroke = r##"stroke="#7A5C12" stroke-width="1.8" fill="none" stroke-linecap="round" stroke-linejoin="round""##;
    let shape = match kind {
        "earrings" => format!(
            r##"<circle cx="34" cy="54" r="17" {stroke}/><circle cx="66" cy="54" r="17" {stroke}/><circle cx="34" cy="33" r="2.6" fill="#7A5C12"/><circle cx="66" cy="33" r="2.6" fill="#7A5C12"/>"##
        ),
        "necklaces" => format!(
            r##"<path d="M14 20Q50 84 86 20" {stroke}/><path d="M50 52l7 10-7 12-7-12z" {stroke} fill="#F6D9E0"/>"##
        ),
        "bracelets" => (0..10)
            .map(|i| {
                let a = f64::from(i) * std::f64::consts::PI / 5.0;
                format!(
                    r##"<circle cx="{:.1}" cy="{:.1}" r="4.2" {stroke} fill="#fff"/>"##,
                    50.0 + 30.0 * a.cos(),
                    52.0 + 20.0 * a.sin()
                )
            })
            .collect(),
        "rings" => format!(
            r##"<circle cx="50" cy="62" r="20" {stroke}/><path d="M50 22l10 11-10 14-10-14z" {stroke} fill="#fff"/>"##
        ),
        _ => format!(r##"<path d="M50 20l8 22 22 8-22 8-8 22-8-22-22-8 22-8z" {stroke}/>"##),
    };
    html! {
        svg viewBox="0 0 100 100" aria-hidden="true" { (PreEscaped(shape)) }
    }
}

/// The product photo, or a placeholder when none has been uploaded yet.
/// Card thumbnail (lists, grids).
pub fn photo(v: &View<'_>, p: &ProductSummary) -> Markup {
    photo_with(v, p, false)
}

/// Full-size picture for the product page.
pub fn photo_detail(v: &View<'_>, p: &ProductSummary) -> Markup {
    photo_with(v, p, true)
}

fn photo_with(v: &View<'_>, p: &ProductSummary, detail: bool) -> Markup {
    let alt = v.tf("product.photo_alt", &[("name", &p.name)]);
    html! {
        @if let Some(file) = p.photo.as_deref().map(|f| if detail { f.to_string() } else { crate::products::photos::thumb_name(f) }) {
            // Explicit width/height avoid layout shift; photos are 4:5.
            img class="photo photo-img" src={"/uploads/" (file)} alt=(alt)
                width="520" height="650" loading="lazy" decoding="async";
        } @else {
            span class="photo" data-cat=(p.category) role="img" aria-label=(alt) {
                (illustration(&p.category))
            }
        }
    }
}

pub fn product_card(v: &View<'_>, p: &ProductSummary) -> Markup {
    let href = format!("/producto/{}", p.slug);
    html! {
        article class="card" {
            div class="card-photo" {
                a href=(href) tabindex="-1" aria-hidden="true" { (photo(v, p)) }
                @match p.availability() {
                    Availability::SoldOut => span class="tag tag-dark" { (v.t("badge.sold_out")) },
                    Availability::Low => span class="tag" { (v.t("badge.low")) },
                    Availability::InStock => {},
                }
            }
            a class="card-name" href=(href) { (p.name) }
            div class="card-price" { (v.money(p.price_cents)) }
        }
    }
}

pub fn error_page(
    v: &View<'_>,
    categories: &[(String, String)],
    title_key: &str,
    text_key: &str,
) -> Markup {
    layout(
        v,
        Some(v.t(title_key)),
        categories,
        html! {
            div class="wrap notice" {
                h1 { (v.t(title_key)) }
                p { (v.t(text_key)) }
                a class="btn" href="/" { (v.t("errors.back_home")) }
            }
        },
    )
}
