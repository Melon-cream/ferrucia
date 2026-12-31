use app::auth;
use app::irc::codec::EncodingName;
use app::irc::protocol::{MAX_IRC_LINE_BYTES, is_sendable_message};
use app::models::{Channel, Network};
use laravel::model::create;
use laravel::testing::prelude::*;

const TOKEN: &str = "test-token";

#[test]
fn generated_token_matches_spec_shape() {
    let token = auth::generate().expect("token");
    assert_eq!(token.len(), 43);
    assert!(token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));

    let other = auth::generate().expect("token");
    assert_ne!(token, other);
    assert_eq!(auth::hash(&token).len(), 64);
}

#[laravel::test]
async fn command_invoke_list_includes_token_generate(app: Application) {
    app.command("list").await.assert_successful().assert_output_contains("token:generate");
}

#[test]
fn irc_line_limit_counts_encoded_bytes() {
    let channel = "#rust";
    let ascii_ok = "a".repeat(490);
    assert!(is_sendable_message(EncodingName::Utf8, channel, &ascii_ok));
    assert!(!is_sendable_message(EncodingName::Utf8, channel, &"a".repeat(520)));

    // ISO-2022-JP: each Japanese char is 2 bytes plus escape sequences, so 150 chars fit and
    // 250 chars (500 bytes + escapes + `PRIVMSG #rust :` + CRLF) do not.
    let jp_ok = "あ".repeat(150);
    assert!(is_sendable_message(EncodingName::Iso2022Jp, channel, &jp_ok));
    let jp_too_long = "あ".repeat(250);
    assert!(!is_sendable_message(EncodingName::Iso2022Jp, channel, &jp_too_long));

    // ISO-2022-JP switches charset: 170 ASCII + 170 Japanese exceeds 512 bytes even though the
    // character count is only 340.
    let mixed = format!("{}{}", "a".repeat(170), "あ".repeat(170));
    assert!(!is_sendable_message(EncodingName::Iso2022Jp, channel, &mixed));
}

#[laravel::test]
async fn channel_members_endpoint_lists_names(app: Application) -> laravel::Result<()> {
    app.get("/api/channels/999999/members").await.assert_unauthorized();

    let network = create!(Network {
        name: "memberstest",
        server_host: "irc.example.net",
        encoding: "utf-8",
        nickname: "webtest",
    })
    .await?;
    let channel = create!(Channel {
        network_id: network.id,
        name: "#members",
        joined: true,
    })
    .await?;

    app.get(&format!("/api/channels/{}/members", channel.id))
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_json_path("success", true)
        .assert_json_path("data.channel_id", channel.id)
        .assert_json_path("data.channel", "#members")
        .assert_json_path("data.members", json!([]));

    let manager: laravel::container::Inject<app::services::irc_manager::IrcManager> =
        app.resolve::<app::services::irc_manager::IrcManager>().await;
    let store = manager.member_store();
    store.push_names(network.id, "#members", "@alice +bob");
    let members = store.end_names(network.id, "#members");

    app.get("/api/channels/999999/members")
        .token(TOKEN)
        .await
        .assert_not_found();

    app.get(&format!("/api/channels/{}/members", channel.id))
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_json_path("data.members", json!(members));

    Ok(())
}

#[laravel::test]
async fn oversized_message_is_rejected_with_422(app: Application) -> laravel::Result<()> {
    let network = create!(Network {
        name: "opstest",
        server_host: "irc.example.net",
        encoding: "utf-8",
        nickname: "webtest",
    })
    .await?;
    let channel = create!(Channel {
        network_id: network.id,
        name: "#ops",
        joined: true,
    })
    .await?;

    let too_long = "x".repeat(MAX_IRC_LINE_BYTES);
    app.post(&format!("/api/channels/{}/messages", channel.id))
        .token(TOKEN)
        .json(json!({ "content": too_long }))
        .await
        .assert_status(422)
        .assert_json_path("success", false)
        .assert_json_path("error.code", "VALIDATION_ERROR");

    app.post(&format!("/api/channels/{}/notice", channel.id))
        .token(TOKEN)
        .json(json!({ "content": "y".repeat(MAX_IRC_LINE_BYTES) }))
        .await
        .assert_status(422);

    // An unconnected network still answers 409 for an acceptable body, proving the size check
    // did not reject it.
    app.post(&format!("/api/channels/{}/messages", channel.id))
        .token(TOKEN)
        .json(json!({ "content": "hi" }))
        .await
        .assert_conflict()
        .assert_json_path("error.code", "NOT_CONNECTED")
        .assert_json_path("error.message", "Not connected to the IRC network (reconnecting…) — your message was not sent.");

    // Whitespace-only bodies (ASCII spaces, U+3000, tabs) are sendable; only "" is rejected.
    for content in [" ", "   ", "\u{3000}", "\t", " \u{3000} "] {
        app.post(&format!("/api/channels/{}/messages", channel.id))
            .token(TOKEN)
            .json(json!({ "content": content }))
            .await
            .assert_conflict()
            .assert_json_path("error.code", "NOT_CONNECTED");
    }

    app.post(&format!("/api/channels/{}/messages", channel.id))
        .token(TOKEN)
        .json(json!({ "content": "" }))
        .await
        .assert_status(422)
        .assert_json_path("error.code", "VALIDATION_ERROR");

    app.get("/api/networks")
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_json_path("data.networks.0.status", "disconnected");

    Ok(())
}

#[laravel::test]
async fn network_credentials_are_stored_encrypted_and_not_returned(app: Application) -> laravel::Result<()> {
    let created = app
        .post("/api/networks")
        .token(TOKEN)
        .json(json!({
            "name": "encnet",
            "server_host": "irc.example.net",
            "nickname": "webtest",
            "password": "s3cret-pass",
        }))
        .await;
    created.assert_created();
    assert!(created.json()["data"]["network"].get("password").is_none());
    let id = created.json()["data"]["network"]["id"].as_i64().expect("id");

    let raw: Option<String> = laravel::db::query!("SELECT password FROM networks WHERE id = {id}")
        .scalar()
        .await?;
    let raw = raw.expect("stored password");
    assert_ne!(raw, "s3cret-pass");
    assert!(!raw.contains("s3cret-pass"));

    let listed = app.get("/api/networks").token(TOKEN).await;
    listed.assert_ok();
    assert!(listed.json()["data"]["networks"][0].get("password").is_none());

    let loaded = Network::find(id).await?.expect("network");
    let plain = loaded.password.as_ref().expect("password");
    assert_eq!(plain.as_str(), "s3cret-pass");

    app.put(&format!("/api/networks/{id}"))
        .token(TOKEN)
        .json(json!({ "password": "rotated-pass" }))
        .await
        .assert_ok();
    let loaded = Network::find(id).await?.expect("network");
    assert_eq!(loaded.password.as_ref().expect("password").as_str(), "rotated-pass");

    Ok(())
}

#[laravel::test]
async fn sasl_credentials_are_encrypted(app: Application) -> laravel::Result<()> {
    let network = create!(Network {
        name: "saslnet",
        server_host: "irc.example.net",
        encoding: "utf-8",
        nickname: "webtest",
        sasl_mechanism: Some("PLAIN".to_owned()),
        sasl_credentials: Some("sasl-secret".to_owned()),
    })
    .await?;

    let id = network.id;
    let raw: Option<String> = laravel::db::query!("SELECT sasl_credentials FROM networks WHERE id = {id}")
        .scalar()
        .await?;
    let raw = raw.expect("stored credentials");
    assert_ne!(raw, "sasl-secret");

    let loaded = Network::find(network.id).await?.expect("network");
    assert_eq!(
        loaded.sasl_credentials.as_ref().expect("credentials").as_str(),
        "sasl-secret"
    );

    Ok(())
}

#[test]
fn trusted_hosts_env_is_split_on_commas() {
    use app::config::trust::trusted_hosts;

    assert_eq!(
        trusted_hosts(Some("irc.example.com, *.lan.example ,")),
        Some(vec!["irc.example.com".to_owned(), "*.lan.example".to_owned()])
    );
    assert_eq!(trusted_hosts(Some("*")), Some(vec!["*".to_owned()]));
    assert_eq!(trusted_hosts(None), None);
    assert_eq!(trusted_hosts(Some("  ,  ")), None);
}

#[test]
fn trust_settings_enable_hosts_and_proxy_from_env() {
    use app::config::trust::{TrustConfig, TrustSettings};

    let empty = TrustSettings::from_config(&TrustConfig {
        trusted_hosts: None,
        trust_proxy: false,
    });
    assert_eq!(empty.hosts, None);
    assert!(!empty.trust_proxy);

    let list = TrustSettings::from_config(&TrustConfig {
        trusted_hosts: Some("irc.example.com,*.lan.example".to_owned()),
        trust_proxy: false,
    });
    assert_eq!(
        list.hosts,
        Some(vec!["irc.example.com".to_owned(), "*.lan.example".to_owned()])
    );
    assert!(!list.trust_proxy);

    let wildcard = TrustSettings::from_config(&TrustConfig {
        trusted_hosts: Some("*".to_owned()),
        trust_proxy: true,
    });
    assert_eq!(wildcard.hosts, Some(vec!["*".to_owned()]));
    assert!(wildcard.trust_proxy);
}

#[test]
fn trust_config_reads_trusted_hosts_and_proxy_env() {
    use app::config::trust::{TrustConfig, TrustSettings};
    use laravel::config::Env;

    let env = Env::from_iter([
        ("TRUSTED_HOSTS", "irc.example.com, *.lan.example"),
        ("TRUST_PROXY", "true"),
    ]);
    let settings = TrustSettings::from_config(&TrustConfig::from_env(&env));
    assert_eq!(
        settings.hosts,
        Some(vec!["irc.example.com".to_owned(), "*.lan.example".to_owned()])
    );
    assert!(settings.trust_proxy);

    let env = Env::from_iter([("TRUSTED_HOSTS", ""), ("TRUST_PROXY", "false")]);
    let settings = TrustSettings::from_config(&TrustConfig::from_env(&env));
    assert_eq!(settings.hosts, None);
    assert!(!settings.trust_proxy);
}

#[laravel::test]
async fn channels_can_be_excluded_from_all_logs(app: Application) -> laravel::Result<()> {
    let network = create!(Network {
        name: "excludetest",
        server_host: "irc.example.net",
        encoding: "utf-8",
        nickname: "webtest",
    })
    .await?;
    let channel = create!(Channel {
        network_id: network.id,
        name: "#noisy",
        joined: true,
    })
    .await?;
    assert!(!channel.exclude_from_all_logs);

    app.patch(&format!("/api/channels/{}", channel.id))
        .json(json!({ "exclude_from_all_logs": true }))
        .await
        .assert_unauthorized();

    app.patch(&format!("/api/channels/{}", channel.id))
        .token(TOKEN)
        .json(json!({ "exclude_from_all_logs": true }))
        .await
        .assert_ok()
        .assert_json_path("data.channel.exclude_from_all_logs", true);

    app.get(&format!("/api/networks/{}/channels", network.id))
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_json_path("data.channels.0.exclude_from_all_logs", true);

    app.patch(&format!("/api/channels/{}", channel.id))
        .token(TOKEN)
        .json(json!({}))
        .await
        .assert_unprocessable();

    app.patch("/api/channels/999999")
        .token(TOKEN)
        .json(json!({ "exclude_from_all_logs": false }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn channel_order_is_stored_per_network(app: Application) -> laravel::Result<()> {
    let network = create!(Network {
        name: "ordertest",
        server_host: "irc.example.net",
        encoding: "utf-8",
        nickname: "webtest",
    })
    .await?;
    let first = create!(Channel {
        network_id: network.id,
        name: "#first",
        joined: true,
    })
    .await?;
    let second = create!(Channel {
        network_id: network.id,
        name: "#second",
        joined: true,
    })
    .await?;
    let third = create!(Channel {
        network_id: network.id,
        name: "#third",
        joined: true,
    })
    .await?;
    let path = format!("/api/networks/{}/channel-order", network.id);

    app.put(&path)
        .json(json!({ "channel_ids": [third.id, first.id] }))
        .await
        .assert_unauthorized();

    app.put(&path)
        .token(TOKEN)
        .json(json!({ "channel_ids": [third.id, first.id] }))
        .await
        .assert_ok()
        .assert_json_path("data.channels.0.name", "#third")
        .assert_json_path("data.channels.1.name", "#first")
        .assert_json_path("data.channels.2.name", "#second");

    create!(Channel {
        network_id: network.id,
        name: "#fourth",
        joined: true,
    })
    .await?;

    app.get(&format!("/api/networks/{}/channels", network.id))
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_json_path("data.channels.0.name", "#third")
        .assert_json_path("data.channels.1.name", "#first")
        .assert_json_path("data.channels.2.name", "#second")
        .assert_json_path("data.channels.3.name", "#fourth");

    app.put(&path)
        .token(TOKEN)
        .json(json!({ "channel_ids": [second.id, second.id] }))
        .await
        .assert_unprocessable();

    app.put("/api/networks/999999/channel-order")
        .token(TOKEN)
        .json(json!({ "channel_ids": [first.id] }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn sasl_plain_is_accepted_and_its_secret_never_returned(app: Application) -> laravel::Result<()> {
    let created = app
        .post("/api/networks")
        .token(TOKEN)
        .json(json!({
            "name": "saslapi",
            "server_host": "irc.example.net",
            "nickname": "webtest",
            "sasl_mechanism": "plain",
            "sasl_username": "account",
            "sasl_password": " sasl secret ",
        }))
        .await;
    created.assert_created();
    let network = &created.json()["data"]["network"];
    assert_eq!(network["sasl_mechanism"], "PLAIN");
    assert_eq!(network["has_sasl_credentials"], true);
    assert_eq!(network["has_password"], false);
    assert!(network.get("sasl_credentials").is_none());
    assert!(!created.text().contains("sasl secret"));
    let id = network["id"].as_i64().expect("id");

    let listed = app.get("/api/networks").token(TOKEN).await;
    listed.assert_ok();
    assert!(!listed.text().contains("sasl secret"));
    assert!(!app.get(&format!("/api/networks/{id}")).token(TOKEN).await.text().contains("sasl secret"));

    let loaded = Network::find(id).await?.expect("network");
    assert_eq!(loaded.sasl_credentials.as_ref().expect("credentials").as_str(), "account\0 sasl secret ");

    Ok(())
}

#[laravel::test]
async fn sasl_mechanisms_other_than_plain_are_rejected(app: Application) {
    for mechanism in ["EXTERNAL", "SCRAM-SHA-256", "UNKNOWN"] {
        app.post("/api/networks")
            .token(TOKEN)
            .json(json!({
                "name": "badsasl",
                "server_host": "irc.example.net",
                "nickname": "webtest",
                "sasl_mechanism": mechanism,
                "sasl_username": "account",
                "sasl_password": "secret",
            }))
            .await
            .assert_unprocessable();
    }
}

#[laravel::test]
async fn sasl_needs_the_mechanism_account_and_password_together(app: Application) {
    let base = json!({ "name": "partial", "server_host": "irc.example.net", "nickname": "webtest" });
    for extra in [
        json!({ "sasl_mechanism": "PLAIN" }),
        json!({ "sasl_mechanism": "PLAIN", "sasl_username": "account" }),
        json!({ "sasl_username": "account", "sasl_password": "secret" }),
    ] {
        let mut body = base.clone();
        body.as_object_mut().expect("object").extend(extra.as_object().expect("object").clone());
        app.post("/api/networks").token(TOKEN).json(body).await.assert_unprocessable();
    }
}

#[laravel::test]
async fn patch_keeps_omitted_secrets_and_clears_sent_nulls(app: Application) -> laravel::Result<()> {
    let created = app
        .post("/api/networks")
        .token(TOKEN)
        .json(json!({
            "name": "patchnet",
            "server_host": "irc.example.net",
            "nickname": "webtest",
            "password": "server-pass",
            "sasl_mechanism": "PLAIN",
            "sasl_username": "account",
            "sasl_password": "secret",
        }))
        .await;
    created.assert_created();
    let id = created.json()["data"]["network"]["id"].as_i64().expect("id");
    let url = format!("/api/networks/{id}");

    app.patch(&url)
        .token(TOKEN)
        .json(json!({ "name": "renamed" }))
        .await
        .assert_ok()
        .assert_json_path("data.network.has_password", true)
        .assert_json_path("data.network.has_sasl_credentials", true);
    let loaded = Network::find(id).await?.expect("network");
    assert_eq!(loaded.password.as_ref().expect("password").as_str(), "server-pass");

    app.patch(&url)
        .token(TOKEN)
        .json(json!({ "sasl_mechanism": "PLAIN", "sasl_username": "other" }))
        .await
        .assert_unprocessable();
    app.patch(&url)
        .token(TOKEN)
        .json(json!({ "sasl_mechanism": "EXTERNAL" }))
        .await
        .assert_unprocessable();

    app.patch(&url)
        .token(TOKEN)
        .json(json!({ "password": null, "sasl_mechanism": null }))
        .await
        .assert_ok()
        .assert_json_path("data.network.has_password", false)
        .assert_json_path("data.network.has_sasl_credentials", false);
    let loaded = Network::find(id).await?.expect("network");
    assert!(loaded.password.is_none());
    assert!(loaded.sasl_mechanism.is_none());
    assert!(loaded.sasl_credentials.is_none());

    Ok(())
}
