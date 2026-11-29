use std::{fmt, str::FromStr};

use email_address::EmailAddress;
use serde::{Deserialize, Serialize};

use crate::UserError;

/// A validated, trimmed, lowercase email address.
///
/// Lowercasing is a deliberate storage policy so a tenant cannot register the
/// same mailbox twice with different casing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Email(String);

impl Email {
    /// Validates and normalizes an address supplied by an untrusted caller.
    pub fn parse(raw: &str) -> Result<Self, UserError> {
        let normalized = raw.trim().to_ascii_lowercase();

        if normalized.is_empty() || !EmailAddress::is_valid(&normalized) {
            return Err(UserError::InvalidEmail);
        }

        Ok(Self(normalized))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Email {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for Email {
    type Err = UserError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl TryFrom<String> for Email {
    type Error = UserError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Email> for String {
    fn from(value: Email) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn normalizes_whitespace_and_case() {
        let email = Email::parse("  Alice@Example.COM  ").unwrap();

        assert_eq!(email.as_str(), "alice@example.com");
        assert_eq!(email.to_string(), "alice@example.com");
    }

    #[test]
    fn rejects_malformed_addresses() {
        for raw in [
            "",
            "   ",
            "not-an-email",
            "a@",
            "@example.com",
            "a b@example.com",
        ] {
            assert_eq!(
                Email::parse(raw),
                Err(UserError::InvalidEmail),
                "input: {raw:?}"
            );
        }
    }

    #[test]
    fn serde_round_trip_keeps_validation() {
        let email = Email::parse("bob@example.com").unwrap();
        let json = serde_json::to_string(&email).unwrap();

        assert_eq!(json, "\"bob@example.com\"");
        assert_eq!(serde_json::from_str::<Email>(&json).unwrap(), email);
        assert!(serde_json::from_str::<Email>("\"invalid\"").is_err());
    }
}
