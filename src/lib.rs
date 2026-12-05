//! accesorios-svc: a configurable online store engine for small shops.
//!
//! Modular monolith, one folder per feature: `handler` (HTTP) and
//! `repository` (SQL) live side by side, like in cnsv-kiosco.

pub mod auth;
pub mod backup;
pub mod catalog;
pub mod config;
pub mod db;
pub mod i18n;
pub mod money;
pub mod orders;
pub mod products;
pub mod time;
pub mod web;
