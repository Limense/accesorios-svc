//! Backups are only worth something if they restore: this test restores one.

mod common;

use accesorios_svc::backup::{self, BackupError};
use accesorios_svc::db;
use common::test_app;

async fn scalar(conn: &tokio_rusqlite::Connection, sql: &'static str) -> i64 {
    conn.call(move |c| c.query_row(sql, [], |r| r.get(0)))
        .await
        .unwrap()
}

#[tokio::test]
async fn a_backup_restores_the_data_as_it_was() {
    let t = test_app().await;
    // A photo of each kind on disk.
    std::fs::create_dir_all(&t.paths.uploads).unwrap();
    std::fs::create_dir_all(&t.paths.originals).unwrap();
    std::fs::write(t.paths.uploads.join("abc.webp"), b"public photo").unwrap();
    std::fs::write(t.paths.originals.join("abc.jpg"), b"private original").unwrap();

    let stock_then = scalar(&t.conn, "SELECT SUM(stock) FROM variants").await;
    let root = t.paths.uploads.parent().unwrap().join("backups");
    let report = backup::run(&t.conn, &root, "20261205-100000", &t.paths)
        .await
        .expect("backup");
    assert_eq!(report.photo_files, 2);
    assert_eq!(
        std::fs::read(report.dir.join("uploads/abc.webp")).unwrap(),
        b"public photo"
    );
    assert_eq!(
        std::fs::read(report.dir.join("originals/abc.jpg")).unwrap(),
        b"private original"
    );

    // The shop keeps selling after the backup...
    t.conn
        .call(|c| c.execute("UPDATE variants SET stock = 0", []))
        .await
        .unwrap();
    assert_eq!(scalar(&t.conn, "SELECT SUM(stock) FROM variants").await, 0);

    // ...and "restoring" means opening the saved file as the database.
    let restored = db::open(report.dir.join("store.db").to_str().unwrap())
        .await
        .expect("the backup opens like any database");
    assert_eq!(
        scalar(&restored, "SELECT SUM(stock) FROM variants").await,
        stock_then,
        "stock is back to what it was when the backup was taken"
    );
    assert_eq!(
        scalar(&restored, "SELECT COUNT(*) FROM products").await,
        scalar(&t.conn, "SELECT COUNT(*) FROM products").await
    );
    assert_eq!(scalar(&restored, "SELECT COUNT(*) FROM users").await, 1);
    // The restored admin can still sign in: the password hash travelled too.
    let hash: String = restored
        .call(|c| c.query_row("SELECT password_hash FROM users", [], |r| r.get(0)))
        .await
        .unwrap();
    assert!(hash.starts_with("$argon2id$"));
}

#[tokio::test]
async fn a_backup_never_overwrites_an_older_one() {
    let t = test_app().await;
    let root = t.paths.uploads.parent().unwrap().join("backups");
    backup::run(&t.conn, &root, "20261205-100000", &t.paths)
        .await
        .unwrap();
    let again = backup::run(&t.conn, &root, "20261205-100000", &t.paths).await;
    assert!(matches!(again, Err(BackupError::Exists(_))));
}

#[tokio::test]
async fn backing_up_without_photos_works() {
    let t = test_app().await;
    let root = t.paths.uploads.parent().unwrap().join("backups");
    let report = backup::run(&t.conn, &root, "20261205-110000", &t.paths)
        .await
        .unwrap();
    assert_eq!(report.photo_files, 0);
    assert!(report.dir.join("store.db").exists());
}

#[test]
fn stamps_sort_by_time() {
    let s = backup::stamp_now();
    assert_eq!(s.len(), 15);
    assert_eq!(s.as_bytes()[8], b'-');
}
