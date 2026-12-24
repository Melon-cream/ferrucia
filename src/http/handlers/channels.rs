use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::ok_body;
use crate::models::Channel;

#[laravel::input]
#[validate(anyone)]
pub struct UpdateChannel {
    pub exclude_from_all_logs: bool,
}

pub async fn update(
    mut channel: Channel,
    Valid(form): Valid<UpdateChannel>,
) -> laravel::Result<Json<serde_json::Value>> {
    update!(channel { exclude_from_all_logs: form.exclude_from_all_logs }).await?;

    Ok(Json(ok_body(json!({ "channel": channel }))))
}
