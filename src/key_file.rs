use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use laravel::config::Env;

use crate::config::database::DEFAULT_DATABASE_URL;

/// The directory of the SQLite database file, where generated keys are kept so they live on the
/// same volume as the data they protect. `None` for an in-memory or non-SQLite database.
pub fn data_dir(env: &Env) -> Option<PathBuf> {
    let database_url = env
        .get::<String>("DATABASE_URL")
        .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_owned());
    sqlite_dir(&database_url)
}

pub fn sqlite_dir(database_url: &str) -> Option<PathBuf> {
    let rest = database_url
        .strip_prefix("sqlite://")
        .or_else(|| database_url.strip_prefix("sqlite:"))?;
    let file = rest.split('?').next().unwrap_or_default();
    if file.is_empty() || file.starts_with(':') {
        return None;
    }

    Some(Path::new(file).parent().unwrap_or(Path::new("")).to_owned())
}

/// The file's contents, or `None` when it does not exist.
pub fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes a new file readable only by its owner (0600). Returns `false`, writing nothing, when
/// another process created the file first.
pub fn create_private(path: &Path, contents: &str) -> io::Result<bool> {
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }

    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    };
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;
    Ok(true)
}
