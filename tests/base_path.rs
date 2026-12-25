use app::config::base_path::normalize;
use laravel::testing::prelude::*;

const ASSETS: [&str; 5] = ["/style.css", "/app.js", "/service-worker.js", "/favicon.svg", "/favicon.ico"];

fn under_ferrucia() -> Application {
    app::testing::configure().with_env("APP_PATH_PREFIX", "/ferrucia/").create()
}

#[test]
fn the_prefix_is_normalized_to_a_leading_slash_and_no_trailing_one() {
    assert_eq!(normalize(None), "");
    assert_eq!(normalize(Some("")), "");
    assert_eq!(normalize(Some("/")), "");
    assert_eq!(normalize(Some("  ")), "");
    assert_eq!(normalize(Some("/ferrucia")), "/ferrucia");
    assert_eq!(normalize(Some("/ferrucia/")), "/ferrucia");
    assert_eq!(normalize(Some("ferrucia")), "/ferrucia");
    assert_eq!(normalize(Some("ferrucia/")), "/ferrucia");
    assert_eq!(normalize(Some("/apps/irc/")), "/apps/irc");
}

#[laravel::test]
async fn without_a_prefix_the_page_keeps_root_urls(app: Application) {
    let page = app.get("/").await;
    page.assert_ok();
    let body = page.text();
    for asset in ASSETS {
        assert!(body.contains(&format!("=\"{asset}?v=")), "{asset} stays at the root");
    }
    assert!(body.contains("data-base-path=\"\""));
}

#[laravel::test(app = under_ferrucia)]
async fn a_prefix_moves_every_asset_url_under_it(app: Application) {
    let page = app.get("/").await;
    page.assert_ok();
    let body = page.text();
    for asset in ASSETS {
        assert!(body.contains(&format!("=\"/ferrucia{asset}?v=")), "{asset} carries the prefix");
        assert!(!body.contains(&format!("=\"{asset}?v=")), "{asset} has no root URL left");
    }
    assert!(body.contains("data-base-path=\"/ferrucia\""));

    app.get("/style.css").await.assert_ok();
}
