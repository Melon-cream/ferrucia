use laravel::container::Inject;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::{error_body, ok_body};
use crate::models::PushSubscription;
use crate::services::push_service::PushService;

#[laravel::input]
#[validate(anyone)]
pub struct SubscribeInput {
    #[validate(required, max_length(2048))]
    pub endpoint: String,
    #[validate(required, max_length(255))]
    pub p256dh: String,
    #[validate(required, max_length(255))]
    pub auth: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct UnsubscribeInput {
    #[validate(required, max_length(2048))]
    pub endpoint: String,
}

pub async fn subscribe(
    push: Inject<PushService>,
    Valid(form): Valid<SubscribeInput>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    if !push.enabled() {
        let message = push.vapid_error().unwrap_or("Push is not configured.");
        return Ok((
            StatusCode::CONFLICT,
            Json(error_body("PUSH_DISABLED", message, json!({}))),
        ));
    }

    if let Some(existing) = PushSubscription::query()
        .filter(PushSubscription::endpoint.eq(form.endpoint.as_str()))
        .first()
        .await?
    {
        let mut existing = existing;
        update!(existing {
            p256dh: form.p256dh,
            auth: form.auth,
        })
        .await?;

        return Ok((
            StatusCode::OK,
            Json(ok_body(json!({ "subscription_id": existing.id }))),
        ));
    }

    let subscription = create!(PushSubscription {
        endpoint: form.endpoint,
        p256dh: form.p256dh,
        auth: form.auth,
    })
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(ok_body(json!({ "subscription_id": subscription.id }))),
    ))
}

pub async fn unsubscribe(
    push: Inject<PushService>,
    Valid(form): Valid<UnsubscribeInput>,
) -> laravel::Result<Json<serde_json::Value>> {
    let _ = push;
    let removed = PushSubscription::query()
        .filter(PushSubscription::endpoint.eq(form.endpoint.as_str()))
        .delete()
        .await?;

    Ok(Json(ok_body(json!({ "removed": removed }))))
}

pub async fn test(push: Inject<PushService>) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    if !push.enabled() {
        let message = push.vapid_error().unwrap_or("Push is not configured.");
        return Ok((
            StatusCode::CONFLICT,
            Json(error_body("PUSH_DISABLED", message, json!({}))),
        ));
    }

    let (sent, removed) = push
        .send_to_all("IRC notification test", "This is a test notification.", "/")
        .await;

    Ok((
        StatusCode::OK,
        Json(ok_body(json!({ "sent": sent, "removed": removed }))),
    ))
}
