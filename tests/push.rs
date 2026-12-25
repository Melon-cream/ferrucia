use app::push::vapid::{VapidKeys, audience_of};
use app::push::webpush;
use app::services::push_service::PushService;
use laravel::testing::prelude::*;

fn push_config(public: &str, private: &str) -> app::config::push::PushConfig {
    let env = laravel::config::Env::from_iter([
        ("VAPID_PUBLIC_KEY", public),
        ("VAPID_PRIVATE_KEY", private),
        ("VAPID_SUBJECT", "mailto:test@example.com"),
    ]);
    app::config::push::PushConfig::from_env(&env)
}

#[test]
fn vapid_keys_generate_and_sign_a_jwt() {
    let (public, private) = VapidKeys::generate().expect("generated");

    let config = push_config(&public, &private);
    let keys = VapidKeys::from_config(&config).expect("keys");

    let jwt = keys.jwt("https://push.example.com", 1_700_000_000, 1_700_043_200).expect("jwt");
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    // ES256 fixed-length signature is 64 bytes -> 86 base64url chars (no padding).
    assert_eq!(parts[2].len(), 86);
}

#[test]
fn notification_urls_carry_the_base_path() {
    let (public, private) = VapidKeys::generate().expect("generated");

    let plain = PushService::new(push_config(&public, &private));
    let payload = plain.notification_payload("title", "body", "/channels/3");
    assert_eq!(payload["data"]["url"], "/channels/3");
    assert_eq!(payload["tag"], "irc-/channels/3");

    let proxied = PushService::new(push_config(&public, &private)).with_base_path("/ferrucia".to_owned());
    assert_eq!(proxied.notification_payload("title", "body", "/channels/3")["data"]["url"], "/ferrucia/channels/3");
    assert_eq!(proxied.notification_payload("title", "body", "/")["data"]["url"], "/ferrucia/");
}

#[test]
fn vapid_requires_both_keys() {
    use laravel::config::Env;
    use app::config::push::PushConfig;

    let env = Env::from_iter([("VAPID_PUBLIC_KEY", "")]);
    let config = PushConfig::from_env(&env);
    assert!(VapidKeys::from_config(&config).is_err());

    let env = Env::from_iter([("VAPID_PRIVATE_KEY", "abc")]);
    let config = PushConfig::from_env(&env);
    assert!(VapidKeys::from_config(&config).is_err());
}

#[test]
fn audience_is_endpoint_origin() {
    assert_eq!(
        audience_of("https://fcm.googleapis.com/fcm/send/abc").as_deref(),
        Some("https://fcm.googleapis.com")
    );
    assert_eq!(
        audience_of("https://updates.push.services.mozilla.com/wpush/v2/xyz").as_deref(),
        Some("https://updates.push.services.mozilla.com")
    );
    assert_eq!(audience_of("not a url"), None);
}

#[test]
fn webpush_encrypts_with_aes128gcm_header() {
    let ua_private = aws_lc_rs::agreement::PrivateKey::generate(&aws_lc_rs::agreement::ECDH_P256)
        .expect("ua key");
    let ua_public = ua_private.compute_public_key().expect("ua public");
    let p256dh = base64_url(ua_public.as_ref());
    let auth = base64_url(&[7u8; 16]);
    let plaintext = b"{\"title\":\"hi\"}";

    let body = webpush::encrypt_payload(&p256dh, &auth, plaintext).expect("encrypted");

    // 86-byte aes128gcm header (salt 16 + rs 4 + idlen 1 + keyid 65), then one record:
    // plaintext + 1-byte padding delimiter (0x02) + 16-byte GCM tag.
    assert_eq!(&body[16..20], &4096u32.to_be_bytes());
    assert_eq!(body[20], 65);
    assert_eq!(body.len(), 86 + plaintext.len() + 1 + 16);
}

#[test]
fn webpush_matches_rfc8291_test_vector() {
    use app::push::webpush::encrypt_payload_with;

    let ua_public = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    let auth = "BTBZMqHH6r4Tts7J_aSIgg";
    let as_private = base64_decode("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw");
    let salt = base64_decode("DGv6ra1nlYgDCS1FRnbzlw");
    let salt_array: [u8; 16] = salt.try_into().expect("16-byte salt");

    let key = aws_lc_rs::agreement::PrivateKey::from_private_key(
        &aws_lc_rs::agreement::ECDH_P256,
        &as_private,
    )
    .expect("sender key");

    let body = encrypt_payload_with(
        ua_public,
        auth,
        b"When I grow up, I want to be a watermelon",
        &key,
        &salt_array,
    )
    .expect("encrypted");

    let expected = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";

    assert_eq!(base64_url(&body), expected);
}

fn base64_url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn base64_decode(value: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(value.as_bytes())
        .expect("valid base64url")
}

#[laravel::test]
async fn push_and_highlight_endpoints_require_token(app: Application) {
    app.get("/api/highlight-words")
        .await
        .assert_unauthorized()
        .assert_json_path("error.code", "UNAUTHORIZED");

    app.post("/api/push/subscribe")
        .json(json!({ "endpoint": "https://example.com/p", "p256dh": "x", "auth": "y" }))
        .await
        .assert_unauthorized();

    app.post("/api/push/test")
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn highlight_words_crud(app: Application) -> laravel::Result<()> {
    let created = app
        .post("/api/highlight-words")
        .token("test-token")
        .json(json!({ "word": "rust", "is_regex": false, "is_enabled": true }))
        .await;
    created.assert_created();
    let id = created.json()["data"]["word"]["id"].as_i64().expect("id");

    app.get("/api/highlight-words")
        .token("test-token")
        .await
        .assert_ok()
        .assert_json_path("data.words.0.word", "rust");

    app.delete(&format!("/api/highlight-words/{id}"))
        .token("test-token")
        .await
        .assert_ok();

    app.delete(&format!("/api/highlight-words/{id}"))
        .token("test-token")
        .await
        .assert_not_found();

    app.post("/api/highlight-words")
        .token("test-token")
        .json(json!({ "word": "(", "is_regex": true }))
        .await
        .assert_status(422)
        .assert_json_path("error.code", "VALIDATION_ERROR");

    Ok(())
}

#[laravel::test]
async fn config_reports_push_state_and_push_endpoints_guard_on_it(app: Application) {
    let config = app.get("/api/config").await;
    config.assert_ok();
    let enabled = config.json()["data"]["push"]["enabled"].as_bool().expect("push.enabled");

    if !enabled {
        app.post("/api/push/subscribe")
            .token("test-token")
            .json(json!({
                "endpoint": "https://push.example.com/abc",
                "p256dh": "BLh9d",
                "auth": "abcdefghijklmnop",
            }))
            .await
            .assert_conflict()
            .assert_json_path("error.code", "PUSH_DISABLED");

        app.post("/api/push/test")
            .token("test-token")
            .await
            .assert_conflict()
            .assert_json_path("error.code", "PUSH_DISABLED");
    }
}
