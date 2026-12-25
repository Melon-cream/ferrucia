use std::process::{Command, ExitCode, Stdio};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The application's own commands that read the database. A fresh volume has never been
/// migrated when one of them runs before the server, so they migrate first.
const DATABASE_COMMANDS: [&str; 3] = ["token:generate", "token:rotate", "log:import"];

fn main() -> ExitCode {
    if needs_migrations()
        && let Err(code) = migrate()
    {
        return code;
    }

    match app::configure_for_run(&laravel::config::Env::from_process()) {
        Ok(builder) => builder.run(),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn needs_migrations() -> bool {
    std::env::args()
        .skip(1)
        .find(|argument| !argument.starts_with('-'))
        .is_some_and(|command| DATABASE_COMMANDS.contains(&command.as_str()))
}

/// Runs `migrate --force` in a child process, as the container does before it starts the server.
/// Its output goes to stderr so a command's stdout (a printed token) stays alone.
fn migrate() -> Result<(), ExitCode> {
    let program = std::env::current_exe().map_err(|error| {
        eprintln!("could not find the ferrucia binary to run migrations: {error}");
        ExitCode::FAILURE
    })?;
    let status = Command::new(program)
        .args(["migrate", "--force", "--quiet"])
        .stdin(Stdio::null())
        .stdout(Stdio::from(std::io::stderr()))
        .status()
        .map_err(|error| {
            eprintln!("could not run migrations: {error}");
            ExitCode::FAILURE
        })?;

    if status.success() { Ok(()) } else { Err(ExitCode::FAILURE) }
}
