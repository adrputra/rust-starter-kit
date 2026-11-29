use domain_user::{DisplayName, Email, User};
use shared_kernel::{TenantId, UserId};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::InfraError;

#[derive(Debug)]
struct UserRow {
    id: Uuid,
    tenant_id: Uuid,
    email: String,
    display_name: String,
    created_at: OffsetDateTime,
}

impl TryFrom<UserRow> for User {
    type Error = InfraError;

    fn try_from(row: UserRow) -> Result<Self, Self::Error> {
        let email =
            Email::parse(&row.email).map_err(|error| InfraError::CorruptData(error.to_string()))?;
        let display_name = DisplayName::parse(&row.display_name)
            .map_err(|error| InfraError::CorruptData(error.to_string()))?;

        Ok(User::register(
            UserId::from_uuid(row.id),
            TenantId::from_uuid(row.tenant_id),
            email,
            display_name,
            row.created_at,
        ))
    }
}

/// Inserts a user inside the caller's transaction.
pub async fn insert(conn: &mut PgConnection, user: &User) -> Result<(), InfraError> {
    sqlx::query!(
        r#"
        INSERT INTO users (id, tenant_id, email, display_name, created_at)
        VALUES ($1, $2, $3, $4, $5)
        "#,
        user.id().0,
        user.tenant_id().0,
        user.email().as_str(),
        user.display_name().as_str(),
        user.created_at(),
    )
    .execute(conn)
    .await?;

    Ok(())
}

/// Reads a single user, always scoped to the caller's tenant.
pub async fn find_by_id(
    pool: &PgPool,
    tenant_id: TenantId,
    id: UserId,
) -> Result<Option<User>, InfraError> {
    let row = sqlx::query_as!(
        UserRow,
        r#"
        SELECT id, tenant_id, email, display_name, created_at
        FROM users
        WHERE tenant_id = $1 AND id = $2
        "#,
        tenant_id.0,
        id.0,
    )
    .fetch_optional(pool)
    .await?;

    row.map(User::try_from).transpose()
}

/// Lists users newest-first, optionally after a keyset cursor.
///
/// The caller fetches `limit + 1` rows to detect whether another page exists.
pub async fn list(
    pool: &PgPool,
    tenant_id: TenantId,
    after: Option<(OffsetDateTime, UserId)>,
    limit: i64,
) -> Result<Vec<User>, InfraError> {
    let rows = match after {
        Some((created_at, id)) => {
            sqlx::query_as!(
                UserRow,
                r#"
                SELECT id, tenant_id, email, display_name, created_at
                FROM users
                WHERE tenant_id = $1 AND (created_at, id) < ($2, $3)
                ORDER BY created_at DESC, id DESC
                LIMIT $4
                "#,
                tenant_id.0,
                created_at,
                id.0,
                limit,
            )
            .fetch_all(pool)
            .await?
        }
        None => {
            sqlx::query_as!(
                UserRow,
                r#"
                SELECT id, tenant_id, email, display_name, created_at
                FROM users
                WHERE tenant_id = $1
                ORDER BY created_at DESC, id DESC
                LIMIT $2
                "#,
                tenant_id.0,
                limit,
            )
            .fetch_all(pool)
            .await?
        }
    };

    rows.into_iter().map(User::try_from).collect()
}
