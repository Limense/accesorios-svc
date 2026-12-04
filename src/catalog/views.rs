//! Catalog pages: home, shop (with search) and product detail.

use maud::{Markup, html};

use super::model::{Availability, CategoryCount, ProductDetail, ProductSummary, Variant};
use crate::web::layout::{View, illustration, layout, photo_detail, product_card};

/// `(key, display name)` pairs used by header, menu and footer.
pub fn category_links(v: &View<'_>, categories: &[CategoryCount]) -> Vec<(String, String)> {
    categories
        .iter()
        .map(|c| (c.key.clone(), v.category_name(&c.key)))
        .collect()
}

pub fn home(v: &View<'_>, categories: &[CategoryCount], latest: &[ProductSummary]) -> Markup {
    let links = category_links(v, categories);
    let body = html! {
        section class="hero" {
            div class="hero-art" aria-hidden="true" {
                div class="art-a" { (illustration("necklaces")) }
                div class="art-b" { (illustration("earrings")) }
                div class="art-c" { (illustration("rings")) }
            }
            div class="hero-copy" {
                p class="eyebrow" { (v.t("hero.eyebrow")) }
                h1 { (v.t("hero.title")) }
                p class="lead" { (v.t("hero.text")) }
                div class="hero-actions" {
                    a class="btn" href="/tienda" { (v.t("hero.cta_shop")) }
                    a class="btn btn-ghost" href="#como-pedir" { (v.t("hero.cta_how")) }
                }
            }
        }
        div class="wrap" {
            section class="section" {
                div class="section-head" { h2 { (v.t("home.categories_title")) } }
                div class="tiles" {
                    @for c in categories {
                        a class="tile" data-cat=(c.key) href={"/tienda?cat=" (c.key)} {
                            (illustration(&c.key))
                            span { (v.category_name(&c.key)) small { (c.count) " ›" } }
                        }
                    }
                }
            }
            @if !latest.is_empty() {
                section class="section" {
                    div class="section-head" {
                        h2 { (v.t("home.new_title")) }
                        a href="/tienda" { (v.t("home.see_all")) }
                    }
                    div class="rail" {
                        @for p in latest { (product_card(v, p)) }
                    }
                }
            }
            section class="how" id="como-pedir" {
                h2 { (v.t("how.title")) }
                div class="steps" {
                    @for (n, key) in [(1, "step1"), (2, "step2"), (3, "step3")] {
                        div {
                            b { (n) }
                            p {
                                strong { (v.t(&format!("how.{key}_title"))) }
                                (v.t(&format!("how.{key}_text")))
                            }
                        }
                    }
                }
            }
            div class="trust" {
                @for key in ["yape", "whatsapp", "account"] {
                    div {
                        p { b { (v.t(&format!("trust.{key}_title"))) } (v.t(&format!("trust.{key}_text"))) }
                    }
                }
            }
        }
    };
    layout(v, None, &links, body)
}

pub fn shop(
    v: &View<'_>,
    categories: &[CategoryCount],
    selected: Option<&str>,
    query: &str,
    products: &[ProductSummary],
) -> Markup {
    let links = category_links(v, categories);
    let total: i64 = categories.iter().map(|c| c.count).sum();
    let title = selected.map_or_else(|| v.t("shop.title_all").to_string(), |k| v.category_name(k));
    let body = html! {
        div class="wrap" {
            form class="shop-search" method="get" action="/tienda" role="search" {
                @if let Some(cat) = selected { input type="hidden" name="cat" value=(cat); }
                input id="buscar" type="search" name="q" value=(query) maxlength="80"
                    placeholder=(v.t("shop.search_placeholder")) aria-label=(v.t("nav.search"));
            }
            nav class="chips" aria-label=(v.t("nav.categories")) {
                a href="/tienda" aria-current=[selected.is_none().then_some("true")] {
                    (v.t("nav.all")) small { (total) }
                }
                @for c in categories {
                    a href={"/tienda?cat=" (c.key)}
                        aria-current=[(selected == Some(c.key.as_str())).then_some("true")] {
                        (v.category_name(&c.key)) small { (c.count) }
                    }
                }
            }
            h1 class="page-title" { (title) }
            p class="sub" { (v.count_label(products.len())) }
            @if products.is_empty() {
                p class="empty" { (v.t("shop.empty")) }
            } @else {
                div class="grid-products" {
                    @for p in products { (product_card(v, p)) }
                }
            }
        }
    };
    layout(v, Some(&title), &links, body)
}

pub fn product(
    v: &View<'_>,
    categories: &[CategoryCount],
    detail: &ProductDetail,
    related: &[ProductSummary],
) -> Markup {
    let links = category_links(v, categories);
    let p = &detail.summary;
    let has_sizes = detail.variants.iter().any(|x| x.label.is_some());
    let cat_name = v.category_name(&p.category);
    let body = html! {
        div class="wrap" {
            nav class="crumbs" aria-label=(v.t("nav.breadcrumb")) {
                a href="/" { (v.t("nav.home")) } "›"
                a href={"/tienda?cat=" (p.category)} { (cat_name) } "›"
                span { (p.name) }
            }
            div class="pd" {
                div class="pd-photo" { (photo_detail(v, p)) }
                div {
                    h1 { (p.name) }
                    div class="pd-price" { (v.money(p.price_cents)) }
                    (buy_form(v, &detail.variants, has_sizes))
                    @match p.availability() {
                        Availability::SoldOut => p class="low" { (v.t("product.sold_out")) },
                        Availability::Low => p class="low" {
                            (v.tf("product.left", &[("count", &p.total_stock.to_string())]))
                        },
                        Availability::InStock => {},
                    }
                    div class="acc" {
                        details open {
                            summary { (v.t("product.how_title")) }
                            p { (v.t("product.how_text")) }
                        }
                        details {
                            summary { (v.t("product.pay_title")) }
                            p { (v.t("product.pay_text")) }
                        }
                        details {
                            summary { (v.t("product.delivery_title")) }
                            p { (v.t("product.delivery_text")) }
                        }
                        details {
                            summary { (v.t("product.stock_title")) }
                            p { (v.t("product.stock_text")) }
                        }
                    }
                }
            }
            @if !related.is_empty() {
                section class="section" {
                    div class="section-head" { h2 { (v.t("product.related")) } }
                    div class="rail" {
                        @for r in related { (product_card(v, r)) }
                    }
                }
            }
        }
    };
    layout(v, Some(&p.name), &links, body)
}

/// Size picker and "add to cart". The cart itself lives in the browser (see
/// `static/cart.js`); this form never submits anywhere.
fn buy_form(v: &View<'_>, variants: &[Variant], has_sizes: bool) -> Markup {
    let first_free = variants.iter().find(|x| x.stock > 0).map(|x| x.id);
    html! {
        div class="buy" data-buy data-msg-added=(v.t("cart.added")) data-msg-max=(v.t("cart.max")) {
            @if has_sizes {
                div class="label" id="size-label" { (v.t("product.size")) }
                div class="sizes" role="radiogroup" aria-labelledby="size-label" {
                    @for variant in variants {
                        @let sold = variant.stock <= 0;
                        label class={"size" @if sold { " is-sold" }} {
                            input class="sr-only" type="radio" name="variant" value=(variant.id)
                                disabled[sold] checked[Some(variant.id) == first_free];
                            span { (variant.label.as_deref().unwrap_or("")) }
                        }
                    }
                }
            } @else if let Some(only) = variants.first() {
                input type="hidden" name="variant" value=(only.id);
            }
            @if first_free.is_some() {
                button class="btn btn-block" type="button" data-add { (v.t("cart.add")) }
                p class="hint" data-buy-status role="status" {}
                noscript { p class="hint" { (v.t("cart.needs_js")) } }
            }
        }
    }
}
