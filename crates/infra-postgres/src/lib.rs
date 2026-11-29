//! Concrete PostgreSQL persistence.
//!
//! Queries are plain functions that take a connection or pool, never generic
//! repository traits. Multi-table transactions are composed by the caller with
//! `pool.begin()` and `&mut *tx`, so atomicity is visible at the call site.

pub mod outbox;
pub mod users;

use std::time::Duration;

use sqlx::{PgPool, postgres::PgPoolOptions};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum InfraError {
    #[error("database operation failed: {0}")]
    Database(#[source] sqlx::Error),
    #[error("unique constraint violated: {constraint}")]
    UniqueViolation { constraint: String },
    #[error("stored data violates domain invariants: {0}")]
    CorruptData(String),
}

impl From<sqlx::Error> for InfraError {
    fn from(error: sqlx::Error) -> Self {
        if let sqlx::Error::Database(database_error) = &error
            && database_error.code().as_deref() == Some("23505")
        {
            return Self::UniqueViolation {
                constraint: database_error.constraint().unwrap_or("unknown").to_owned(),
            };
        }

        Self::Database(error)
    }
}

/// Opens a pooled connection to PostgreSQL.
pub async fn connect(database_url: &str, max_connections: u32) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(5))
        .idle_timeout(Duration::from_secs(10 * 60))
        .max_lifetime(Duration::from_secs(30 * 60))
        .test_before_acquire(true)
        .connect(database_url)
        .await
}

/// Applies every migration in `migrations/`, in version order.
pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("../../migrations").run(pool).await
}
