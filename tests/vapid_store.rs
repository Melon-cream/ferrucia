use std::path::{Path, PathBuf};

use app::config::push::PushConfig;
use app::push::vapid::VapidKeys;
use app::push::vapid_store::{self, VapidSource, VapidStoreError};
use laravel::config::Env;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ferrucia-vapid-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn database_url(dir: &Path) -> String {
    format!("sqlite://{}/ferrucia-client.db?mode=rwc", dir.display())
}

fn env(vars: &[(&str, &str)]) -> Env {
    Env::from_iter(vars.iter().copied())
}

fn usable(public: &str, private: &str) -> bool {
    VapidKeys::from_config(&PushConfig {
        public_key: Some(public.to_owned()),
        private_key: Some(private.to_owned()),
        subject: "mailto:test@localhost".to_owned(),
    })
    .is_ok()
}

#[test]
fn missing_keys_are_generated_once_and_reused_on_the_next_start() {
    let dir = temp_dir("generate");
    let url = database_url(&dir);

    let first = vapid_store::resolve(&env(&[("DATABASE_URL", &url)])).expect("first start");
    let VapidSource::Generated { public, private, path } = &first else {
        panic!("expected generated keys, got {first:?}");
    };
    assert_eq!(path, &dir.join("vapid.key"));
    assert!(usable(public, private));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).expect("key file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    let second = vapid_store::resolve(&env(&[
        ("DATABASE_URL", &url),
        ("VAPID_PUBLIC_KEY", ""),
        ("VAPID_PRIVATE_KEY", ""),
    ]))
    .expect("second start");
    assert_eq!(
        second,
        VapidSource::Loaded { public: public.clone(), private: private.clone(), path: path.clone() }
    );
}

#[test]
fn the_application_starts_with_the_stored_pair() {
    let dir = temp_dir("app");
    let url = database_url(&dir);
    let app = app::configure_for_run(&env(&[("DATABASE_URL", &url)]))
        .expect("keys")
        .replace_env(env(&[("DATABASE_URL", &url), ("APP_ENV", "testing")]))
        .create();

    let stored = std::fs::read_to_string(dir.join("vapid.key")).expect("key file");
    let public = stored.lines().next().expect("public line");
    assert_eq!(app.config().section::<PushConfig>().public_key.as_deref(), Some(public));
}

#[test]
fn keys_in_the_environment_win_and_no_file_is_written() {
    let dir = temp_dir("env");
    let (public, private) = VapidKeys::generate().expect("keys");

    let resolved = vapid_store::resolve(&env(&[
        ("DATABASE_URL", &database_url(&dir)),
        ("VAPID_PUBLIC_KEY", &public),
        ("VAPID_PRIVATE_KEY", &private),
    ]))
    .expect("resolve");

    assert_eq!(resolved, VapidSource::FromEnv);
    assert_eq!(resolved.keys(), None);
    assert!(!dir.join("vapid.key").exists());
}

#[test]
fn a_half_set_pair_is_left_as_a_configuration_error() {
    let dir = temp_dir("half");
    let (public, private) = VapidKeys::generate().expect("keys");

    for vars in [[("VAPID_PUBLIC_KEY", public.as_str())], [("VAPID_PRIVATE_KEY", private.as_str())]] {
        let mut all = vec![("DATABASE_URL", database_url(&dir))];
        all.extend(vars.iter().map(|(key, value)| (*key, (*value).to_owned())));
        let resolved = vapid_store::resolve(&Env::from_iter(all)).expect("resolve");

        assert_eq!(resolved, VapidSource::FromEnv);
        assert_eq!(resolved.keys(), None);
    }
    assert!(!dir.join("vapid.key").exists());

    let app = app::configure_for_run(&env(&[("DATABASE_URL", &database_url(&dir)), ("VAPID_PUBLIC_KEY", &public)]))
        .expect("start")
        .replace_env(env(&[
            ("DATABASE_URL", &database_url(&dir)),
            ("APP_ENV", "testing"),
            ("VAPID_PUBLIC_KEY", &public),
        ]))
        .create();
    let config = app.config().section::<PushConfig>();
    assert_eq!(config.private_key, None);
    assert!(VapidKeys::from_config(config).is_err());
}

#[test]
fn a_broken_key_file_stops_the_start_without_replacing_it() {
    for (name, contents) in [("one-line", "only-one-line\n"), ("garbage", "not-a-key\nnot-a-key-either\n")] {
        let dir = temp_dir(name);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("vapid.key"), contents).expect("write");

        let error = vapid_store::resolve(&env(&[("DATABASE_URL", &database_url(&dir))])).expect_err("broken");
        assert!(matches!(error, VapidStoreError::Invalid(_)), "{name}: {error:?}");
        assert!(app::configure_for_run(&env(&[("DATABASE_URL", &database_url(&dir))])).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("vapid.key")).expect("read"), contents);
    }
}

#[test]
fn the_private_key_never_appears_in_messages() {
    let dir = temp_dir("quiet");
    let generated = vapid_store::resolve(&env(&[("DATABASE_URL", &database_url(&dir))])).expect("resolve");
    let (_, private) = generated.keys().expect("keys");
    let private = private.to_owned();

    let notice = generated.notice().expect("notice");
    assert!(notice.contains("vapid.key"));
    assert!(!notice.contains(&private));
    assert!(!format!("{generated:?}").contains(&private));

    let loaded = vapid_store::resolve(&env(&[("DATABASE_URL", &database_url(&dir))])).expect("resolve");
    assert_eq!(loaded.notice(), None);
    assert!(!format!("{loaded:?}").contains(&private));
}
