use std::path::PathBuf;
use std::process::Command;

fn fresh_directory(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("ferrucia-tests")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp directory");
    dir
}

#[test]
fn token_generate_migrates_a_new_database_first() {
    let dir = fresh_directory("cli-fresh-volume");
    let database = dir.join("database.sqlite");

    let output = Command::new(env!("CARGO_BIN_EXE_ferrucia"))
        .arg("token:generate")
        .current_dir(&dir)
        .env("APP_ENV", "production")
        .env("DATABASE_URL", format!("sqlite://{}?mode=rwc", database.display()))
        .env("IRC_TOKEN", "")
        .env("LOG_CHANNEL", "stderr")
        .output()
        .expect("run ferrucia");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "token:generate failed\nstdout: {stdout}\nstderr: {stderr}");
    assert!(!stderr.contains("no such table"), "{stderr}");
    assert_eq!(stdout.trim().len(), 43, "stdout holds only the token: {stdout:?}");

    let _ = std::fs::remove_dir_all(&dir);
}
