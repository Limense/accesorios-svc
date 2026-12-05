//! Page shell of the admin panel. Same fonts and colors as the shop, but a
//! plain top bar, no search engines (`noindex`) and never cached.

use axum::http::header;
use axum::response::{IntoResponse, Response};
use maud::{DOCTYPE, Markup, PreEscaped, html};

use super::layout::{View, theme_css};
use crate::auth::extract::AdminUser;

pub fn admin_shell(v: &View<'_>, title: &str, user: Option<&AdminUser>, body: Markup) -> Markup {
    html! {
        (DOCTYPE)
        html lang=(v.tr.locale()) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="robots" content="noindex, nofollow";
                title { (title) " · " (v.cfg.store.name) " · " (v.t("admin.panel")) }
                link rel="preload" href="/static/fonts/manrope.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href=(crate::web::asset_url("app.css"));
                style { (PreEscaped(theme_css(v.cfg))) }
            }
            body class="admin" {
                header class="admin-bar" {
                    div class="wrap admin-bar-row" {
                        a class="logo" href="/admin" { (v.cfg.store.name) }
                        span class="admin-badge" { (v.t("admin.panel")) }
                        @if let Some(user) = user {
                            nav class="admin-nav" aria-label=(v.t("admin.nav")) {
                                a href="/admin/pedidos" { (v.t("orders.title")) }
                                a href="/admin/productos" { (v.t("admin.products.title")) }
                                a href="/" { (v.t("admin.view_shop")) }
                            }
                            form class="admin-logout" method="post" action="/admin/logout" {
                                input type="hidden" name="csrf" value=(user.csrf);
                                button class="btn-link" type="submit" {
                                    (v.t("admin.logout")) " (" (user.username) ")"
                                }
                            }
                        }
                    }
                }
                main class="wrap admin-main" { (body) }
            }
        }
    }
}

/// Admin pages hold private data: tell browsers and proxies not to keep them.
pub fn no_store(page: Markup) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], page).into_response()
}
