//! The login page.

use maud::{Markup, html};

use crate::web::admin_layout::admin_shell;
use crate::web::layout::View;

pub fn login_page(v: &View<'_>, csrf: &str, username: &str, error: Option<&str>) -> Markup {
    let body = html! {
        section class="panel panel-narrow" {
            h1 class="page-title" { (v.t("admin.login.title")) }
            @if let Some(message) = error {
                p class="alert alert-error" role="alert" { (message) }
            }
            form class="form" method="post" action="/admin/login" {
                input type="hidden" name="csrf" value=(csrf);
                label class="field" {
                    span { (v.t("admin.login.username")) }
                    input class="input" type="text" name="username" value=(username)
                        autocomplete="username" autocapitalize="none" spellcheck="false"
                        required autofocus;
                }
                label class="field" {
                    span { (v.t("admin.login.password")) }
                    input class="input" type="password" name="password"
                        autocomplete="current-password" required;
                }
                button class="btn" type="submit" { (v.t("admin.login.submit")) }
            }
        }
    };
    admin_shell(v, v.t("admin.login.title"), None, body)
}
