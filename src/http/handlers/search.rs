use laravel::prelude::*;
use serde_json::json;

use crate::actions::search::{self, SearchQuery};
use crate::http::handlers::networks::{error_body, ok_body};

#[laravel::query]
pub struct SearchParams {
    #[default]
    pub q: String,
    pub network_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub limit: Option<i64>,
}

pub async fn index(
    Query(params): Query<SearchParams>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let q = params.q.trim().to_owned();
    if q.is_empty() {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(error_body(
                "VALIDATION_ERROR",
                "The q query parameter is required.",
                json!({ "field": "q" }),
            )),
        ));
    }

    let limit = params.limit.unwrap_or(100).clamp(1, 100);
    let hits = search::search(&SearchQuery {
        q: q.clone(),
        network_id: params.network_id,
        channel_id: params.channel_id,
        limit,
    })
    .await?;

    let results: Vec<serde_json::Value> = hits
        .iter()
        .map(|hit| {
            json!({
                "message_id": hit.message_id,
                "network_id": hit.network_id,
                "channel_id": hit.channel_id,
                "channel": hit.channel_name,
                "sender": hit.sender,
                "snippet": hit.content,
                "content": hit.content,
                "timestamp": hit.timestamp.map(|timestamp| timestamp.to_string()),
                "log_file_path": hit.log_file_path,
                "log_file_line": hit.log_file_line,
            })
        })
        .collect();

    let fuzzy = search::fts_expression(&q).is_some();
    let hint = if fuzzy {
        serde_json::Value::Null
    } else {
        json!("Queries shorter than 3 characters use a substring scan.")
    };

    Ok((
        StatusCode::OK,
        Json(ok_body(json!({
            "results": results,
            "count": results.len(),
            "fuzzy": fuzzy,
            "hint": hint,
        }))),
    ))
}
