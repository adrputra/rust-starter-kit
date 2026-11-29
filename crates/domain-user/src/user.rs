use shared_kernel::{TenantId, UserId};
use time::OffsetDateTime;

use crate::{DisplayName, Email};

/// A registered user. Construction is only possible with validated value
/// objects, so persisted rows are re-validated when they are mapped back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    id: UserId,
    tenant_id: TenantId,
    email: Email,
    display_name: DisplayName,
    created_at: OffsetDateTime,
}

impl User {
    #[must_use]
    pub const fn register(
        id: UserId,
        tenant_id: TenantId,
        email: Email,
        display_name: DisplayName,
        created_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            tenant_id,
            email,
            display_name,
            created_at,
        }
    }

    #[must_use]
    pub const fn id(&self) -> UserId {
        self.id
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
    pub fn created_at(&self) -> OffsetDateTime {
        self.created_at
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn register_exposes_constructed_state() {
        let id = UserId::generate();
        let tenant_id = TenantId::generate();
        let email = Email::parse("ada@example.com").unwrap();
        let display_name = DisplayName::parse("Ada").unwrap();
        let created_at = OffsetDateTime::now_utc();

        let user = User::register(
            id,
            tenant_id,
            email.clone(),
            display_name.clone(),
            created_at,
        );

        assert_eq!(user.id(), id);
        assert_eq!(user.tenant_id(), tenant_id);
        assert_eq!(user.email(), &email);
        assert_eq!(user.display_name(), &display_name);
        assert_eq!(user.created_at(), created_at);
    }
}
