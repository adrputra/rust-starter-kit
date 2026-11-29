#![allow(clippy::unwrap_used)]

use domain_user::{DisplayName, Email, User};
use infra_postgres::{InfraError, users};
use shared_kernel::{TenantId, UserId};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

fn new_user_at(tenant_id: TenantId, email: &str, created_at: OffsetDateTime) -> User {
    User::register(
        UserId::generate(),
        tenant_id,
        Email::parse(email).unwrap(),
        DisplayName::parse("Ada Lovelace").unwrap(),
        created_at,
    )
}

fn new_user(tenant_id: TenantId, email: &str) -> User {
    new_user_at(
        tenant_id,
        email,
        OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
    )
}

#[sqlx::test(migrations = "../../migrations")]
async fn insert_and_fetch_round_trip(pool: PgPool) {
    let tenant_id = TenantId::generate();
    let user = new_user(tenant_id, "ada@example.com");

    let mut conn = pool.acquire().await.unwrap();
    users::insert(&mut conn, &user).await.unwrap();
    drop(conn);

    let fetched = users::find_by_id(&pool, tenant_id, user.id())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(fetched, user);
}

#[sqlx::test(migrations = "../../migrations")]
async fn users_are_invisible_to_other_tenants(pool: PgPool) {
    let owner = TenantId::generate();
    let stranger = TenantId::generate();
    let user = new_user(owner, "ada@example.com");

    let mut conn = pool.acquire().await.unwrap();
    users::insert(&mut conn, &user).await.unwrap();
    drop(conn);

    let fetched = users::find_by_id(&pool, stranger, user.id()).await.unwrap();

    assert!(fetched.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
async fn duplicate_email_in_tenant_is_reported_as_conflict(pool: PgPool) {
    let tenant_id = TenantId::generate();
    let first = new_user(tenant_id, "ada@example.com");
    let second = new_user(tenant_id, "ada@example.com");

    let mut conn = pool.acquire().await.unwrap();
    users::insert(&mut conn, &first).await.unwrap();
    let error = users::insert(&mut conn, &second).await.unwrap_err();

    assert!(matches!(error, InfraError::UniqueViolation { .. }));
}

#[sqlx::test(migrations = "../../migrations")]
async fn same_email_is_allowed_in_different_tenants(pool: PgPool) {
    let first = new_user(TenantId::generate(), "shared@example.com");
    let second = new_user(TenantId::generate(), "shared@example.com");

    let mut conn = pool.acquire().await.unwrap();
    users::insert(&mut conn, &first).await.unwrap();
    users::insert(&mut conn, &second).await.unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
async fn lists_users_newest_first_with_tenant_scope(pool: PgPool) {
    let tenant_id = TenantId::generate();
    let other_tenant = TenantId::generate();
    let base = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
    let first = new_user_at(tenant_id, "first@example.com", base);
    let second = new_user_at(tenant_id, "second@example.com", base + Duration::seconds(1));
    let third = new_user_at(tenant_id, "third@example.com", base + Duration::seconds(2));
    let stranger = new_user_at(
        other_tenant,
        "stranger@example.com",
        base + Duration::seconds(3),
    );

    let mut conn = pool.acquire().await.unwrap();
    for user in [&first, &second, &third, &stranger] {
        users::insert(&mut conn, user).await.unwrap();
    }
    drop(conn);

    let page = users::list(&pool, tenant_id, None, 2).await.unwrap();
    assert_eq!(
        page.iter()
            .map(|user| user.email().as_str())
            .collect::<Vec<_>>(),
        vec!["third@example.com", "second@example.com"]
    );

    let after = (page[1].created_at(), page[1].id());
    let next = users::list(&pool, tenant_id, Some(after), 2).await.unwrap();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].email().as_str(), "first@example.com");
}
