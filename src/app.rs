use std::sync::Arc;

use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::{ConvertEmptyStringsToNull, TrimStrings};
use laravel::http::Json;
use laravel::{Application, errors};
use serde_json::json;

use crate::assets::AssetVersion;
use crate::config::base_path::BasePathConfig;
use crate::config::irc::IrcConfig;
use crate::config::push::PushConfig;
use crate::config::trust::TrustConfig;
use crate::plugin::PluginRegistry;
use crate::routes;
use crate::services::irc_manager::IrcManager;
use crate::services::push_service::PushService;
use crate::services::ws_hub::WsHub;

laravel::db::migrations!(fn migrations = "database/migrations");

/// The builder `main` runs: [`configure`] plus `APP_KEY` and the VAPID key pair from their key
/// files when the environment has none.
pub fn configure_for_run(env: &laravel::config::Env) -> Result<ApplicationBuilder, Box<dyn std::error::Error>> {
    let key = crate::app_key::resolve(env)?;
    let vapid = crate::push::vapid_store::resolve(env)?;
    for notice in [key.notice(), vapid.notice()].into_iter().flatten() {
        eprintln!("{notice}");
    }

    let mut builder = configure();
    if let Some(key) = key.key() {
        builder = builder.with_env("APP_KEY", key);
    }
    if let Some((public, private)) = vapid.keys() {
        builder = builder.with_envs([("VAPID_PUBLIC_KEY", public), ("VAPID_PRIVATE_KEY", private)]);
    }

    Ok(builder)
}

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_config(|config, env| {
            // The framework default is "Laravel". Use the application's own name unless the
            // environment provides one explicitly.
            if env.get::<String>("APP_NAME").is_none() {
                config.app.name = "Ferrucia".to_owned();
            }
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_services(|app| {
            app.singleton(async |app| {
                let config = app.config();
                let hub = Arc::new(WsHub::new());
                let irc = config.section::<IrcConfig>().clone();
                let log_root = crate::log::storage::log_root(&config.app, &irc);

                Ok(IrcManager::new(hub, irc, log_root))
            });
            app.singleton(async |app| {
                let config = app.config().section::<PushConfig>().clone();
                let base_path = app.config().section::<BasePathConfig>().base_path();
                Ok(PushService::new(config).with_base_path(base_path))
            });
            app.singleton(async |_app| Ok(PluginRegistry::new()));
        })
        .with_views(|views, config| {
            let version = AssetVersion::compute(&config.app.base_path);
            let base = config.section::<BasePathConfig>().base_path();
            let url = |path: &str| format!("{base}{}", version.url(path));
            views.share("asset_css", url("/style.css"));
            views.share("asset_js", url("/app.js"));
            views.share("asset_service_worker", url("/service-worker.js"));
            views.share("asset_favicon_svg", url("/favicon.svg"));
            views.share("asset_favicon_ico", url("/favicon.ico"));
            views.share("base_path", base.clone());
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .routes(routes::ws::routes)
                .health("/up");
        })
        .with_middleware(|middleware, config| {
            middleware.replace(TrimStrings::except(["content", "password", "sasl_password"]));
            middleware.replace(ConvertEmptyStringsToNull::except(["content"]));

            let trust = config.section::<TrustConfig>();
            let settings = crate::config::trust::TrustSettings::from_config(trust);
            if let Some(hosts) = settings.hosts {
                middleware.trust_hosts(hosts);
            }
            if settings.trust_proxy {
                middleware.trust_proxies(["*"]);
            }
        })
        .with_errors(|builder, _| {
            builder.respond(|response, error, request| {
                if !request.expects_json() {
                    return response;
                }

                let status = response.status();
                let message = errors::public_message(error);
                let code = error_code(status);

                let mut details = json!({});
                if let Some(invalid) = error.downcast_ref::<laravel::validation::InvalidInput>() {
                    details = json!(invalid.errors());
                }

                response.with_body(Json(json!({
                    "success": false,
                    "error": {
                        "code": code,
                        "message": message,
                        "details": details,
                    }
                })))
            });
        })
}

pub fn create() -> Application {
    configure().create()
}

fn error_code(status: laravel::http::StatusCode) -> &'static str {
    match status.as_u16() {
        400 => "BAD_REQUEST",
        401 => "UNAUTHORIZED",
        403 => "FORBIDDEN",
        404 => "NOT_FOUND",
        405 => "METHOD_NOT_ALLOWED",
        409 => "CONFLICT",
        413 => "PAYLOAD_TOO_LARGE",
        422 => "VALIDATION_ERROR",
        429 => "TOO_MANY_REQUESTS",
        500 => "SERVER_ERROR",
        503 => "SERVICE_UNAVAILABLE",
        504 => "TIMEOUT",
        _ => "ERROR",
    }
}
