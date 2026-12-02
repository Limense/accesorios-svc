//! `import <file.json>`: loads products into the database.
//!
//! Re-running the same file must never duplicate anything:
//! * products are matched by `slug` (created, or updated in place);
//! * variants are matched by `(product, label)`; missing ones are added, but
//!   the stock of an EXISTING variant is never overwritten, because once the
//!   shop is running the database (not the file) is the source of truth;
//! * a `null` photo in the file keeps the photo already stored.
//!
//! The whole file is applied in ONE transaction: either everything loads or
//! nothing does.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;
use tokio_rusqlite::Connection;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogFile {
    pub products: Vec<ImportProduct>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportProduct {
    pub slug: String,
    pub category: String,
    pub name: String,
    pub price_cents: i64,
    #[serde(default)]
    pub photo: Option<String>,
    pub variants: Vec<ImportVariant>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportVariant {
    #[serde(default)]
    pub label: Option<String>,
    pub stock: i64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub products_created: usize,
    pub products_updated: usize,
    pub variants_added: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid JSON: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("invalid catalog: {0}")]
    Invalid(String),
    #[error("database error: {0}")]
    Db(#[from] tokio_rusqlite::Error),
}

/// Reads, validates and applies a catalog file.
pub async fn import_file(conn: &Connection, path: &Path) -> Result<ImportReport, ImportError> {
    let text = std::fs::read_to_string(path).map_err(|source| ImportError::Read {
        path: path.display().to_string(),
        source,
    })?;
    let file = parse(&text)?;
    apply(conn, file).await
}

pub fn parse(json: &str) -> Result<CatalogFile, ImportError> {
    let file: CatalogFile = serde_json::from_str(json)?;
    validate(&file)?;
    Ok(file)
}

fn is_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn validate(file: &CatalogFile) -> Result<(), ImportError> {
    let bad = |msg: String| Err(ImportError::Invalid(msg));
    let mut seen = HashSet::new();
    for p in &file.products {
        if !is_slug(&p.slug) {
            return bad(format!(
                "slug {:?} must use only a-z, 0-9 and '-' (max 80 chars)",
                p.slug
            ));
        }
        if !seen.insert(p.slug.as_str()) {
            return bad(format!("slug {:?} appears twice", p.slug));
        }
        if !is_slug(&p.category) {
            return bad(format!(
                "{}: category {:?} is not a valid key",
                p.slug, p.category
            ));
        }
        if p.name.trim().is_empty() {
            return bad(format!("{}: name is empty", p.slug));
        }
        if p.price_cents < 0 {
            return bad(format!("{}: price_cents cannot be negative", p.slug));
        }
        if let Some(photo) = &p.photo {
            // The photo is a bare file name inside uploads/, never a path.
            if photo.is_empty() || photo.contains(['/', '\\']) || photo.contains("..") {
                return bad(format!("{}: photo must be a plain file name", p.slug));
            }
        }
        if p.variants.is_empty() {
            return bad(format!("{}: needs at least one variant", p.slug));
        }
        let mut labels = HashSet::new();
        for v in &p.variants {
            if v.stock < 0 {
                return bad(format!("{}: stock cannot be negative", p.slug));
            }
            let label = v.label.as_deref().unwrap_or("").trim();
            if v.label.is_some() && label.is_empty() {
                return bad(format!("{}: variant label is blank (use null)", p.slug));
            }
            if !labels.insert(label.to_string()) {
                return bad(format!("{}: duplicate variant label {:?}", p.slug, label));
            }
        }
    }
    Ok(())
}

pub async fn apply(conn: &Connection, file: CatalogFile) -> Result<ImportReport, ImportError> {
    let report = conn
        .call(move |c| {
            let tx = c.transaction()?;
            let mut report = ImportReport::default();
            for p in &file.products {
                let existing: Option<i64> = tx
                    .query_row("SELECT id FROM products WHERE slug = ?1", [&p.slug], |r| {
                        r.get(0)
                    })
                    .map(Some)
                    .or_else(|e| match e {
                        rusqlite::Error::QueryReturnedNoRows => Ok(None),
                        other => Err(other),
                    })?;

                let product_id = match existing {
                    Some(id) => {
                        tx.execute(
                            "UPDATE products SET category = ?2, name = ?3, price_cents = ?4, \
                             photo = COALESCE(?5, photo) WHERE id = ?1",
                            rusqlite::params![id, p.category, p.name, p.price_cents, p.photo],
                        )?;
                        report.products_updated += 1;
                        id
                    }
                    None => {
                        tx.execute(
                            "INSERT INTO products (slug, category, name, price_cents, photo) \
                             VALUES (?1, ?2, ?3, ?4, ?5)",
                            rusqlite::params![p.slug, p.category, p.name, p.price_cents, p.photo],
                        )?;
                        report.products_created += 1;
                        tx.last_insert_rowid()
                    }
                };

                for v in &p.variants {
                    let label = v.label.as_deref().unwrap_or("").trim().to_string();
                    let added = tx.execute(
                        "INSERT INTO variants (product_id, label, stock) VALUES (?1, ?2, ?3) \
                         ON CONFLICT(product_id, label) DO NOTHING",
                        rusqlite::params![product_id, label, v.stock],
                    )?;
                    report.variants_added += added;
                }
            }
            tx.commit()?;
            Ok(report)
        })
        .await?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(product: &str) -> String {
        format!(r#"{{"products":[{product}]}}"#)
    }

    const OK: &str = r#"{"slug":"aros-perla","category":"earrings","name":"Aros perla",
        "price_cents":1000,"photo":null,"variants":[{"label":null,"stock":3}]}"#;

    #[test]
    fn accepts_a_valid_product() {
        assert!(parse(&one(OK)).is_ok());
    }

    #[test]
    fn rejects_bad_slug() {
        let json = one(&OK.replace("aros-perla", "Aros Perla"));
        assert!(matches!(parse(&json), Err(ImportError::Invalid(_))));
    }

    #[test]
    fn rejects_negative_price_and_stock() {
        assert!(parse(&one(&OK.replace("1000", "-1"))).is_err());
        assert!(parse(&one(&OK.replace("\"stock\":3", "\"stock\":-3"))).is_err());
    }

    #[test]
    fn rejects_duplicate_slugs() {
        let json = format!(r#"{{"products":[{OK},{OK}]}}"#);
        assert!(matches!(parse(&json), Err(ImportError::Invalid(_))));
    }

    #[test]
    fn rejects_photo_paths() {
        let json = one(&OK.replace("\"photo\":null", "\"photo\":\"../secret.jpg\""));
        assert!(matches!(parse(&json), Err(ImportError::Invalid(_))));
    }

    #[test]
    fn rejects_unknown_fields() {
        let json = one(&OK.replace("\"photo\":null", "\"foto\":null"));
        assert!(matches!(parse(&json), Err(ImportError::Parse(_))));
    }
}
