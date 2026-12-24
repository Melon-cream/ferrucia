use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

/// A new install: no `IRC_TOKEN` in the environment and no token hash in the database.
pub fn without_env_token() -> Application {
    configure().with_env("IRC_TOKEN", "").create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
            ("IRC_TOKEN", "test-token"),
        ])
        .with_env("DATABASE_URL", test_database_url())
        .refresh_database()
}

/// Keeps the test database copies, and the framework's slot locks for them, in the process's own
/// temporary directory. The framework locks slots through files in the temp dir; the copies
/// themselves live next to the configured database, so pointing the tests at the shared
/// workspace would let parallel test processes in different containers use the same slot.
fn test_database_url() -> String {
    let dir = std::env::temp_dir().join("ferrucia-tests");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("database-{}.sqlite", std::process::id()));

    format!("sqlite://{}?mode=rwc", path.display())
}
