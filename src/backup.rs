//! Backups: a consistent copy of the database plus the product photos.
//!
//! The database is copied with SQLite's own `VACUUM INTO`, which is safe while
//! the server is running (it reads a consistent snapshot, WAL included).
//! Restoring is the reverse: stop the service and put the files back
//! (see docs/fase-5a-guia.md). `tests/backup.rs` restores a backup for real.

use std::path::{Path, PathBuf};

use tokio_rusqlite::Connection;

use crate::products::photos::Paths;

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("{0} already exists; wait a second or choose another folder")]
    Exists(PathBuf),
    #[error("database error: {0}")]
    Db(#[from] tokio_rusqlite::Error),
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the copied database failed its integrity check: {0}")]
    Corrupt(String),
}

#[derive(Debug)]
pub struct BackupReport {
    /// Folder holding `store.db`, `uploads/` and `originals/`.
    pub dir: PathBuf,
    pub photo_files: usize,
}

/// `YYYYMMDD-HHMMSS` in UTC; names sort in chronological order.
pub fn stamp_now() -> String {
    jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S").to_string()
}

/// Writes `<dest_root>/<stamp>/{store.db, uploads/, originals/}`.
pub async fn run(
    conn: &Connection,
    dest_root: &Path,
    stamp: &str,
    paths: &Paths,
) -> Result<BackupReport, BackupError> {
    let dir = dest_root.join(stamp);
    if dir.exists() {
        return Err(BackupError::Exists(dir));
    }
    std::fs::create_dir_all(&dir)?;

    let db_copy = dir.join("store.db");
    let target = db_copy.to_string_lossy().into_owned();
    conn.call(move |c| c.execute("VACUUM INTO ?1", [target]))
        .await?;
    verify(&db_copy)?;

    let mut photo_files = copy_tree(&paths.uploads, &dir.join("uploads"))?;
    photo_files += copy_tree(&paths.originals, &dir.join("originals"))?;
    Ok(BackupReport { dir, photo_files })
}

/// A backup nobody checked is a hope, not a backup.
fn verify(db: &Path) -> Result<(), BackupError> {
    let c = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let result: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if result == "ok" {
        Ok(())
    } else {
        Err(BackupError::Corrupt(result))
    }
}

/// Copies every file under `from` into `to`, keeping the folder layout.
/// A missing source folder is fine (no photos yet). Returns the file count.
fn copy_tree(from: &Path, to: &Path) -> Result<usize, std::io::Error> {
    if !from.is_dir() {
        return Ok(0);
    }
    std::fs::create_dir_all(to)?;
    let mut count = 0;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            count += copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
            count += 1;
        }
    }
    Ok(count)
}
