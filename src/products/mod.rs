//! Admin side of the catalog: create and edit products, variants, stock and
//! the product photo. (The public catalog lives in `catalog`.)

pub mod form;
pub mod handler;
pub mod model;
pub mod photos;
pub mod repository;
pub mod slug;
pub mod views;
