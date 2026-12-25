use laravel::testing::prelude::*;

const TOKEN: &str = "test-token";

#[laravel::test]
async fn health_endpoints_answer_ok(app: Application) {
    app.get("/up").await.assert_ok();
    app.get("/api/health")
        .await
        .assert_ok()
        .assert_json_path("success", true);
}

#[laravel::test]
async fn api_requires_a_bearer_token(app: Application) {
    app.get("/api/networks")
        .await
        .assert_unauthorized()
        .assert_json_path("success", false)
        .assert_json_path("error.code", "UNAUTHORIZED");

    app.get("/api/networks")
        .token("wrong-token")
        .await
        .assert_unauthorized()
        .assert_json_path("error.code", "UNAUTHORIZED");
}

#[laravel::test]
async fn networks_can_be_created_listed_updated_and_deleted(app: Application) -> laravel::Result<()> {
    let created = app
        .post("/api/networks")
        .token(TOKEN)
        .json(json!({
            "name": "libera",
            "server_host": "irc.libera.chat",
            "server_port": 6697,
            "use_tls": true,
            "encoding": "utf-8",
            "nickname": "prototype",
        }))
        .await;
    created.assert_created();

    let payload = created.json();
    let id = payload["data"]["network"]["id"].as_i64().expect("network id");

    app.get("/api/networks")
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_json_path("data.networks.0.name", "libera");

    app.put(&format!("/api/networks/{id}"))
        .token(TOKEN)
        .json(json!({ "nickname": "renamed" }))
        .await
        .assert_ok()
        .assert_json_path("data.network.nickname", "renamed");

    app.delete(&format!("/api/networks/{id}"))
        .token(TOKEN)
        .await
        .assert_ok();

    app.assert_database_missing("networks", json!({ "name": "libera" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn unknown_encoding_is_rejected(app: Application) {
    app.post("/api/networks")
        .token(TOKEN)
        .json(json!({
            "name": "bad-encoding",
            "server_host": "irc.example.net",
            "nickname": "n",
            "encoding": "shift-jis",
        }))
        .await
        .assert_status(422)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "VALIDATION_ERROR");
}

#[laravel::test]
async fn flood_queue_reports_defaults(app: Application) {
    app.get("/api/flood-queue")
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_json_path("success", true)
        .assert_json_path("data.defaults.max_burst", 4)
        .assert_json_path("data.defaults.send_delay_ms", 1000)
        .assert_json_path("data.defaults.queue_limit", 100);
}

#[laravel::test]
async fn notice_endpoint_requires_an_existing_channel(app: Application) {
    app.post("/api/channels/999999/notice")
        .token(TOKEN)
        .json(json!({ "content": "hello" }))
        .await
        .assert_not_found()
        .assert_json_path("success", false)
        .assert_json_path("error.code", "NOT_FOUND");
}

#[laravel::test]
async fn cancelling_an_unknown_queue_item_is_not_found(app: Application) {
    app.delete("/api/flood-queue/missing-id")
        .token(TOKEN)
        .await
        .assert_not_found()
        .assert_json_path("success", false)
        .assert_json_path("error.code", "NOT_FOUND");
}

#[laravel::test]
async fn flood_queue_items_can_be_listed(app: Application) {
    app.get("/api/flood-queue")
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_json_path("data.queues", json!([]));
}

#[laravel::test]
async fn public_config_exposes_ws_path(app: Application) {
    app.get("/api/config")
        .await
        .assert_ok()
        .assert_json_path("data.ws_path", "/ws");
}

#[laravel::test]
async fn the_web_client_page_renders(app: Application) {
    let page = app.get("/").await;
    page.assert_ok()
        .assert_see("Networks")
        .assert_see("app.js?v=")
        .assert_see("style.css?v=")
        .assert_see("favicon.ico?v=")
        .assert_see("favicon.svg?v=");
    assert!(!page.text().contains("\"/favicon.svg\""), "no favicon URL without ?v=");
    assert!(!page.text().contains("\"/favicon.ico\""), "no favicon URL without ?v=");

    // The version is a short content hash, and every asset URL carries the same one.
    let body = page.text();
    let mut versions: Vec<&str> = Vec::new();
    for rest in body.split("?v=") {
        let Some(value) = rest.split('"').next() else {
            continue;
        };
        if value.len() == 8 && value.chars().all(|c| c.is_ascii_hexdigit()) {
            versions.push(value);
        }
    }
    assert_eq!(
        versions.len(),
        6,
        "css, js, service worker, both favicon links and the brand logo each carry ?v="
    );
    assert!(versions.windows(2).all(|pair| pair[0] == pair[1]));
}

#[laravel::test]
async fn the_web_client_page_is_revalidated_on_every_load(app: Application) {
    app.get("/").await.assert_ok().assert_header("cache-control", "no-cache");
}

#[laravel::test]
async fn public_assets_stay_available_with_and_without_a_version(app: Application) {
    for path in ["/style.css", "/app.js", "/service-worker.js", "/favicon.svg", "/favicon.ico"] {
        let plain = app.get(path).await;
        plain.assert_ok();
        let versioned = app.get(&format!("{path}?v=00000000")).await;
        versioned.assert_ok();
        assert_ne!(versioned.header("cache-control"), Some("no-cache"), "{path} keeps its own caching");
    }
}

#[laravel::test]
async fn favicons_are_served_with_image_types(app: Application) {
    app.get("/favicon.svg?v=00000000").await.assert_ok().assert_header("content-type", "image/svg+xml");
    let ico = app.get("/favicon.ico?v=00000000").await;
    ico.assert_ok();
    let content_type = ico.header("content-type").unwrap_or_default();
    assert!(
        ["image/x-icon", "image/vnd.microsoft.icon"].contains(&content_type),
        "unexpected favicon.ico type {content_type}"
    );
}
