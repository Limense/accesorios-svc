//! SQL for the public catalog. Handlers never write SQL; they call this.

use tokio_rusqlite::Connection;

use super::model::{CategoryCount, ProductDetail, ProductSummary, Variant};

const SUMMARY_SELECT: &str = "\
    SELECT p.id, p.slug, p.category, p.name, p.price_cents, p.photo, \
           COALESCE(SUM(v.stock), 0) AS total_stock \
    FROM products p \
    LEFT JOIN variants v ON v.product_id = p.id \
    WHERE p.active = 1";

fn summary_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProductSummary> {
    Ok(ProductSummary {
        id: row.get(0)?,
        slug: row.get(1)?,
        category: row.get(2)?,
        name: row.get(3)?,
        price_cents: row.get(4)?,
        photo: row.get(5)?,
        total_stock: row.get(6)?,
    })
}

#[derive(Clone)]
pub struct CatalogRepository {
    conn: Connection,
}

impl CatalogRepository {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }

    /// Cheap query used by `/health` to prove the database answers.
    pub async fn ping(&self) -> Result<(), tokio_rusqlite::Error> {
        self.conn
            .call(|c| c.query_row("SELECT 1", [], |_| Ok(())))
            .await
    }

    /// Active categories in the order their first product was created.
    pub async fn categories(&self) -> Result<Vec<CategoryCount>, tokio_rusqlite::Error> {
        self.conn
            .call(|c| {
                let mut stmt = c.prepare(
                    "SELECT category, COUNT(*) FROM products WHERE active = 1 \
                     GROUP BY category ORDER BY MIN(id)",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok(CategoryCount {
                        key: r.get(0)?,
                        count: r.get(1)?,
                    })
                })?;
                rows.collect::<Result<Vec<_>, _>>()
            })
            .await
    }

    /// All active products, optionally limited to one category.
    pub async fn list(
        &self,
        category: Option<String>,
    ) -> Result<Vec<ProductSummary>, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                let sql = format!(
                    "{SUMMARY_SELECT} AND (?1 IS NULL OR p.category = ?1) \
                     GROUP BY p.id ORDER BY p.id"
                );
                let mut stmt = c.prepare(&sql)?;
                let rows = stmt.query_map([category], summary_from_row)?;
                rows.collect::<Result<Vec<_>, _>>()
            })
            .await
    }

    /// Newest active products first.
    pub async fn latest(&self, limit: i64) -> Result<Vec<ProductSummary>, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                let sql = format!("{SUMMARY_SELECT} GROUP BY p.id ORDER BY p.id DESC LIMIT ?1");
                let mut stmt = c.prepare(&sql)?;
                let rows = stmt.query_map([limit], summary_from_row)?;
                rows.collect::<Result<Vec<_>, _>>()
            })
            .await
    }

    pub async fn by_slug(
        &self,
        slug: String,
    ) -> Result<Option<ProductDetail>, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                let sql = format!("{SUMMARY_SELECT} AND p.slug = ?1 GROUP BY p.id");
                let summary = match c.query_row(&sql, [&slug], summary_from_row) {
                    Ok(s) => s,
                    Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
                    Err(e) => return Err(e),
                };
                let mut stmt = c.prepare(
                    "SELECT id, label, stock FROM variants WHERE product_id = ?1 ORDER BY id",
                )?;
                let variants = stmt
                    .query_map([summary.id], |r| {
                        let label: String = r.get(1)?;
                        Ok(Variant {
                            id: r.get(0)?,
                            label: (!label.is_empty()).then_some(label),
                            stock: r.get(2)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Some(ProductDetail { summary, variants }))
            })
            .await
    }
}
