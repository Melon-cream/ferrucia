use laravel::console::{Console, command};

use crate::push::vapid::VapidKeys;

/// Print a new VAPID key pair for VAPID_PUBLIC_KEY / VAPID_PRIVATE_KEY. Not needed normally: without
/// them the server keeps a generated pair in vapid.key beside the database.
#[command("push:generate-vapid")]
pub async fn generate_vapid(console: &mut Console) {
    match VapidKeys::generate() {
        Ok((public, private)) => {
            console.line(format!("VAPID_PUBLIC_KEY={public}"));
            console.line(format!("VAPID_PRIVATE_KEY={private}"));
        }
        Err(error) => {
            console.error(format!("could not generate VAPID keys: {error}"));
        }
    }
}
