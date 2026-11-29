use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::UserError;

const MAX_CHARACTERS: usize = 100;

/// A trimmed, human-readable name with a bounded length.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DisplayName(String);

impl DisplayName {
    pub fn parse(raw: &str) -> Result<Self, UserError> {
        let trimmed = raw.trim();

        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_CHARACTERS
            || trimmed.chars().any(char::is_control)
        {
            return Err(UserError::InvalidDisplayName);
        }

        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DisplayName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for DisplayName {
    type Err = UserError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl TryFrom<String> for DisplayName {
    type Error = UserError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<DisplayName> for String {
    fn from(value: DisplayName) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn trims_surrounding_whitespace() {
        let name = DisplayName::parse("  Ada Lovelace  ").unwrap();

        assert_eq!(name.as_str(), "Ada Lovelace");
    }

    #[test]
    fn rejects_empty_and_overlong_names() {
        assert_eq!(
            DisplayName::parse("   "),
            Err(UserError::InvalidDisplayName)
        );
        assert_eq!(
            DisplayName::parse(&"a".repeat(MAX_CHARACTERS + 1)),
            Err(UserError::InvalidDisplayName)
        );
        assert!(DisplayName::parse(&"a".repeat(MAX_CHARACTERS)).is_ok());
    }

    #[test]
    fn rejects_control_characters() {
        assert_eq!(
            DisplayName::parse("Ada\nLovelace"),
            Err(UserError::InvalidDisplayName)
        );
    }
}
