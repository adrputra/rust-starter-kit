use std::str::FromStr;

use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use shared_kernel::{TenantId, UserId};
use time::OffsetDateTime;

use crate::{error::AppError, state::AppState};

/// Claims accepted from the identity provider (or the local minting example).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub tid: String,
    pub iat: i64,
    pub exp: i64,
}

#[derive(Clone)]
pub struct JwtValidator {
    secret: Vec<u8>,
    issuer: String,
    audience: String,
    leeway_seconds: u64,
}

impl JwtValidator {
    #[must_use]
    pub fn new(
        secret: impl Into<Vec<u8>>,
        issuer: impl Into<String>,
        audience: impl Into<String>,
        leeway_seconds: u64,
    ) -> Self {
        Self {
            secret: secret.into(),
            issuer: issuer.into(),
            audience: audience.into(),
            leeway_seconds,
        }
    }

    pub fn validate(&self, token: &str) -> Result<Claims, jsonwebtoken::errors::Error> {
        let key = DecodingKey::from_secret(&self.secret);
        let mut validation = Validation::new(Algorithm::HS256);
        validation.validate_exp = true;
        validation.leeway = self.leeway_seconds;
        validation.set_issuer(&[self.issuer.as_str()]);
        validation.set_audience(&[self.audience.as_str()]);
        validation.required_spec_claims.insert("iss".to_owned());
        validation.required_spec_claims.insert("aud".to_owned());

        decode::<Claims>(token, &key, &validation).map(|token_data| token_data.claims)
    }
}

/// Issues an HS256 token. Used by the `mint_token` development example; real
/// deployments receive tokens from an identity provider.
pub fn issue_token(
    secret: &[u8],
    issuer: &str,
    audience: &str,
    user_id: UserId,
    tenant_id: TenantId,
    ttl_seconds: i64,
) -> Result<String, jsonwebtoken::errors::Error> {
    let issued_at = OffsetDateTime::now_utc().unix_timestamp();
    let claims = Claims {
        iss: issuer.to_owned(),
        aud: audience.to_owned(),
        sub: user_id.to_string(),
        tid: tenant_id.to_string(),
        iat: issued_at,
        exp: issued_at.saturating_add(ttl_seconds),
    };

    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret),
    )
}

/// Authenticated principal extracted from the bearer token.
#[derive(Debug, Clone, Copy)]
pub struct AuthUser {
    pub user_id: UserId,
    pub tenant_id: TenantId,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(AppError::Unauthorized)?;

        let claims = state
            .jwt
            .validate(token.trim())
            .map_err(|_| AppError::Unauthorized)?;

        Ok(Self {
            user_id: UserId::from_str(&claims.sub).map_err(|_| AppError::Unauthorized)?,
            tenant_id: TenantId::from_str(&claims.tid).map_err(|_| AppError::Unauthorized)?,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const SECRET: &[u8] = b"test-secret-that-is-at-least-32-bytes";
    const ISSUER: &str = "rust-starter-kit";
    const AUDIENCE: &str = "rust-starter-kit-api";

    fn validator(secret: &[u8]) -> JwtValidator {
        JwtValidator::new(secret.to_vec(), ISSUER, AUDIENCE, 30)
    }

    fn token() -> String {
        issue_token(
            SECRET,
            ISSUER,
            AUDIENCE,
            UserId::generate(),
            TenantId::generate(),
            60,
        )
        .unwrap()
    }

    #[test]
    fn issued_tokens_validate_and_carry_identity() {
        let user_id = UserId::generate();
        let tenant_id = TenantId::generate();
        let token = issue_token(SECRET, ISSUER, AUDIENCE, user_id, tenant_id, 60).unwrap();
        let claims = validator(SECRET).validate(&token).unwrap();

        assert_eq!(claims.iss, ISSUER);
        assert_eq!(claims.aud, AUDIENCE);
        assert_eq!(claims.sub, user_id.to_string());
        assert_eq!(claims.tid, tenant_id.to_string());
    }

    #[test]
    fn tokens_signed_with_another_secret_are_rejected() {
        let token = token();

        assert!(
            validator(b"another-secret-that-is-32-bytes!!")
                .validate(&token)
                .is_err()
        );
    }

    #[test]
    fn tokens_from_another_issuer_are_rejected() {
        let token = issue_token(
            SECRET,
            "another-issuer",
            AUDIENCE,
            UserId::generate(),
            TenantId::generate(),
            60,
        )
        .unwrap();

        assert!(validator(SECRET).validate(&token).is_err());
    }

    #[test]
    fn tokens_for_another_audience_are_rejected() {
        let token = issue_token(
            SECRET,
            ISSUER,
            "another-audience",
            UserId::generate(),
            TenantId::generate(),
            60,
        )
        .unwrap();

        assert!(validator(SECRET).validate(&token).is_err());
    }

    #[test]
    fn expired_tokens_are_rejected() {
        let token = issue_token(
            SECRET,
            ISSUER,
            AUDIENCE,
            UserId::generate(),
            TenantId::generate(),
            -3_600,
        )
        .unwrap();

        assert!(validator(SECRET).validate(&token).is_err());
    }

    #[test]
    fn leeway_allows_recently_expired_tokens() {
        let token = issue_token(
            SECRET,
            ISSUER,
            AUDIENCE,
            UserId::generate(),
            TenantId::generate(),
            -10,
        )
        .unwrap();

        assert!(
            JwtValidator::new(SECRET.to_vec(), ISSUER, AUDIENCE, 30)
                .validate(&token)
                .is_ok()
        );
        assert!(
            JwtValidator::new(SECRET.to_vec(), ISSUER, AUDIENCE, 0)
                .validate(&token)
                .is_err()
        );
    }

    #[test]
    fn tampered_tokens_are_rejected() {
        let token = format!("{}x", token());

        assert!(validator(SECRET).validate(&token).is_err());
    }
}
