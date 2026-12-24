use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::model::{create, update};

use crate::models::ApiToken;

/// Length in bytes of a generated API token (spec §12.1: 32 random bytes, base64url, ~43 chars).
pub const TOKEN_BYTES: usize = 32;

/// Generates a random API token: 32 bytes from the OS CSPRNG, base64url without padding.
pub fn generate() -> Result<String, String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "the operating system could not provide random bytes".to_owned())?;

    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The token as stored for verification: SHA-256, hex encoded (spec §12.1 / §16.1).
pub fn hash(token: &str) -> String {
    use sha2::{Digest, Sha256};

    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Compares the hash of `provided` with a stored hash in constant time.
pub fn matches_hash(expected_hash: &str, provided: &str) -> bool {
    constant_time_eq(hash(provided).as_bytes(), expected_hash.as_bytes())
}

pub async fn stored_hash() -> laravel::Result<Option<String>> {
    Ok(ApiToken::query()
        .order_by(ApiToken::id)
        .first()
        .await?
        .map(|row| row.token_hash))
}

pub async fn store_hash(token_hash: String) -> laravel::Result<()> {
    create!(ApiToken { token_hash }).await?;
    Ok(())
}

/// Replaces every stored hash, so the previous token stops matching on the next request.
pub async fn replace_hash(token_hash: String) -> laravel::Result<()> {
    if stored_hash().await?.is_none() {
        return store_hash(token_hash).await;
    }
    update!(ApiToken::query() { token_hash: token_hash }).await?;
    Ok(())
}

/// Moves a legacy `IRC_TOKEN` into the database as a hash when no hash is stored yet. Returns
/// whether a hash was written.
pub async fn migrate_env_token(env_token: Option<&str>) -> laravel::Result<bool> {
    let Some(token) = env_token else {
        return Ok(false);
    };
    if stored_hash().await?.is_some() {
        return Ok(false);
    }
    store_hash(hash(token)).await?;
    Ok(true)
}

/// The hash a presented token must match: the stored hash first, then the hash of the legacy
/// `IRC_TOKEN`, which is moved into the database on the way. A failed move only logs a warning.
/// When the database cannot be read nothing matches, so a rotated token cannot come back through
/// the env fallback.
pub async fn expected_hash(env_token: Option<&str>) -> Option<String> {
    match stored_hash().await {
        Ok(Some(stored)) => return Some(stored),
        Ok(None) => {}
        Err(error) => {
            tracing::warn!(error = %error, "could not read the API token hash from the database");
            return None;
        }
    }

    let legacy = hash(env_token?);
    if let Err(error) = store_hash(legacy.clone()).await {
        tracing::warn!(error = %error, "could not move IRC_TOKEN into the database; using it from the environment");
    }
    Some(legacy)
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }

    diff == 0
}
