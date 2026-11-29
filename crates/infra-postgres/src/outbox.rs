use shared_kernel::TenantId;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::InfraError;

/// An event waiting to be persisted in the transactional outbox.
#[derive(Debug, Clone)]
pub struct NewOutboxEvent {
    tenant_id: TenantId,
    event_type: String,
    payload: serde_json::Value,
    occurred_at: OffsetDateTime,
}

impl NewOutboxEvent {
    #[must_use]
    pub fn new(
        tenant_id: TenantId,
        event_type: impl Into<String>,
        payload: serde_json::Value,
        occurred_at: OffsetDateTime,
    ) -> Self {
        Self {
            tenant_id,
            event_type: event_type.into(),
            payload,
            occurred_at,
        }
    }
}

/// An event leased by a relay worker.
#[derive(Debug, Clone)]
pub struct ClaimedEvent {
    pub seq: i64,
    pub tenant_id: TenantId,
    pub event_type: String,
    pub payload: serde_json::Value,
    pub attempts: i32,
    /// Fencing token for the lease that claimed this event. Every completion or
    /// failure update must present it, so a worker whose lease expired cannot
    /// overwrite the state of the worker that re-claimed the event.
    pub lease_id: Uuid,
}

#[derive(Debug, Clone, Copy)]
pub struct OutboxStats {
    pub pending: i64,
    pub dead: i64,
    pub oldest_pending_seconds: f64,
}

/// Appends an event inside the caller's transaction, next to the state change
/// that produced it.
pub async fn append(conn: &mut PgConnection, event: &NewOutboxEvent) -> Result<(), InfraError> {
    sqlx::query!(
        r#"
        INSERT INTO outbox (tenant_id, event_type, payload, occurred_at, available_at)
        VALUES ($1, $2, $3, $4, $4)
        "#,
        event.tenant_id.0,
        &event.event_type,
        &event.payload,
        event.occurred_at,
    )
    .execute(conn)
    .await?;

    Ok(())
}

/// Leases up to `limit` due events to `worker_id`.
///
/// Rows locked by another worker are skipped; the lease expires so a crashed
/// worker cannot strand an event. Every claimed row shares one fencing token.
pub async fn claim_due(
    conn: &mut PgConnection,
    worker_id: &str,
    limit: i64,
    lock_seconds: i64,
) -> Result<Vec<ClaimedEvent>, InfraError> {
    let locked_until = OffsetDateTime::now_utc() + time::Duration::seconds(lock_seconds);
    let lease_id = Uuid::new_v4();

    let rows = sqlx::query!(
        r#"
        WITH due AS (
            SELECT seq
            FROM outbox
            WHERE processed_at IS NULL
              AND dead_at IS NULL
              AND available_at <= now()
              AND (locked_until IS NULL OR locked_until < now())
            ORDER BY seq
            LIMIT $1
            FOR UPDATE SKIP LOCKED
        )
        UPDATE outbox AS event
        SET locked_by = $2, locked_until = $3, lease_id = $4
        FROM due
        WHERE event.seq = due.seq
        RETURNING event.seq, event.tenant_id, event.event_type, event.payload,
                  event.attempts, COALESCE(event.lease_id, $4) AS "lease_id!"
        "#,
        limit,
        worker_id,
        locked_until,
        lease_id,
    )
    .fetch_all(conn)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| ClaimedEvent {
            seq: row.seq,
            tenant_id: TenantId::from_uuid(row.tenant_id),
            event_type: row.event_type,
            payload: row.payload,
            attempts: row.attempts,
            lease_id: row.lease_id,
        })
        .collect())
}

/// Marks a leased event as delivered. Returns `false` if the lease was lost.
pub async fn mark_processed(
    conn: &mut PgConnection,
    seq: i64,
    lease_id: Uuid,
) -> Result<bool, InfraError> {
    let result = sqlx::query!(
        r#"
        UPDATE outbox
        SET processed_at = now(), locked_by = NULL, locked_until = NULL,
            lease_id = NULL, last_error = NULL
        WHERE seq = $1 AND lease_id = $2 AND processed_at IS NULL AND dead_at IS NULL
        "#,
        seq,
        lease_id,
    )
    .execute(conn)
    .await?;

    Ok(result.rows_affected() == 1)
}

/// Releases a failed event for a later retry. Returns `false` if the lease was lost.
pub async fn record_failure(
    conn: &mut PgConnection,
    seq: i64,
    lease_id: Uuid,
    error: &str,
    next_attempt_at: OffsetDateTime,
) -> Result<bool, InfraError> {
    let result = sqlx::query!(
        r#"
        UPDATE outbox
        SET attempts = attempts + 1,
            last_error = $3,
            locked_by = NULL,
            locked_until = NULL,
            lease_id = NULL,
            available_at = $4
        WHERE seq = $1 AND lease_id = $2 AND processed_at IS NULL AND dead_at IS NULL
        "#,
        seq,
        lease_id,
        error,
        next_attempt_at,
    )
    .execute(conn)
    .await?;

    Ok(result.rows_affected() == 1)
}

/// Retires an event that cannot succeed. Returns `false` if the lease was lost.
pub async fn mark_dead(
    conn: &mut PgConnection,
    seq: i64,
    lease_id: Uuid,
    error: &str,
) -> Result<bool, InfraError> {
    let result = sqlx::query!(
        r#"
        UPDATE outbox
        SET attempts = attempts + 1,
            last_error = $3,
            dead_at = now(),
            locked_by = NULL,
            locked_until = NULL,
            lease_id = NULL
        WHERE seq = $1 AND lease_id = $2 AND processed_at IS NULL AND dead_at IS NULL
        "#,
        seq,
        lease_id,
        error,
    )
    .execute(conn)
    .await?;

    Ok(result.rows_affected() == 1)
}

/// Queue depth and dead-letter gauges for the metrics endpoint.
pub async fn stats(pool: &PgPool) -> Result<OutboxStats, InfraError> {
    let row = sqlx::query!(
        r#"
        SELECT
            count(*) FILTER (WHERE processed_at IS NULL AND dead_at IS NULL) AS "pending!",
            count(*) FILTER (WHERE dead_at IS NOT NULL) AS "dead!",
            COALESCE(
                EXTRACT(EPOCH FROM now() - min(available_at)
                    FILTER (WHERE processed_at IS NULL AND dead_at IS NULL)),
                0
            )::double precision AS "oldest_pending_seconds!"
        FROM outbox
        "#,
    )
    .fetch_one(pool)
    .await?;

    Ok(OutboxStats {
        pending: row.pending,
        dead: row.dead,
        oldest_pending_seconds: row.oldest_pending_seconds,
    })
}
