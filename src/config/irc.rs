use laravel::config::Section;

#[derive(Clone, Debug, Section)]
pub struct IrcConfig {
    #[env("IRC_TOKEN")]
    pub token: Option<String>,

    #[env("LOG_DIR")]
    pub log_dir: Option<String>,

    #[env("LOG_TIMEZONE", default = "Asia/Tokyo")]
    pub log_timezone: String,

    #[env("IRC_FLOOD_BURST", default = 4)]
    pub flood_burst: usize,

    #[env("IRC_FLOOD_DELAY_MS", default = 1000)]
    pub flood_delay_ms: u64,

    #[env("IRC_FLOOD_LIMIT", default = 100)]
    pub flood_limit: usize,

    #[env("LOG_PATH_TEMPLATE", default = crate::log::storage::DEFAULT_LOG_PATH_TEMPLATE.to_owned())]
    pub log_path_template: String,

    #[env("LOG_EXCLUDE_NICKS")]
    pub log_exclude_nicks: Option<String>,
}
