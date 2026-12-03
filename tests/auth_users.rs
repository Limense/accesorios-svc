//! `create-user` / `set-password` logic against a real (in-memory) SQLite.

use accesorios_svc::auth::password::{self, RuleError};
use accesorios_svc::auth::repository::{UserError, UserRepository};
use accesorios_svc::auth::{self, AuthError};
use accesorios_svc::db;

async fn repo() -> UserRepository {
    UserRepository::new(db::open(":memory:").await.unwrap())
}

#[tokio::test]
async fn create_user_stores_an_argon2_hash_never_the_password() {
    let users = repo().await;
    let name = auth::create_user(&users, "  Carla  ", "a-long-password-1")
        .await
        .unwrap();
    assert_eq!(name, "carla");

    let stored = users.by_username("carla").await.unwrap().unwrap();
    assert!(stored.password_hash.starts_with("$argon2id$"));
    assert!(!stored.password_hash.contains("a-long-password-1"));
    assert!(password::verify("a-long-password-1", &stored.password_hash));
}

#[tokio::test]
async fn a_second_user_with_the_same_name_is_rejected() {
    let users = repo().await;
    auth::create_user(&users, "carla", "a-long-password-1")
        .await
        .unwrap();
    let err = auth::create_user(&users, "CARLA", "another-long-pass-2")
        .await
        .unwrap_err();
    assert!(
        matches!(err, AuthError::User(UserError::AlreadyExists(_))),
        "{err:?}"
    );
}

#[tokio::test]
async fn weak_input_is_rejected_before_touching_the_database() {
    let users = repo().await;
    let short = auth::create_user(&users, "carla", "short")
        .await
        .unwrap_err();
    assert!(matches!(short, AuthError::Rule(RuleError::PasswordLength)));
    let bad_name = auth::create_user(&users, "no spaces", "a-long-password-1")
        .await
        .unwrap_err();
    assert!(matches!(bad_name, AuthError::Rule(RuleError::Username)));
    assert!(users.by_username("carla").await.unwrap().is_none());
}

#[tokio::test]
async fn set_password_replaces_the_hash_and_needs_an_existing_user() {
    let users = repo().await;
    auth::create_user(&users, "carla", "a-long-password-1")
        .await
        .unwrap();
    auth::set_password(&users, "carla", "brand-new-password-9")
        .await
        .unwrap();

    let stored = users.by_username("carla").await.unwrap().unwrap();
    assert!(password::verify(
        "brand-new-password-9",
        &stored.password_hash
    ));
    assert!(!password::verify(
        "a-long-password-1",
        &stored.password_hash
    ));

    let err = auth::set_password(&users, "ghost", "brand-new-password-9")
        .await
        .unwrap_err();
    assert!(matches!(err, AuthError::User(UserError::NotFound(_))));
}
