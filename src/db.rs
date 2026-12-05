//! SQLite connection and embedded, forward-only migrations.

use std::path::Path;
use std::sync::LazyLock;

use rusqlite_migration::{M, Migrations};
use tokio_rusqlite::Connection;

/// Add new migrations at the END of this list; never edit a published one.
static MIGRATIONS: LazyLock<Migrations<'static>> = LazyLock::new(|| {
    Migrations::new(vec![
        M::up(include_str!("../migrations/001_init.sql")),
        M::up(include_str!("../migrations/002_users.sql")),
        M::up(include_str!("../migrations/003_orders.sql")),
        M::up(include_str!("../migrations/004_payments.sql")),
    ])
});

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("cannot open database: {0}")]
    Open(#[from] rusqlite::Error),
    #[error("database error: {0}")]
    Call(#[from] tokio_rusqlite::Error),
    #[error("migration error: {0}")]
    Migration(#[from] tokio_rusqlite::Error<rusqlite_migration::Error>),
    #[error("cannot create database folder: {0}")]
    Io(#[from] std::io::Error),
}

/// Opens (creating if needed) the database at `path`, applies pragmas and
/// migrations. Use `":memory:"` for tests.
pub async fn open(path: &str) -> Result<Connection, DbError> {
    let conn = if path == ":memory:" {
        Connection::open_in_memory().await?
    } else {
        if let Some(parent) = Path::new(path)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        Connection::open(path).await?
    };

    conn.call(|c| -> Result<(), rusqlite::Error> {
        c.pragma_update(None, "foreign_keys", "ON")?;
        // WAL gives concurrent readers while a write happens; it is a no-op for :memory:.
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.pragma_update(None, "synchronous", "NORMAL")?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(())
    })
    .await?;

    conn.call(|c| MIGRATIONS.to_latest(c)).await?;

    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        MIGRATIONS.validate().expect("migrations apply cleanly");
    }

    #[tokio::test]
    async fn open_creates_tables_with_constraints() {
        let conn = open(":memory:").await.unwrap();
        let negative_stock = conn
            .call(|c| -> Result<bool, rusqlite::Error> {
                c.execute(
                    "INSERT INTO products (slug, category, name, price_cents) VALUES ('a','x','A',100)",
                    [],
                )?;
                // CHECK (stock >= 0) must reject this row.
                Ok(c.execute(
                    "INSERT INTO variants (product_id, label, stock) VALUES (1, '', -1)",
                    [],
                )
                .is_err())
            })
            .await
            .unwrap();
        assert!(
            negative_stock,
            "negative stock must be rejected by the database"
        );
    }
}
