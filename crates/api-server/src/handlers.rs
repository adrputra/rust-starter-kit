use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use domain_user::{User, UserRegistered};
use infra_postgres::{
    outbox::{self, NewOutboxEvent},
    users,
};
use shared_kernel::UserId;

use crate::{
    auth::AuthUser,
    dto::{
        CreateUserCommand, CreateUserRequest, ListUsersQuery, ListUsersResponse, UserCursor,
        UserResponse,
    },
    error::{AppError, ErrorResponse},
    state::AppState,
};

pub async fn healthz() -> &'static str {
    "ok"
}

#[tracing::instrument(skip_all)]
pub async fn readyz(State(state): State<AppState>) -> Result<&'static str, AppError> {
    sqlx::query_scalar!("SELECT 1")
        .fetch_one(&state.pool)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "database readiness check failed");
            AppError::Unavailable
        })?;

    Ok("ok")
}

/// Prometheus scrape endpoint. Updates outbox gauges from the database first.
#[tracing::instrument(skip_all)]
pub async fn metrics_endpoint(State(state): State<AppState>) -> Result<String, AppError> {
    let handle = state.metrics.as_ref().ok_or(AppError::Unavailable)?;
    let stats = outbox::stats(&state.pool).await?;

    metrics::gauge!("outbox_pending_events").set(stats.pending as f64);
    metrics::gauge!("outbox_dead_events").set(stats.dead as f64);
    metrics::gauge!("outbox_oldest_pending_age_seconds").set(stats.oldest_pending_seconds);

    Ok(handle.render())
}

/// Creates a user and appends the welcome-email event in one transaction.
#[utoipa::path(
    post,
    path = "/v1/users",
    request_body = CreateUserRequest,
    responses(
        (status = 201, description = "User created", body = UserResponse),
        (status = 400, description = "Validation failed", body = ErrorResponse),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 409, description = "Email already exists in this tenant", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
#[tracing::instrument(skip_all, fields(tenant_id = %auth.tenant_id))]
pub async fn create_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(request): Json<CreateUserRequest>,
) -> Result<(StatusCode, Json<UserResponse>), AppError> {
    let command = CreateUserCommand::try_from(request)?;
    let now = state.clock.now();
    let user = User::register(
        UserId::generate(),
        auth.tenant_id,
        command.email,
        command.display_name,
        now,
    );
    let event = UserRegistered::new(
        user.id(),
        user.tenant_id(),
        user.email().clone(),
        user.display_name().clone(),
        now,
    );

    let mut transaction = state.pool.begin().await?;
    users::insert(&mut transaction, &user).await?;
    outbox::append(
        &mut transaction,
        &NewOutboxEvent::new(
            auth.tenant_id,
            UserRegistered::EVENT_TYPE,
            serde_json::to_value(&event)?,
            now,
        ),
    )
    .await?;
    transaction.commit().await?;

    Ok((StatusCode::CREATED, Json(UserResponse::from(user))))
}

#[utoipa::path(
    get,
    path = "/v1/users",
    params(
        ("limit" = Option<u32>, Query, description = "Page size, 1-100. Defaults to 20."),
        ("cursor" = Option<String>, Query, description = "Opaque cursor from the previous page.")
    ),
    responses(
        (status = 200, description = "Users ordered newest-first", body = ListUsersResponse),
        (status = 400, description = "Invalid pagination parameters", body = ErrorResponse),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
#[tracing::instrument(skip_all, fields(tenant_id = %auth.tenant_id))]
pub async fn list_users(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListUsersQuery>,
) -> Result<Json<ListUsersResponse>, AppError> {
    let limit = query.limit.unwrap_or(20);
    if !(1..=100).contains(&limit) {
        return Err(AppError::Validation(
            "limit must be between 1 and 100".to_owned(),
        ));
    }

    let cursor = query.cursor.as_deref().map(UserCursor::parse).transpose()?;
    let mut rows = users::list(
        &state.pool,
        auth.tenant_id,
        cursor.map(|cursor| (cursor.created_at, cursor.id)),
        i64::from(limit) + 1,
    )
    .await?;

    let next_cursor = if rows.len() > usize::try_from(limit).unwrap_or(usize::MAX) {
        rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        rows.last()
            .map(UserCursor::from_user)
            .map(UserCursor::encode)
    } else {
        None
    };

    Ok(Json(ListUsersResponse {
        data: rows.into_iter().map(UserResponse::from).collect(),
        next_cursor,
    }))
}

#[utoipa::path(
    get,
    path = "/v1/users/{user_id}",
    params(("user_id" = String, Path, description = "User identifier (UUID)")),
    responses(
        (status = 200, description = "User found", body = UserResponse),
        (status = 401, description = "Missing or invalid token", body = ErrorResponse),
        (status = 404, description = "User not found in this tenant", body = ErrorResponse)
    ),
    security(("bearer_auth" = []))
)]
#[tracing::instrument(skip_all, fields(tenant_id = %auth.tenant_id))]
pub async fn get_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(user_id): Path<UserId>,
) -> Result<Json<UserResponse>, AppError> {
    let user = users::find_by_id(&state.pool, auth.tenant_id, user_id)
        .await?
        .ok_or(AppError::NotFound)?;

    Ok(Json(UserResponse::from(user)))
}
