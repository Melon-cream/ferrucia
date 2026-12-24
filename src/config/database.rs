use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

pub const DEFAULT_DATABASE_URL: &str = "sqlite://storage/app/database.sqlite?mode=rwc";

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "sqlite",
            ConnectionConfig::new(DEFAULT_DATABASE_URL),
        )
        .apply_env(env);

    database
}
