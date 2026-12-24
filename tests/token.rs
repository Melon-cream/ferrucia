use app::auth;
use app::models::ApiToken;
use laravel::testing::prelude::*;

const ENV_TOKEN: &str = "test-token";

fn printed_token(output: &str) -> String {
    output.trim().to_owned()
}

#[laravel::test(app = app::testing::without_env_token)]
async fn a_new_install_rejects_requests_until_a_token_is_generated(app: Application) -> laravel::Result<()> {
    app.get("/api/networks")
        .token(ENV_TOKEN)
        .await
        .assert_unauthorized()
        .assert_json_path("success", false)
        .assert_json_path("error.code", "UNAUTHORIZED");

    let result = app.command("token:generate").await;
    result.assert_successful();
    let token = printed_token(result.output());
    assert_eq!(token.len(), 43);

    let rows = ApiToken::all().await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].token_hash, auth::hash(&token));
    assert_ne!(rows[0].token_hash, token);

    app.get("/api/networks").token(&token).await.assert_ok();
    app.get("/api/networks")
        .token("wrong-token")
        .await
        .assert_unauthorized()
        .assert_json_path("error.code", "UNAUTHORIZED");

    Ok(())
}

#[laravel::test(app = app::testing::without_env_token)]
async fn generating_again_keeps_the_existing_token(app: Application) -> laravel::Result<()> {
    let first = app.command("token:generate").await;
    first.assert_successful();
    let token = printed_token(first.output());

    let second = app.command("token:generate").await;
    second.assert_failed().assert_error_output_contains("token:rotate");
    assert_eq!(second.output().trim(), "");

    assert_eq!(auth::stored_hash().await?, Some(auth::hash(&token)));
    app.get("/api/networks").token(&token).await.assert_ok();

    Ok(())
}

#[laravel::test(app = app::testing::without_env_token)]
async fn rotating_rejects_the_old_token_and_accepts_the_new_one(app: Application) -> laravel::Result<()> {
    let generated = app.command("token:generate").await;
    generated.assert_successful();
    let old = printed_token(generated.output());

    let rotated = app.command("token:rotate").await;
    rotated.assert_successful();
    let new = printed_token(rotated.output());
    assert_ne!(old, new);

    app.get("/api/networks")
        .token(&old)
        .await
        .assert_unauthorized()
        .assert_json_path("error.code", "UNAUTHORIZED");
    app.get("/api/networks").token(&new).await.assert_ok();
    assert_eq!(ApiToken::all().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn an_env_token_is_moved_into_the_database_on_first_use(app: Application) -> laravel::Result<()> {
    assert_eq!(auth::stored_hash().await?, None);

    app.get("/api/networks").token(ENV_TOKEN).await.assert_ok();

    assert_eq!(auth::stored_hash().await?, Some(auth::hash(ENV_TOKEN)));

    Ok(())
}

#[laravel::test]
async fn token_generate_moves_an_env_token_without_printing_one(app: Application) -> laravel::Result<()> {
    let result = app.command("token:generate").await;
    result.assert_successful().assert_error_output_contains("IRC_TOKEN");
    assert_eq!(result.output().trim(), "");

    assert_eq!(auth::stored_hash().await?, Some(auth::hash(ENV_TOKEN)));

    Ok(())
}

#[laravel::test]
async fn the_stored_hash_wins_over_the_env_token(app: Application) -> laravel::Result<()> {
    let rotated = app.command("token:rotate").await;
    rotated.assert_successful();
    let new = printed_token(rotated.output());

    app.get("/api/networks")
        .token(ENV_TOKEN)
        .await
        .assert_unauthorized()
        .assert_json_path("error.code", "UNAUTHORIZED");
    app.get("/api/networks").token(&new).await.assert_ok();

    Ok(())
}
