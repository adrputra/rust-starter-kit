use thiserror::Error;

/// Business-rule violations raised while building user value objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum UserError {
    #[error("email address is not valid")]
    InvalidEmail,
    #[error("display name must contain 1 to 100 characters and no control characters")]
    InvalidDisplayName,
}
