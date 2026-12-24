use std::io;
use std::path::{Path, PathBuf};

use laravel::config::Env;

use crate::config::push::PushConfig;
use crate::key_file;
use crate::push::vapid::VapidKeys;

pub const KEY_FILE_NAME: &str = "vapid.key";

/// Where the VAPID key pair comes from when the application starts. `Debug` leaves the keys out.
#[derive(PartialEq, Eq)]
pub enum VapidSource {
    /// At least one of `VAPID_PUBLIC_KEY` / `VAPID_PRIVATE_KEY` is set; the env is used as is, so
    /// a half-set pair stays the configuration error it was.
    FromEnv,
    /// Read from the key file written on an earlier start.
    Loaded { public: String, private: String, path: PathBuf },
    /// Generated on this start and written to the key file.
    Generated { public: String, private: String, path: PathBuf },
    /// No keys and nowhere to keep them (an in-memory database).
    Unavailable,
}

#[derive(Debug, thiserror::Error)]
pub enum VapidStoreError {
    #[error("could not read or write the VAPID key file {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("the VAPID key file {0} does not hold a valid key pair; fix or remove it")]
    Invalid(PathBuf),
    #[error("could not generate VAPID keys: {0}")]
    Generate(String),
}

/// Resolves the VAPID key pair for a start with neither variable set: the pair is kept in
/// `vapid.key` (mode 0600, public key then private key, one per line) beside the SQLite database.
/// A broken file stops the start instead of being replaced, since new keys would orphan every
/// existing push subscription.
pub fn resolve(env: &Env) -> Result<VapidSource, VapidStoreError> {
    if env.get::<String>("VAPID_PUBLIC_KEY").is_some() || env.get::<String>("VAPID_PRIVATE_KEY").is_some() {
        return Ok(VapidSource::FromEnv);
    }
    let Some(dir) = key_file::data_dir(env) else {
        return Ok(VapidSource::Unavailable);
    };
    let path = dir.join(KEY_FILE_NAME);
    let io_error = |source| VapidStoreError::Io { path: path.clone(), source };

    if let Some(contents) = key_file::read(&path).map_err(io_error)? {
        return loaded(&path, &contents);
    }

    let (public, private) = VapidKeys::generate().map_err(|error| VapidStoreError::Generate(error.to_string()))?;
    if key_file::create_private(&path, &format!("{public}\n{private}\n")).map_err(io_error)? {
        return Ok(VapidSource::Generated { public, private, path });
    }
    let contents = key_file::read(&path).map_err(io_error)?.unwrap_or_default();
    loaded(&path, &contents)
}

fn loaded(path: &Path, contents: &str) -> Result<VapidSource, VapidStoreError> {
    let mut lines = contents.lines().map(str::trim).filter(|line| !line.is_empty());
    let (Some(public), Some(private), None) = (lines.next(), lines.next(), lines.next()) else {
        return Err(VapidStoreError::Invalid(path.to_owned()));
    };
    let config = PushConfig {
        public_key: Some(public.to_owned()),
        private_key: Some(private.to_owned()),
        subject: String::new(),
    };
    if VapidKeys::from_config(&config).is_err() {
        return Err(VapidStoreError::Invalid(path.to_owned()));
    }

    Ok(VapidSource::Loaded { public: public.to_owned(), private: private.to_owned(), path: path.to_owned() })
}

impl VapidSource {
    /// The `VAPID_PUBLIC_KEY` / `VAPID_PRIVATE_KEY` pair to put into the environment, when this
    /// start supplies one.
    pub fn keys(&self) -> Option<(&str, &str)> {
        match self {
            Self::Loaded { public, private, .. } | Self::Generated { public, private, .. } => {
                Some((public.as_str(), private.as_str()))
            }
            Self::FromEnv | Self::Unavailable => None,
        }
    }

    /// The line to print at startup. It names the file, never a key.
    pub fn notice(&self) -> Option<String> {
        match self {
            Self::Generated { path, .. } => Some(format!("Generated VAPID keys in {}", path.display())),
            _ => None,
        }
    }
}

impl std::fmt::Debug for VapidSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FromEnv => f.write_str("FromEnv"),
            Self::Loaded { path, .. } => f.debug_struct("Loaded").field("path", path).finish_non_exhaustive(),
            Self::Generated { path, .. } => f.debug_struct("Generated").field("path", path).finish_non_exhaustive(),
            Self::Unavailable => f.write_str("Unavailable"),
        }
    }
}
