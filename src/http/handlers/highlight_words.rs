use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::{error_body, ok_body};
use crate::models::HighlightWord;

#[laravel::input]
#[validate(anyone)]
pub struct StoreHighlightWord {
    #[validate(required, max_length(120))]
    pub word: String,
    #[serde(default)]
    pub is_regex: bool,
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

fn default_true() -> bool {
    true
}

pub async fn index() -> laravel::Result<Json<serde_json::Value>> {
    let words = HighlightWord::query().order_by(HighlightWord::id).get().await?;

    Ok(Json(ok_body(json!({ "words": words }))))
}

pub async fn store(
    Valid(form): Valid<StoreHighlightWord>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let trimmed = form.word.trim().to_owned();
    if trimmed.is_empty() {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(error_body(
                "VALIDATION_ERROR",
                "The word field is required.",
                json!({ "field": "word" }),
            )),
        ));
    }

    if form.is_regex {
        if let Err(error) = regex::RegexBuilder::new(&trimmed).size_limit(64 * 1024).build() {
            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(error_body(
                    "VALIDATION_ERROR",
                    &format!("The word field must be a valid regular expression: {error}"),
                    json!({ "field": "word", "value": trimmed }),
                )),
            ));
        }
    }

    if let Some(existing) = HighlightWord::query()
        .filter(HighlightWord::word.eq(trimmed.as_str()))
        .first()
        .await?
    {
        let mut existing = existing;
        update!(existing {
            is_regex: form.is_regex,
            is_enabled: form.is_enabled,
        })
        .await?;
        return Ok((StatusCode::OK, Json(ok_body(json!({ "word": existing })))));
    }

    let word = create!(HighlightWord {
        word: trimmed,
        is_regex: form.is_regex,
        is_enabled: form.is_enabled,
    })
    .await?;

    Ok((StatusCode::CREATED, Json(ok_body(json!({ "word": word })))))
}

pub async fn destroy(
    Params(id): Params<i64>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let Some(word) = HighlightWord::find(id).await? else {
        return Ok((
            StatusCode::NOT_FOUND,
            Json(error_body(
                "NOT_FOUND",
                "The highlight word does not exist.",
                json!({ "id": id }),
            )),
        ));
    };

    word.delete().await?;

    Ok((StatusCode::OK, Json(ok_body(json!({ "deleted": true, "id": id })))))
}
