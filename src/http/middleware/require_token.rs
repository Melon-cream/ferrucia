use laravel::container::Inject;
use laravel::http::{Json, Next, Request, Response, middleware};
use serde_json::json;

use crate::services::irc_manager::IrcManager;

#[middleware]
pub async fn require_token(
    manager: Inject<IrcManager>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let Some(expected) = manager.token_hash().await else {
        return Ok(unauthorized("The API token is not configured"));
    };

    let Some(provided) = request.bearer_token() else {
        return Ok(unauthorized("Missing bearer token"));
    };

    if !crate::auth::matches_hash(&expected, provided) {
        return Ok(unauthorized("Invalid bearer token"));
    }

    Ok(next.run(request).await)
}

fn unauthorized(message: &str) -> Response {
    Response::new(Json(json!({
        "success": false,
        "error": {
            "code": "UNAUTHORIZED",
            "message": message,
            "details": {}
        }
    })))
    .with_status(laravel::http::StatusCode::UNAUTHORIZED)
}
