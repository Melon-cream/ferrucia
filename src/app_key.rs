use std::io;
use std::path::{Path, PathBuf};

use laravel::config::Env;
use laravel::crypt::{Cipher, Encrypter};

use crate::key_file;

pub const KEY_FILE_NAME: &str = "app.key";

/// Where `APP_KEY` comes from when the application starts. `Debug` leaves the key out.
#[derive(PartialEq, Eq)]
pub enum AppKey {
    /// `APP_KEY` is set in the environment or `.env`; it is used as is.
    FromEnv,
    /// Read from the key file written on an earlier start.
    Loaded { key: String, path: PathBuf },
    /// Generated on this start and written to the key file.
    Generated { key: String, path: PathBuf },
    /// No key and nowhere to keep one (an in-memory database).
    Unavailable,
}

#[derive(Debug, thiserror::Error)]
pub enum AppKeyError {
    #[error("could not read or write the application key file {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("the application key file {0} does not hold a `base64:` key; fix or remove it")]
    Invalid(PathBuf),
}

/// Resolves `APP_KEY` for a start without one: the env wins, otherwise the key is kept in
/// `app.key` (mode 0600) beside the SQLite database, so it survives a recreated container on the
/// same volume.
pub fn resolve(env: &Env) -> Result<AppKey, AppKeyError> {
    if env.get::<String>("APP_KEY").is_some() {
        return Ok(AppKey::FromEnv);
    }
    let Some(dir) = key_file::data_dir(env) else {
        return Ok(AppKey::Unavailable);
    };
    let cipher = env.get::<Cipher>("APP_CIPHER").unwrap_or(Cipher::Aes256Cbc);

    load_or_generate(&dir.join(KEY_FILE_NAME), cipher)
}

/// The key file for a SQLite URL: `app.key` in the database file's directory.
pub fn key_path(database_url: &str) -> Option<PathBuf> {
    key_file::sqlite_dir(database_url).map(|dir| dir.join(KEY_FILE_NAME))
}

fn load_or_generate(path: &Path, cipher: Cipher) -> Result<AppKey, AppKeyError> {
    let io_error = |source| AppKeyError::Io { path: path.to_owned(), source };

    if let Some(contents) = key_file::read(path).map_err(io_error)? {
        return loaded(path, &contents);
    }

    let key = Encrypter::generate_key(cipher);
    if key_file::create_private(path, &format!("{key}\n")).map_err(io_error)? {
        return Ok(AppKey::Generated { key, path: path.to_owned() });
    }
    let contents = key_file::read(path).map_err(io_error)?.unwrap_or_default();
    loaded(path, &contents)
}

fn loaded(path: &Path, contents: &str) -> Result<AppKey, AppKeyError> {
    let key = contents.trim();
    if !key.starts_with("base64:") || key.len() == "base64:".len() {
        return Err(AppKeyError::Invalid(path.to_owned()));
    }

    Ok(AppKey::Loaded { key: key.to_owned(), path: path.to_owned() })
}

impl AppKey {
    /// The key to put into the environment, when this start supplies one.
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::Loaded { key, .. } | Self::Generated { key, .. } => Some(key),
            Self::FromEnv | Self::Unavailable => None,
        }
    }

    /// The line to print at startup. It names the file, never the key.
    pub fn notice(&self) -> Option<String> {
        match self {
            Self::Generated { path, .. } => Some(format!("Generated an application key in {}", path.display())),
            _ => None,
        }
    }
}

impl std::fmt::Debug for AppKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FromEnv => f.write_str("FromEnv"),
            Self::Loaded { path, .. } => f.debug_struct("Loaded").field("path", path).finish_non_exhaustive(),
            Self::Generated { path, .. } => f.debug_struct("Generated").field("path", path).finish_non_exhaustive(),
            Self::Unavailable => f.write_str("Unavailable"),
        }
    }
}
