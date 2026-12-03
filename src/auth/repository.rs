//! SQL for the `users` table.

use tokio_rusqlite::Connection;

#[derive(Debug, Clone)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
}

#[derive(Debug, thiserror::Error)]
pub enum UserError {
    #[error("a user named {0:?} already exists")]
    AlreadyExists(String),
    #[error("no user named {0:?}")]
    NotFound(String),
    #[error("database error: {0}")]
    Db(#[from] tokio_rusqlite::Error),
}

#[derive(Clone)]
pub struct UserRepository {
    conn: Connection,
}

fn user_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get(0)?,
        username: r.get(1)?,
        password_hash: r.get(2)?,
    })
}

impl UserRepository {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }

    pub async fn create(&self, username: &str, password_hash: &str) -> Result<i64, UserError> {
        let (name, hash) = (username.to_string(), password_hash.to_string());
        let result = self
            .conn
            .call(move |c| {
                c.execute(
                    "INSERT INTO users (username, password_hash) VALUES (?1, ?2)",
                    rusqlite::params![name, hash],
                )?;
                Ok(c.last_insert_rowid())
            })
            .await;
        match result {
            Ok(id) => Ok(id),
            Err(tokio_rusqlite::Error::Error(rusqlite::Error::SqliteFailure(e, _)))
                if e.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(UserError::AlreadyExists(username.to_string()))
            }
            Err(e) => Err(e.into()),
        }
    }

    pub async fn set_password(&self, username: &str, password_hash: &str) -> Result<(), UserError> {
        let (name, hash) = (username.to_string(), password_hash.to_string());
        let changed = self
            .conn
            .call(move |c| {
                c.execute(
                    "UPDATE users SET password_hash = ?2 WHERE username = ?1",
                    rusqlite::params![name, hash],
                )
            })
            .await?;
        if changed == 0 {
            return Err(UserError::NotFound(username.to_string()));
        }
        Ok(())
    }

    pub async fn by_username(&self, username: &str) -> Result<Option<User>, tokio_rusqlite::Error> {
        let name = username.to_string();
        self.conn
            .call(move |c| {
                match c.query_row(
                    "SELECT id, username, password_hash FROM users WHERE username = ?1",
                    [name],
                    user_from_row,
                ) {
                    Ok(u) => Ok(Some(u)),
                    Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                    Err(e) => Err(e),
                }
            })
            .await
    }

    pub async fn by_id(&self, id: i64) -> Result<Option<User>, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                match c.query_row(
                    "SELECT id, username, password_hash FROM users WHERE id = ?1",
                    [id],
                    user_from_row,
                ) {
                    Ok(u) => Ok(Some(u)),
                    Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                    Err(e) => Err(e),
                }
            })
            .await
    }
}
