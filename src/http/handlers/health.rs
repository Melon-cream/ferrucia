use laravel::prelude::*;
use serde_json::json;

pub async fn show() -> Json<serde_json::Value> {
    Json(json!({
        "success": true,
        "data": { "status": "ok" },
        "meta": { "timestamp": laravel::now().timestamp().to_string() }
    }))
}
