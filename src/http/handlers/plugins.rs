use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::networks::{error_body, ok_body};
use crate::plugin::PluginRegistry;
use crate::services::irc_manager::IrcManager;
use crate::services::plugin_service;

#[laravel::input]
#[validate(anyone)]
pub struct InvokeInput {
    pub channel_id: Option<i64>,
    pub args: Option<String>,
}

pub async fn index(registry: Inject<PluginRegistry>) -> Json<serde_json::Value> {
    let directory = registry.describe();
    let failures = registry.load_failures();

    Json(ok_body(json!({
        "api_version": directory.api_version,
        "plugins": directory.plugins,
        "shortcuts": directory.shortcuts,
        "commands": directory.commands,
        "menu_items": directory.menu_items,
        "load_failures": failures,
    })))
}

pub async fn invoke_shortcut(
    registry: Inject<PluginRegistry>,
    manager: Inject<IrcManager>,
    Params(id): Params<String>,
    Valid(form): Valid<InvokeInput>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let snippets = plugin_service::load_snippet_summaries().await;
    let outcome = match registry.invoke_shortcut(&id, form.channel_id, snippets) {
        Ok(outcome) => outcome,
        Err(failure) => return Ok(failure_response(failure)),
    };

    plugin_service::drain_outbox(&manager, &registry).await;

    Ok((
        StatusCode::OK,
        Json(ok_body(json!({
            "output": outcome.output,
            "error": outcome.error,
            "actions": outcome.actions,
        }))),
    ))
}

pub async fn invoke_command(
    registry: Inject<PluginRegistry>,
    manager: Inject<IrcManager>,
    Params(name): Params<String>,
    Valid(form): Valid<InvokeInput>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let snippets = plugin_service::load_snippet_summaries().await;
    let args = form.args.as_deref().unwrap_or("");
    let outcome = match registry.invoke_command(&name, args, form.channel_id, snippets) {
        Ok(outcome) => outcome,
        Err(failure) => return Ok(failure_response(failure)),
    };

    plugin_service::drain_outbox(&manager, &registry).await;

    Ok((
        StatusCode::OK,
        Json(ok_body(json!({
            "output": outcome.output,
            "error": outcome.error,
            "actions": outcome.actions,
        }))),
    ))
}

pub async fn invoke_menu_item(
    registry: Inject<PluginRegistry>,
    manager: Inject<IrcManager>,
    Params(id): Params<String>,
    Valid(form): Valid<InvokeInput>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let snippets = plugin_service::load_snippet_summaries().await;
    let outcome = match registry.invoke_menu_item(&id, form.channel_id, snippets) {
        Ok(outcome) => outcome,
        Err(failure) => return Ok(failure_response(failure)),
    };

    plugin_service::drain_outbox(&manager, &registry).await;

    Ok((
        StatusCode::OK,
        Json(ok_body(json!({
            "output": outcome.output,
            "error": outcome.error,
            "actions": outcome.actions,
        }))),
    ))
}

fn failure_response(failure: crate::plugin::PluginFailure) -> (StatusCode, Json<serde_json::Value>) {
    let status = if failure.code == "NOT_FOUND" {
        StatusCode::NOT_FOUND
    } else if failure.code == "PLUGIN_PANIC" {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::BAD_REQUEST
    };

    (
        status,
        Json(error_body(&failure.code, &failure.message, json!({}))),
    )
}
