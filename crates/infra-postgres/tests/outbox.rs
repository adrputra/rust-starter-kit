#![allow(clippy::unwrap_used)]

use infra_postgres::outbox::{self, NewOutboxEvent};
use serde_json::json;
use shared_kernel::TenantId;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

fn event(tenant_id: TenantId) -> NewOutboxEvent {
    NewOutboxEvent::new(
        tenant_id,
        "user.registered",
        json!({ "email": "ada@example.com" }),
        OffsetDateTime::now_utc(),
    )
}

#[sqlx::test(migrations = "../../migrations")]
async fn append_claim_and_complete(pool: PgPool) {
    let tenant_id = TenantId::generate();
    let mut conn = pool.acquire().await.unwrap();

    outbox::append(&mut conn, &event(tenant_id)).await.unwrap();

    let claimed = outbox::claim_due(&mut conn, "worker-a", 10, 60)
        .await
        .unwrap();

    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].tenant_id, tenant_id);
    assert_eq!(claimed[0].event_type, "user.registered");
    assert_eq!(claimed[0].payload, json!({ "email": "ada@example.com" }));
    assert_eq!(claimed[0].attempts, 0);

    outbox::mark_processed(&mut conn, claimed[0].seq, claimed[0].lease_id)
        .await
        .unwrap();

    let claimed_again = outbox::claim_due(&mut conn, "worker-a", 10, 60)
        .await
        .unwrap();
    assert!(claimed_again.is_empty());
    assert_eq!(outbox::stats(&pool).await.unwrap().pending, 0);
}

#[sqlx::test(migrations = "../../migrations")]
async fn failed_event_waits_for_its_next_attempt(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    outbox::append(&mut conn, &event(TenantId::generate()))
        .await
        .unwrap();
    let claimed = outbox::claim_due(&mut conn, "worker-a", 10, 60)
        .await
        .unwrap();

    outbox::record_failure(
        &mut conn,
        claimed[0].seq,
        claimed[0].lease_id,
        "smtp transport failed",
        OffsetDateTime::now_utc() + Duration::seconds(60),
    )
    .await
    .unwrap();

    let claimed_too_early = outbox::claim_due(&mut conn, "worker-b", 10, 60)
        .await
        .unwrap();
    assert!(claimed_too_early.is_empty());

    // Simulate the retry backoff elapsing without sleeping in the test.
    sqlx::query!(
        "UPDATE outbox SET available_at = now() - interval '1 second' WHERE seq = $1",
        claimed[0].seq,
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    let claimed_now = outbox::claim_due(&mut conn, "worker-b", 10, 60)
        .await
        .unwrap();
    assert_eq!(claimed_now.len(), 1);
    assert_eq!(claimed_now[0].attempts, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn dead_events_are_never_claimed(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    outbox::append(&mut conn, &event(TenantId::generate()))
        .await
        .unwrap();
    let claimed = outbox::claim_due(&mut conn, "worker-a", 10, 60)
        .await
        .unwrap();

    outbox::mark_dead(
        &mut conn,
        claimed[0].seq,
        claimed[0].lease_id,
        "unsupported event type",
    )
    .await
    .unwrap();

    assert!(
        outbox::claim_due(&mut conn, "worker-b", 10, 60)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(outbox::stats(&pool).await.unwrap().pending, 0);
}

#[sqlx::test(migrations = "../../migrations")]
async fn leases_are_exclusive_between_workers(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    outbox::append(&mut conn, &event(TenantId::generate()))
        .await
        .unwrap();

    let first_worker = outbox::claim_due(&mut conn, "worker-a", 10, 60)
        .await
        .unwrap();
    let second_worker = outbox::claim_due(&mut conn, "worker-b", 10, 60)
        .await
        .unwrap();

    assert_eq!(first_worker.len(), 1);
    assert!(second_worker.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn expired_lease_cannot_complete_the_new_owners_event(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    outbox::append(&mut conn, &event(TenantId::generate()))
        .await
        .unwrap();

    let first = outbox::claim_due(&mut conn, "worker-a", 10, 60)
        .await
        .unwrap();
    sqlx::query!(
        "UPDATE outbox SET locked_until = now() - interval '1 second' WHERE seq = $1",
        first[0].seq,
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    let second = outbox::claim_due(&mut conn, "worker-b", 10, 60)
        .await
        .unwrap();

    assert_eq!(second.len(), 1);
    assert_ne!(first[0].lease_id, second[0].lease_id);
    assert!(
        !outbox::mark_processed(&mut conn, first[0].seq, first[0].lease_id)
            .await
            .unwrap()
    );
    assert!(
        outbox::mark_processed(&mut conn, second[0].seq, second[0].lease_id)
            .await
            .unwrap()
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn stats_report_pending_and_dead_events(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    outbox::append(&mut conn, &event(TenantId::generate()))
        .await
        .unwrap();
    outbox::append(&mut conn, &event(TenantId::generate()))
        .await
        .unwrap();

    let claimed = outbox::claim_due(&mut conn, "worker-a", 10, 60)
        .await
        .unwrap();
    outbox::mark_dead(
        &mut conn,
        claimed[0].seq,
        claimed[0].lease_id,
        "unsupported event type",
    )
    .await
    .unwrap();

    let stats = outbox::stats(&pool).await.unwrap();
    assert_eq!(stats.pending, 1);
    assert_eq!(stats.dead, 1);
    assert!(stats.oldest_pending_seconds >= 0.0);
}
