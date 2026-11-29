use serde::{Deserialize, Serialize};
use shared_kernel::{TenantId, UserId};
use time::OffsetDateTime;

use crate::{DisplayName, Email};

/// Emitted when a user is registered. Relayed asynchronously through the outbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserRegistered {
    user_id: UserId,
    tenant_id: TenantId,
    email: Email,
    display_name: DisplayName,
    #[serde(with = "time::serde::rfc3339")]
    occurred_at: OffsetDateTime,
}

impl UserRegistered {
    pub const EVENT_TYPE: &'static str = "user.registered";

    #[must_use]
    pub const fn new(
        user_id: UserId,
        tenant_id: TenantId,
        email: Email,
        display_name: DisplayName,
        occurred_at: OffsetDateTime,
    ) -> Self {
        Self {
            user_id,
            tenant_id,
            email,
            display_name,
            occurred_at,
        }
    }

    #[must_use]
    pub const fn user_id(&self) -> UserId {
        self.user_id
    }

    #[must_use]
    pub const fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }

    #[must_use]
    pub const fn email(&self) -> &Email {
        &self.email
    }

    #[must_use]
    pub const fn display_name(&self) -> &DisplayName {
        &self.display_name
    }

    #[must_use]
    pub fn occurred_at(&self) -> OffsetDateTime {
        self.occurred_at
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn survives_json_round_trip() {
        let event = UserRegistered::new(
            UserId::generate(),
            TenantId::generate(),
            Email::parse("ada@example.com").unwrap(),
            DisplayName::parse("Ada Lovelace").unwrap(),
            OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
        );

        let json = serde_json::to_string(&event).unwrap();
        let decoded: UserRegistered = serde_json::from_str(&json).unwrap();

        assert_eq!(decoded, event);
    }

    #[test]
    fn deserialization_rejects_invalid_email_payloads() {
        let raw = r#"{
            "user_id": "6f1b6f0e-3f0a-4e4e-9a4f-3a4d3f1c2b1a",
            "tenant_id": "6f1b6f0e-3f0a-4e4e-9a4f-3a4d3f1c2b1b",
            "email": "not-an-email",
            "display_name": "Ada",
            "occurred_at": "2026-01-01T00:00:00Z"
        }"#;

        assert!(serde_json::from_str::<UserRegistered>(raw).is_err());
    }
}
