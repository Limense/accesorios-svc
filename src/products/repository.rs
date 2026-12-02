//! SQL for the admin side of products and variants.

use rusqlite::{Transaction, params};
use tokio_rusqlite::Connection;

use super::model::{AdminProduct, AdminRow, AdminVariant, NewProduct, ProductEdit};
use super::slug::slugify;

#[derive(Debug, thiserror::Error)]
pub enum ProductError {
    #[error("product not found")]
    NotFound,
    #[error("that size already exists")]
    DuplicateSize,
    #[error("database error: {0}")]
    Db(#[from] tokio_rusqlite::Error),
}

#[derive(Clone)]
pub struct ProductsRepository {
    conn: Connection,
}

fn is_unique_violation(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation)
}

fn slug_taken(tx: &Transaction<'_>, slug: &str) -> rusqlite::Result<bool> {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM products WHERE slug = ?1)",
        [slug],
        |r| r.get(0),
    )
}

impl ProductsRepository {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }

    /// Every product, hidden ones included, newest first.
    pub async fn list(&self) -> Result<Vec<AdminRow>, tokio_rusqlite::Error> {
        self.conn
            .call(|c| {
                let mut stmt = c.prepare(
                    "SELECT p.id, p.name, p.category, p.price_cents, p.photo, p.active, \
                            COALESCE(SUM(v.stock), 0) \
                     FROM products p LEFT JOIN variants v ON v.product_id = p.id \
                     GROUP BY p.id ORDER BY p.id DESC",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok(AdminRow {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        category: r.get(2)?,
                        price_cents: r.get(3)?,
                        photo: r.get(4)?,
                        active: r.get::<_, i64>(5)? != 0,
                        total_stock: r.get(6)?,
                    })
                })?;
                rows.collect::<Result<Vec<_>, _>>()
            })
            .await
    }

    pub async fn get(&self, id: i64) -> Result<Option<AdminProduct>, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                let head = c.query_row(
                    "SELECT id, slug, category, name, price_cents, photo, active FROM products WHERE id = ?1",
                    [id],
                    |r| {
                        Ok(AdminProduct {
                            id: r.get(0)?,
                            slug: r.get(1)?,
                            category: r.get(2)?,
                            name: r.get(3)?,
                            price_cents: r.get(4)?,
                            photo: r.get(5)?,
                            active: r.get::<_, i64>(6)? != 0,
                            variants: Vec::new(),
                        })
                    },
                );
                let mut product = match head {
                    Ok(p) => p,
                    Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
                    Err(e) => return Err(e),
                };
                let mut stmt =
                    c.prepare("SELECT id, label, stock FROM variants WHERE product_id = ?1 ORDER BY id")?;
                product.variants = stmt
                    .query_map([id], |r| {
                        Ok(AdminVariant { id: r.get(0)?, label: r.get(1)?, stock: r.get(2)? })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Some(product))
            })
            .await
    }

    /// Creates the product and its variants in one transaction. The slug comes
    /// from the name and gets `-2`, `-3`... if it is already taken.
    pub async fn create(&self, new: NewProduct) -> Result<(i64, String), ProductError> {
        let result = self
            .conn
            .call(move |c| -> Result<(i64, String), rusqlite::Error> {
                let tx = c.transaction()?;
                let base = slugify(&new.name);
                let mut slug = base.clone();
                let mut n = 2;
                while slug_taken(&tx, &slug)? {
                    slug = format!("{base}-{n}");
                    n += 1;
                }
                tx.execute(
                    "INSERT INTO products (slug, category, name, price_cents) VALUES (?1, ?2, ?3, ?4)",
                    params![slug, new.category, new.name, new.price_cents],
                )?;
                let id = tx.last_insert_rowid();
                for (label, stock) in &new.variants {
                    tx.execute(
                        "INSERT INTO variants (product_id, label, stock) VALUES (?1, ?2, ?3)",
                        params![id, label, stock],
                    )?;
                }
                tx.commit()?;
                Ok((id, slug))
            })
            .await;
        match result {
            Ok(done) => Ok(done),
            Err(tokio_rusqlite::Error::Error(e)) if is_unique_violation(&e) => {
                Err(ProductError::DuplicateSize)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Applies the edit atomically: all of it, or nothing.
    pub async fn update(&self, id: i64, edit: ProductEdit) -> Result<(), ProductError> {
        enum Outcome {
            Done,
            Missing,
            Duplicate,
        }
        let outcome = self
            .conn
            .call(move |c| -> Result<Outcome, rusqlite::Error> {
                let tx = c.transaction()?;
                let changed = tx.execute(
                    "UPDATE products SET name = ?2, category = ?3, price_cents = ?4 WHERE id = ?1",
                    params![id, edit.name, edit.category, edit.price_cents],
                )?;
                if changed == 0 {
                    return Ok(Outcome::Missing);
                }
                for (variant_id, stock) in &edit.stocks {
                    // `product_id` in the WHERE keeps one product from touching another's stock.
                    tx.execute(
                        "UPDATE variants SET stock = ?3 WHERE id = ?1 AND product_id = ?2",
                        params![variant_id, id, stock],
                    )?;
                }
                for (label, stock) in &edit.additions {
                    let inserted = tx.execute(
                        "INSERT INTO variants (product_id, label, stock) VALUES (?1, ?2, ?3)",
                        params![id, label, stock],
                    );
                    match inserted {
                        Ok(_) => {}
                        Err(e) if is_unique_violation(&e) => return Ok(Outcome::Duplicate),
                        Err(e) => return Err(e),
                    }
                }
                tx.commit()?;
                Ok(Outcome::Done)
            })
            .await?;
        match outcome {
            Outcome::Done => Ok(()),
            Outcome::Missing => Err(ProductError::NotFound),
            Outcome::Duplicate => Err(ProductError::DuplicateSize),
        }
    }

    pub async fn set_active(&self, id: i64, active: bool) -> Result<(), ProductError> {
        let changed = self
            .conn
            .call(move |c| {
                c.execute(
                    "UPDATE products SET active = ?2 WHERE id = ?1",
                    params![id, active],
                )
            })
            .await?;
        if changed == 0 {
            Err(ProductError::NotFound)
        } else {
            Ok(())
        }
    }

    /// Stores the new photo name and returns the one it replaces (to delete its files).
    pub async fn set_photo(&self, id: i64, photo: &str) -> Result<Option<String>, ProductError> {
        let photo = photo.to_string();
        let result = self
            .conn
            .call(
                move |c| -> Result<Option<Option<String>>, rusqlite::Error> {
                    let tx = c.transaction()?;
                    let old =
                        match tx.query_row("SELECT photo FROM products WHERE id = ?1", [id], |r| {
                            r.get(0)
                        }) {
                            Ok(old) => old,
                            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
                            Err(e) => return Err(e),
                        };
                    tx.execute(
                        "UPDATE products SET photo = ?2 WHERE id = ?1",
                        params![id, photo],
                    )?;
                    tx.commit()?;
                    Ok(Some(old))
                },
            )
            .await?;
        result.ok_or(ProductError::NotFound)
    }
}
