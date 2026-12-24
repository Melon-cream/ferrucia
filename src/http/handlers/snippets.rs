use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::{error_body, ok_body};
use crate::models::Snippet;

#[laravel::input]
#[validate(anyone)]
pub struct StoreSnippet {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required)]
    pub content: String,
}

pub async fn index() -> laravel::Result<Json<serde_json::Value>> {
    let snippets = Snippet::query().order_by(Snippet::id).get().await?;

    Ok(Json(ok_body(json!({ "snippets": snippets }))))
}

pub async fn store(
    Valid(form): Valid<StoreSnippet>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let name = form.name.trim().to_owned();
    if name.is_empty() {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(error_body(
                "VALIDATION_ERROR",
                "The name field is required.",
                json!({ "field": "name" }),
            )),
        ));
    }
    if !crate::irc::protocol::is_sendable_content(&form.content) {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(error_body(
                "VALIDATION_ERROR",
                "The content field is required.",
                json!({ "field": "content" }),
            )),
        ));
    }

    if let Some(existing) = Snippet::query()
        .filter(Snippet::name.eq(name.as_str()))
        .first()
        .await?
    {
        let mut existing = existing;
        update!(existing { content: form.content }).await?;
        return Ok((StatusCode::OK, Json(ok_body(json!({ "snippet": existing })))));
    }

    let snippet = create!(Snippet {
        name,
        content: form.content,
    })
    .await?;

    Ok((StatusCode::CREATED, Json(ok_body(json!({ "snippet": snippet })))))
}

pub async fn destroy(
    Params(id): Params<i64>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let Some(snippet) = Snippet::find(id).await? else {
        return Ok((
            StatusCode::NOT_FOUND,
            Json(error_body(
                "NOT_FOUND",
                "The snippet does not exist.",
                json!({ "id": id }),
            )),
        ));
    };

    snippet.delete().await?;

    Ok((StatusCode::OK, Json(ok_body(json!({ "deleted": true, "id": id })))))
}
