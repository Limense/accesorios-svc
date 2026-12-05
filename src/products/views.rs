//! Admin screens for products: the list and the create/edit form.

use maud::{Markup, html};

use super::form::{EXTRA_SIZE_ROWS, LABEL_MAX, NAME_MAX, NEW_SIZE_ROWS};
use super::model::{AdminProduct, AdminRow};
use super::photos::thumb_name;
use crate::auth::extract::AdminUser;
use crate::web::admin_layout::admin_shell;
use crate::web::layout::{View, illustration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    Created,
    Saved,
}

/// One existing size, with the stock text to show in its input.
#[derive(Debug, Clone)]
pub struct SizeField {
    pub id: i64,
    pub label: String,
    pub stock: String,
}

/// What the form shows. It is built from the database (to edit) or from what
/// the owner just typed (to show an error without losing their input).
#[derive(Debug, Clone, Default)]
pub struct FormState {
    pub name: String,
    pub category: String,
    pub price: String,
    /// Stock of a product without sizes (new products).
    pub single_stock: String,
    /// Size rows typed on the form: `(label, stock)`.
    pub new_rows: Vec<(String, String)>,
    /// Existing sizes (edit only).
    pub sizes: Vec<SizeField>,
    pub error: Option<String>,
}

pub fn format_price_input(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

impl FormState {
    pub fn blank() -> Self {
        Self {
            single_stock: "0".into(),
            ..Self::default()
        }
    }

    pub fn from_product(p: &AdminProduct) -> Self {
        Self {
            name: p.name.clone(),
            category: p.category.clone(),
            price: format_price_input(p.price_cents),
            sizes: p
                .variants
                .iter()
                .map(|v| SizeField {
                    id: v.id,
                    label: v.label.clone(),
                    stock: v.stock.to_string(),
                })
                .collect(),
            ..Self::default()
        }
    }
}

fn thumb(v: &View<'_>, row: &AdminRow) -> Markup {
    html! {
        @if let Some(photo) = &row.photo {
            img class="admin-thumb-img" src={"/uploads/" (thumb_name(photo))} alt=""
                width="64" height="80" loading="lazy" decoding="async";
        } @else {
            span class="admin-thumb-img admin-thumb-empty" aria-hidden="true" { (illustration(&row.category)) }
        }
        span class="sr-only" { (v.t("admin.products.photo_title")) }
    }
}

pub fn product_list(v: &View<'_>, user: &AdminUser, rows: &[AdminRow]) -> Markup {
    let body = html! {
        div class="admin-head" {
            h1 class="page-title" { (v.t("admin.products.title")) }
            a class="btn" href="/admin/productos/nuevo" { (v.t("admin.products.new")) }
        }
        @if rows.is_empty() {
            p class="empty" { (v.t("admin.products.empty")) }
        } @else {
            ul class="admin-list" {
                @for row in rows {
                    li class="admin-row" {
                        a class="admin-thumb" href={"/admin/productos/" (row.id)} tabindex="-1" aria-hidden="true" { (thumb(v, row)) }
                        div class="admin-row-main" {
                            a class="admin-row-name" href={"/admin/productos/" (row.id)} { (row.name) }
                            p class="admin-row-meta" {
                                (v.category_name(&row.category)) " · " (v.money(row.price_cents))
                            }
                            p class="admin-row-meta" {
                                (v.tf("admin.products.stock_total", &[("count", &row.total_stock.to_string())]))
                                @if !row.active {
                                    " " span class="pill pill-off" { (v.t("admin.products.hidden")) }
                                }
                            }
                        }
                        a class="btn btn-ghost btn-sm" href={"/admin/productos/" (row.id)} { (v.t("admin.products.edit")) }
                    }
                }
            }
        }
    };
    admin_shell(v, v.t("admin.products.title"), Some(user), body)
}

fn text_field(label: &str, hint: Option<&str>, input: Markup) -> Markup {
    html! {
        label class="field" {
            span { (label) }
            (input)
            @if let Some(hint) = hint { small class="hint" { (hint) } }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn product_form(
    v: &View<'_>,
    user: &AdminUser,
    product: Option<&AdminProduct>,
    state: &FormState,
    categories: &[(String, String)],
    notice: Option<Notice>,
    max_photo_mb: u64,
) -> Markup {
    let editing = product.is_some();
    let action = match product {
        Some(p) => format!("/admin/productos/{}", p.id),
        None => "/admin/productos".to_string(),
    };
    let title = if editing {
        v.t("admin.products.edit_title")
    } else {
        v.t("admin.products.new_title")
    };
    let has_sizes = state.sizes.iter().any(|s| !s.label.is_empty());
    let price_label = v.tf(
        "admin.products.price",
        &[("symbol", &v.cfg.store.currency_symbol)],
    );

    let body = html! {
        p class="crumbs" { a href="/admin/productos" { "‹ " (v.t("admin.products.title")) } }
        h1 class="page-title" { (title) }
        @match notice {
            Some(Notice::Created) => p class="alert alert-ok" role="status" { (v.t("admin.products.created")) },
            Some(Notice::Saved) => p class="alert alert-ok" role="status" { (v.t("admin.products.saved")) },
            None => {},
        }
        @if let Some(p) = product {
            @if !p.active {
                p class="alert" { (v.t("admin.products.hidden_note")) }
            }
        }
        @if let Some(message) = &state.error {
            p class="alert alert-error" role="alert" { (message) }
        }
        form class="form panel" method="post" action=(action) {
            input type="hidden" name="csrf" value=(user.csrf);
            (text_field(v.t("admin.products.name"), None, html! {
                input class="input" type="text" name="name" value=(state.name)
                    maxlength=(NAME_MAX) required autocomplete="off";
            }))
            (text_field(v.t("admin.products.category"), None, html! {
                select class="input" name="category" required {
                    @if state.category.is_empty() {
                        option value="" selected disabled { (v.t("admin.products.choose")) }
                    }
                    @for (key, name) in categories {
                        option value=(key) selected[*key == state.category] { (name) }
                    }
                }
            }))
            (text_field(&price_label, Some(v.t("admin.products.price_hint")), html! {
                input class="input" type="text" name="price" value=(state.price)
                    inputmode="decimal" autocomplete="off" required;
            }))

            @if !editing {
                (text_field(v.t("admin.products.stock_single"), None, html! {
                    input class="input" type="text" name="stock" value=(state.single_stock)
                        inputmode="numeric" autocomplete="off";
                }))
                fieldset class="sizes-box" {
                    legend { (v.t("admin.products.sizes_title")) }
                    p class="hint" { (v.t("admin.products.sizes_hint")) }
                    @for i in 1..=NEW_SIZE_ROWS {
                        @let (label, stock) = state.new_rows.get(i - 1).cloned().unwrap_or_default();
                        div class="size-row" {
                            input class="input" type="text" name={"size_label_" (i)} value=(label)
                                maxlength=(LABEL_MAX) placeholder=(v.t("admin.products.size_label"))
                                aria-label=(v.t("admin.products.size_label")) autocomplete="off";
                            input class="input" type="text" name={"size_stock_" (i)} value=(stock)
                                inputmode="numeric" placeholder=(v.t("admin.products.size_stock"))
                                aria-label=(v.t("admin.products.size_stock")) autocomplete="off";
                        }
                    }
                }
            } @else if has_sizes {
                fieldset class="sizes-box" {
                    legend { (v.t("admin.products.sizes_title")) }
                    @for size in &state.sizes {
                        div class="size-row" {
                            span class="size-name" { (size.label) }
                            input class="input" type="text" name={"stock_" (size.id)} value=(size.stock)
                                inputmode="numeric" aria-label=(v.tf("admin.products.stock_of", &[("size", &size.label)]))
                                autocomplete="off";
                        }
                    }
                    p class="hint" { (v.t("admin.products.add_sizes_hint")) }
                    @for i in 1..=EXTRA_SIZE_ROWS {
                        @let (label, stock) = state.new_rows.get(i - 1).cloned().unwrap_or_default();
                        div class="size-row" {
                            input class="input" type="text" name={"new_label_" (i)} value=(label)
                                maxlength=(LABEL_MAX) placeholder=(v.t("admin.products.size_label"))
                                aria-label=(v.t("admin.products.size_label")) autocomplete="off";
                            input class="input" type="text" name={"new_stock_" (i)} value=(stock)
                                inputmode="numeric" placeholder=(v.t("admin.products.size_stock"))
                                aria-label=(v.t("admin.products.size_stock")) autocomplete="off";
                        }
                    }
                }
            } @else {
                @for size in &state.sizes {
                    (text_field(v.t("admin.products.stock_single"), None, html! {
                        input class="input" type="text" name={"stock_" (size.id)} value=(size.stock)
                            inputmode="numeric" autocomplete="off";
                    }))
                }
            }
            button class="btn" type="submit" { (v.t("admin.products.save")) }
        }

        @if let Some(p) = product {
            section class="panel photo-box" id="photo" data-upload-url={"/admin/productos/" (p.id) "/foto"}
                data-csrf=(user.csrf) data-max-mb=(max_photo_mb)
                data-msg-uploading=(v.t("admin.products.photo_uploading"))
                data-msg-done=(v.t("admin.products.photo_done"))
                data-msg-too-big=(v.tf("admin.products.photo_too_big", &[("mb", &max_photo_mb.to_string())]))
                data-msg-error=(v.t("admin.products.photo_error")) {
                h2 class="panel-title" { (v.t("admin.products.photo_title")) }
                div class="photo-preview" {
                    @if let Some(photo) = &p.photo {
                        img id="photo-preview" src={"/uploads/" (thumb_name(photo))} alt=""
                            width="160" height="200" decoding="async";
                    } @else {
                        span id="photo-empty" class="photo-empty" aria-hidden="true" { (illustration(&p.category)) }
                    }
                }
                p class="hint" { (v.tf("admin.products.photo_hint", &[("mb", &max_photo_mb.to_string())])) }
                label class="btn btn-ghost" for="photo-input" { (v.t("admin.products.photo_choose")) }
                input id="photo-input" class="sr-only" type="file" accept="image/jpeg,image/png,image/webp";
                p id="photo-status" class="hint" role="status" aria-live="polite" {}
                noscript { p class="alert" { (v.t("admin.products.photo_needs_js")) } }
            }
            section class="panel" {
                form method="post" action={"/admin/productos/" (p.id) "/visibilidad"} {
                    input type="hidden" name="csrf" value=(user.csrf);
                    input type="hidden" name="active" value=(if p.active { "0" } else { "1" });
                    button class="btn btn-ghost" type="submit" {
                        @if p.active { (v.t("admin.products.hide")) } @else { (v.t("admin.products.show")) }
                    }
                }
                @if p.active {
                    p class="hint" { a href={"/producto/" (p.slug)} { (v.t("admin.products.view_in_shop")) } }
                }
            }
            script src=(crate::web::asset_url("admin.js")) defer {}
        }
    };
    admin_shell(v, title, Some(user), body)
}
