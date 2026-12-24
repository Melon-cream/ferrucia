use std::path::{Path, PathBuf};

use app::app_key::{self, AppKey, AppKeyError};
use laravel::config::Env;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ferrucia-app-key-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn database_url(dir: &Path) -> String {
    format!("sqlite://{}/ferrucia-client.db?mode=rwc", dir.display())
}

fn env(vars: &[(&str, &str)]) -> Env {
    Env::from_iter(vars.iter().copied())
}

#[test]
fn a_missing_key_is_generated_once_and_read_back_on_the_next_start() {
    let dir = temp_dir("generate");
    let url = database_url(&dir);

    let first = app_key::resolve(&env(&[("DATABASE_URL", &url)])).expect("first start");
    let AppKey::Generated { key, path } = &first else {
        panic!("expected a generated key, got {first:?}");
    };
    assert_eq!(path, &dir.join("app.key"));
    assert!(key.starts_with("base64:"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).expect("key file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    let second = app_key::resolve(&env(&[("DATABASE_URL", &url), ("APP_KEY", "")])).expect("second start");
    assert_eq!(second, AppKey::Loaded { key: key.clone(), path: path.clone() });
}

#[test]
fn the_generated_key_is_the_key_the_application_encrypts_with() {
    let dir = temp_dir("encrypter");
    let url = database_url(&dir);
    let start = |url: &str| {
        app::configure_for_run(&env(&[("DATABASE_URL", url)]))
            .expect("key")
            .replace_env(env(&[("DATABASE_URL", url), ("APP_ENV", "testing")]))
            .create()
    };

    let first = start(&url);
    let second = start(&url);
    let key = first.encrypter().expect("encrypter").key().to_vec();
    assert_eq!(key, second.encrypter().expect("encrypter").key());

    let sealed = first.encrypter().expect("encrypter").encrypt_string("secret").expect("encrypt");
    assert_eq!(second.encrypter().expect("encrypter").decrypt_string(&sealed).expect("decrypt"), "secret");
}

#[test]
fn an_app_key_in_the_environment_wins_and_no_file_is_written() {
    let dir = temp_dir("env");
    let url = database_url(&dir);

    let resolved =
        app_key::resolve(&env(&[("DATABASE_URL", &url), ("APP_KEY", "base64:from-env")])).expect("resolve");

    assert_eq!(resolved, AppKey::FromEnv);
    assert_eq!(resolved.key(), None);
    assert!(!dir.join("app.key").exists());
}

#[test]
fn the_key_never_appears_in_messages() {
    let dir = temp_dir("quiet");
    let generated = app_key::resolve(&env(&[("DATABASE_URL", &database_url(&dir))])).expect("resolve");
    let key = generated.key().expect("key").to_owned();
    let secret = key.trim_start_matches("base64:");

    let notice = generated.notice().expect("notice");
    assert!(notice.contains("app.key"));
    assert!(!notice.contains(secret));
    assert!(!format!("{generated:?}").contains(secret));

    let loaded = app_key::resolve(&env(&[("DATABASE_URL", &database_url(&dir))])).expect("resolve");
    assert_eq!(loaded.notice(), None);
    assert!(!format!("{loaded:?}").contains(secret));
}

#[test]
fn a_broken_key_file_stops_the_start_without_replacing_it() {
    let dir = temp_dir("broken");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("app.key"), "not-a-key\n").expect("write");

    let error = app_key::resolve(&env(&[("DATABASE_URL", &database_url(&dir))])).expect_err("broken");

    assert!(matches!(error, AppKeyError::Invalid(_)));
    assert!(!error.to_string().contains("not-a-key"));
    assert_eq!(std::fs::read_to_string(dir.join("app.key")).expect("read"), "not-a-key\n");
}

#[test]
fn the_key_file_sits_beside_the_sqlite_database() {
    assert_eq!(app_key::key_path("sqlite:///data/ferrucia-client.db?mode=rwc"), Some(PathBuf::from("/data/app.key")));
    assert_eq!(app_key::key_path("sqlite:/data/irc-client.db?mode=rwc"), Some(PathBuf::from("/data/app.key")));
    assert_eq!(
        app_key::key_path("sqlite://storage/app/database.sqlite?mode=rwc"),
        Some(PathBuf::from("storage/app/app.key"))
    );
    assert_eq!(app_key::key_path("sqlite://database.sqlite"), Some(PathBuf::from("app.key")));
    assert_eq!(app_key::key_path("sqlite::memory:"), None);
    assert_eq!(app_key::key_path("postgres://localhost/ferrucia"), None);
}
