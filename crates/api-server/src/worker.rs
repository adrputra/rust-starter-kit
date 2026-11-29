use std::{sync::Arc, time::Duration};

use domain_user::{EmailMessage, EmailSender, UserRegistered};
use infra_postgres::outbox::{self, ClaimedEvent};
use sqlx::PgPool;
use time::{Duration as TimeDuration, OffsetDateTime};
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

/// Small batches and a long lease keep the worker from claiming more work than
/// it can finish before the lease expires. The SMTP adapter is bounded by
/// `SMTP_TIMEOUT_SECONDS`, and the lease is larger than the worst-case batch.
const BATCH_SIZE: i64 = 4;
const LOCK_SECONDS: i64 = 120;

#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub worker_id: String,
    pub poll_interval: Duration,
    pub max_attempts: i32,
}

/// Relays transactional-outbox rows to the domain [`EmailSender`] port.
///
/// Delivery is at-least-once: a lease is committed before the SMTP call, so a
/// crash after sending and before marking can produce a duplicate. Keep email
/// handlers idempotent. Every update presents the lease's fencing token, so a
/// worker that lost its lease cannot overwrite the new owner's state.
pub async fn run(
    pool: PgPool,
    email_sender: Arc<dyn EmailSender>,
    config: WorkerConfig,
    shutdown: CancellationToken,
) {
    info!(worker_id = %config.worker_id, "outbox worker started");

    loop {
        if shutdown.is_cancelled() {
            break;
        }

        match tick(&pool, email_sender.as_ref(), &config).await {
            Ok(0) => {
                if wait_or_shutdown(&shutdown, config.poll_interval).await {
                    break;
                }
            }
            Ok(_) => {}
            Err(error) => {
                error!(%error, "outbox poll failed");
                if wait_or_shutdown(&shutdown, config.poll_interval).await {
                    break;
                }
            }
        }
    }

    info!(worker_id = %config.worker_id, "outbox worker stopped");
}

async fn tick(
    pool: &PgPool,
    email_sender: &dyn EmailSender,
    config: &WorkerConfig,
) -> anyhow::Result<usize> {
    let mut transaction = pool.begin().await?;
    let events = outbox::claim_due(
        &mut transaction,
        &config.worker_id,
        BATCH_SIZE,
        LOCK_SECONDS,
    )
    .await?;
    transaction.commit().await?;

    let claimed = events.len();

    for event in events {
        if let Err(error) = handle_event(pool, email_sender, config, event).await {
            error!(%error, "outbox event handling failed");
        }
    }

    Ok(claimed)
}

async fn handle_event(
    pool: &PgPool,
    email_sender: &dyn EmailSender,
    config: &WorkerConfig,
    event: ClaimedEvent,
) -> anyhow::Result<()> {
    let seq = event.seq;
    let lease_id = event.lease_id;
    let attempts = event.attempts.saturating_add(1);
    let event_type = event.event_type.clone();

    match deliver(email_sender, event).await {
        Ok(()) => {
            if mark_processed(pool, seq, lease_id).await? {
                metrics::counter!(
                    "outbox_events_processed_total",
                    "event_type" => event_type.clone()
                )
                .increment(1);
                info!(seq, event_type = %event_type, "outbox event delivered");
            } else {
                warn!(
                    seq,
                    event_type = %event_type,
                    "outbox lease lost before completion; another worker owns the event"
                );
            }
        }
        Err(failure) => {
            if failure.is_permanent() || attempts >= config.max_attempts {
                if mark_dead(pool, seq, lease_id, failure.message()).await? {
                    metrics::counter!(
                        "outbox_events_dead_total",
                        "event_type" => event_type.clone()
                    )
                    .increment(1);
                    warn!(
                        seq,
                        event_type = %event_type,
                        attempts,
                        "outbox event retired"
                    );
                } else {
                    warn!(seq, event_type = %event_type, "outbox lease lost while retiring event");
                }
            } else {
                let backoff = backoff_seconds(attempts, seq);
                let next_attempt_at = OffsetDateTime::now_utc() + TimeDuration::seconds(backoff);
                if mark_retry(pool, seq, lease_id, failure.message(), next_attempt_at).await? {
                    metrics::counter!(
                        "outbox_events_retried_total",
                        "event_type" => event_type.clone()
                    )
                    .increment(1);
                    warn!(
                        seq,
                        event_type = %event_type,
                        attempts,
                        backoff_seconds = backoff,
                        "outbox event scheduled for retry"
                    );
                } else {
                    warn!(seq, event_type = %event_type, "outbox lease lost while rescheduling event");
                }
            }
        }
    }

    Ok(())
}

async fn deliver(email_sender: &dyn EmailSender, event: ClaimedEvent) -> Result<(), Failure> {
    if event.event_type != UserRegistered::EVENT_TYPE {
        return Err(Failure::permanent(format!(
            "unsupported event type: {}",
            event.event_type
        )));
    }

    let registered: UserRegistered = serde_json::from_value(event.payload)
        .map_err(|error| Failure::permanent(format!("invalid user.registered payload: {error}")))?;

    let message = EmailMessage::new(
        registered.email().clone(),
        "Welcome to the starter kit",
        format!(
            "Hi {},\n\nYour account is ready.\n",
            registered.display_name().as_str()
        ),
    );

    email_sender.send(&message).await.map_err(|error| {
        if error.is_permanent() {
            Failure::permanent(format!("email delivery rejected: {error}"))
        } else {
            Failure::retryable(format!("email delivery failed: {error}"))
        }
    })
}

async fn mark_processed(pool: &PgPool, seq: i64, lease_id: uuid::Uuid) -> anyhow::Result<bool> {
    let mut transaction = pool.begin().await?;
    let updated = outbox::mark_processed(&mut transaction, seq, lease_id).await?;
    transaction.commit().await?;
    Ok(updated)
}

async fn mark_retry(
    pool: &PgPool,
    seq: i64,
    lease_id: uuid::Uuid,
    error: &str,
    next_attempt_at: OffsetDateTime,
) -> anyhow::Result<bool> {
    let mut transaction = pool.begin().await?;
    let updated =
        outbox::record_failure(&mut transaction, seq, lease_id, error, next_attempt_at).await?;
    transaction.commit().await?;
    Ok(updated)
}

async fn mark_dead(
    pool: &PgPool,
    seq: i64,
    lease_id: uuid::Uuid,
    error: &str,
) -> anyhow::Result<bool> {
    let mut transaction = pool.begin().await?;
    let updated = outbox::mark_dead(&mut transaction, seq, lease_id, error).await?;
    transaction.commit().await?;
    Ok(updated)
}

/// Exponential backoff in seconds with a small deterministic jitter, capped at
/// five minutes.
fn backoff_seconds(attempts: i32, seq: i64) -> i64 {
    let exponent = attempts.clamp(1, 10) as u32;
    let base = (1_i64 << exponent).min(300);
    (base + seq.rem_euclid(5)).min(300)
}

async fn wait_or_shutdown(shutdown: &CancellationToken, duration: Duration) -> bool {
    tokio::select! {
        () = sleep(duration) => false,
        () = shutdown.cancelled() => true,
    }
}

#[derive(Debug)]
struct Failure {
    permanent: bool,
    message: String,
}

impl Failure {
    fn permanent(message: impl Into<String>) -> Self {
        Self {
            permanent: true,
            message: message.into(),
        }
    }

    fn retryable(message: impl Into<String>) -> Self {
        Self {
            permanent: false,
            message: message.into(),
        }
    }

    const fn is_permanent(&self) -> bool {
        self.permanent
    }

    fn message(&self) -> &str {
        &self.message
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Mutex;

    use async_trait::async_trait;
    use domain_user::{DisplayName, Email, EmailSenderError};
    use serde_json::json;
    use shared_kernel::{TenantId, UserId};

    use super::*;

    #[derive(Default)]
    struct RecordingSender {
        sent: Mutex<Vec<EmailMessage>>,
    }

    #[async_trait]
    impl EmailSender for RecordingSender {
        async fn send(&self, message: &EmailMessage) -> Result<(), EmailSenderError> {
            self.sent.lock().unwrap().push(message.clone());
            Ok(())
        }
    }

    fn event(event_type: &str, payload: serde_json::Value) -> ClaimedEvent {
        ClaimedEvent {
            seq: 1,
            tenant_id: TenantId::generate(),
            event_type: event_type.to_owned(),
            payload,
            attempts: 0,
            lease_id: uuid::Uuid::new_v4(),
        }
    }

    #[tokio::test]
    async fn routes_user_registered_to_welcome_email() {
        let sender = RecordingSender::default();
        let registered = UserRegistered::new(
            UserId::generate(),
            TenantId::generate(),
            Email::parse("ada@example.com").unwrap(),
            DisplayName::parse("Ada").unwrap(),
            OffsetDateTime::now_utc(),
        );

        deliver(
            &sender,
            event(
                UserRegistered::EVENT_TYPE,
                serde_json::to_value(&registered).unwrap(),
            ),
        )
        .await
        .unwrap();

        let sent = sender.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to(), registered.email());
        assert!(sent[0].body().contains("Ada"));
    }

    #[tokio::test]
    async fn unknown_event_types_are_permanent_failures() {
        let sender = RecordingSender::default();

        let failure = deliver(&sender, event("unknown.event", json!({})))
            .await
            .unwrap_err();

        assert!(failure.is_permanent());
    }

    #[tokio::test]
    async fn malformed_payloads_are_permanent_failures() {
        let sender = RecordingSender::default();

        let failure = deliver(&sender, event(UserRegistered::EVENT_TYPE, json!({})))
            .await
            .unwrap_err();

        assert!(failure.is_permanent());
    }

    #[test]
    fn backoff_grows_then_caps_and_jitters() {
        assert_eq!(backoff_seconds(1, 0), 2);
        assert_eq!(backoff_seconds(1, 4), 6);
        assert_eq!(backoff_seconds(5, 0), 32);
        assert_eq!(backoff_seconds(10, 0), 300);
        assert_eq!(backoff_seconds(50, 0), 300);
    }
}
