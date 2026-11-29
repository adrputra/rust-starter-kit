use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use domain_user::UserError;
use infra_postgres::InfraError;
use serde::Serialize;

/// Unified API error. HTTP semantics exist only at this edge.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Validation(String),
    #[error("authentication is required")]
    Unauthorized,
    #[error("resource not found")]
    NotFound,
    #[error("{0}")]
    Conflict(String),
    #[error("service unavailable")]
    Unavailable,
    #[error(transparent)]
    Infra(InfraError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<UserError> for AppError {
    fn from(error: UserError) -> Self {
        Self::Validation(error.to_string())
    }
}

impl From<InfraError> for AppError {
    fn from(error: InfraError) -> Self {
        match error {
            InfraError::UniqueViolation { .. } => {
                Self::Conflict("resource already exists".to_owned())
            }
            other => Self::Infra(other),
        }
    }
}

impl From<sqlx::Error> for AppError {
    fn from(error: sqlx::Error) -> Self {
        Self::from(InfraError::from(error))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(error: serde_json::Error) -> Self {
        Self::Internal(error.into())
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ErrorResponse {
    pub error: ErrorBody,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Self::Validation(_) => (StatusCode::BAD_REQUEST, "validation_error"),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
            Self::Infra(_) | Self::Internal(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
            }
        };

        let message = match &self {
            Self::Validation(message) | Self::Conflict(message) => message.clone(),
            Self::Unauthorized => "authentication is required".to_owned(),
            Self::NotFound => "resource not found".to_owned(),
            Self::Unavailable => "service unavailable".to_owned(),
            Self::Infra(_) | Self::Internal(_) => {
                tracing::error!(error = %self, "request failed");
                "internal server error".to_owned()
            }
        };

        (
            status,
            Json(ErrorResponse {
                error: ErrorBody {
                    code: code.to_owned(),
                    message,
                },
            }),
        )
            .into_response()
    }
}
