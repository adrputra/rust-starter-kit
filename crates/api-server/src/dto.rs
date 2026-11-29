use std::str::FromStr;

use domain_user::{DisplayName, Email, User};
use serde::{Deserialize, Serialize};
use shared_kernel::UserId;
use time::OffsetDateTime;

use crate::error::AppError;

/// Incoming HTTP shape. Never used outside this crate's edge.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateUserRequest {
    /// Tenant-unique email address.
    pub email: String,
    /// Human-readable name, 1-100 characters.
    pub display_name: String,
}

/// Validated command passed to business logic.
#[derive(Debug)]
pub struct CreateUserCommand {
    pub email: Email,
    pub display_name: DisplayName,
}

impl TryFrom<CreateUserRequest> for CreateUserCommand {
    type Error = domain_user::UserError;

    fn try_from(request: CreateUserRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            email: Email::parse(&request.email)?,
            display_name: DisplayName::parse(&request.display_name)?,
        })
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct UserResponse {
    #[schema(value_type = String)]
    pub id: UserId,
    pub email: String,
    pub display_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl From<User> for UserResponse {
    fn from(user: User) -> Self {
        Self {
            id: user.id(),
            email: user.email().as_str().to_owned(),
            display_name: user.display_name().as_str().to_owned(),
            created_at: user.created_at(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListUsersQuery {
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ListUsersResponse {
    pub data: Vec<UserResponse>,
    pub next_cursor: Option<String>,
}

/// Opaque keyset cursor: creation timestamp plus user id.
///
/// It is deliberately not part of the domain: the API owns pagination
/// encoding, and the cursor is only meaningful to the persistence query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserCursor {
    pub created_at: OffsetDateTime,
    pub id: UserId,
}

impl UserCursor {
    #[must_use]
    pub fn from_user(user: &User) -> Self {
        Self {
            created_at: user.created_at(),
            id: user.id(),
        }
    }

    #[must_use]
    pub fn encode(self) -> String {
        format!(
            "{}:{}",
            self.created_at.unix_timestamp_nanos() / 1_000,
            self.id
        )
    }

    pub fn parse(raw: &str) -> Result<Self, AppError> {
        let (timestamp, id) = raw
            .split_once(':')
            .ok_or_else(|| AppError::Validation("invalid pagination cursor".to_owned()))?;
        let timestamp_micros = timestamp
            .parse::<i128>()
            .map_err(|_| AppError::Validation("invalid pagination cursor".to_owned()))?;
        let created_at = OffsetDateTime::from_unix_timestamp_nanos(timestamp_micros * 1_000)
            .map_err(|_| AppError::Validation("invalid pagination cursor".to_owned()))?;
        let id = UserId::from_str(id)
            .map_err(|_| AppError::Validation("invalid pagination cursor".to_owned()))?;

        Ok(Self { created_at, id })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn cursor_round_trips() {
        let cursor = UserCursor {
            created_at: OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
            id: UserId::generate(),
        };

        assert_eq!(UserCursor::parse(&cursor.encode()).unwrap(), cursor);
    }

    #[test]
    fn malformed_cursors_are_rejected() {
        for raw in [
            "",
            "garbage",
            "not-a-number:6f1b6f0e-3f0a-4e4e-9a4f-3a4d3f1c2b1a",
            "1:not-a-uuid",
        ] {
            assert!(UserCursor::parse(raw).is_err(), "input: {raw:?}");
        }
    }
}
