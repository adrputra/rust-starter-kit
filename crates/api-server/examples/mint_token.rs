use std::{env, str::FromStr};

use anyhow::Context;
use shared_kernel::{TenantId, UserId};

/// Development helper that mints a token with the API's HS256 secret:
///
/// ```text
/// cargo run -p api-server --example mint_token -- <user_id> <tenant_id> [ttl_seconds]
/// ```
fn main() -> anyhow::Result<()> {
    api_server::config::load_dotenv()?;

    let mut arguments = env::args().skip(1);
    let usage = "usage: mint_token <user_id> <tenant_id> [ttl_seconds]";
    let user_id = arguments.next().context(usage)?;
    let tenant_id = arguments.next().context(usage)?;
    let ttl_seconds = arguments
        .next()
        .map(|raw| raw.parse::<i64>())
        .transpose()
        .context("ttl_seconds must be an integer")?
        .unwrap_or(3_600);

    let secret = env::var("JWT_SECRET").context("JWT_SECRET must be set")?;
    let issuer = env::var("JWT_ISSUER").context("JWT_ISSUER must be set")?;
    let audience = env::var("JWT_AUDIENCE").context("JWT_AUDIENCE must be set")?;

    let token = api_server::auth::issue_token(
        secret.as_bytes(),
        &issuer,
        &audience,
        UserId::from_str(&user_id).context("user_id must be a UUID")?,
        TenantId::from_str(&tenant_id).context("tenant_id must be a UUID")?,
        ttl_seconds,
    )?;

    println!("{token}");
    Ok(())
}
