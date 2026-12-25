use laravel::config::Section;

/// The path a reverse proxy serves the app under, such as `/ferrucia` for Caddy's
/// `handle_path /ferrucia/*`. The proxy strips it from requests, so routes stay unprefixed and
/// only URLs the app hands out carry it. Not `APP_BASE_PATH`: the framework already reads that as
/// the application's directory on disk.
#[derive(Clone, Debug, Section)]
pub struct BasePathConfig {
    #[env("APP_PATH_PREFIX")]
    pub path_prefix: Option<String>,
}

impl BasePathConfig {
    pub fn base_path(&self) -> String {
        normalize(self.path_prefix.as_deref())
    }
}

/// `""` for no prefix; otherwise one leading `/` and no trailing `/` (`ferrucia/` → `/ferrucia`).
pub fn normalize(raw: Option<&str>) -> String {
    let trimmed = raw.unwrap_or_default().trim().trim_end_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!("/{trimmed}")
    }
}
