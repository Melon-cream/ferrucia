use laravel::console::{Console, command};
use laravel::container::Inject;

use crate::auth;
use crate::services::irc_manager::IrcManager;

/// Create the API token when none is set: store its hash and print the token once.
#[command("token:generate")]
pub async fn generate_token(manager: Inject<IrcManager>, console: &mut Console) -> laravel::Result<u8> {
    if auth::stored_hash().await?.is_some() {
        console.error("An API token is already set. Use token:rotate to replace it.");
        return Ok(1);
    }

    if auth::migrate_env_token(manager.env_token()).await? {
        console.info("Moved IRC_TOKEN into the database. Remove IRC_TOKEN from the environment.");
        return Ok(0);
    }

    issue(console, auth::store_hash).await
}

/// Replace the API token: the previous token stops working at once. Prints the new token once.
#[command("token:rotate")]
pub async fn rotate_token(console: &mut Console) -> laravel::Result<u8> {
    issue(console, auth::replace_hash).await
}

async fn issue<F, Fut>(console: &mut Console, save: F) -> laravel::Result<u8>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = laravel::Result<()>>,
{
    let token = match auth::generate() {
        Ok(token) => token,
        Err(error) => {
            console.error(error);
            return Ok(1);
        }
    };

    save(auth::hash(&token)).await?;
    console.line(token);
    console.info("Store this token now; it is not shown again.");
    Ok(0)
}
