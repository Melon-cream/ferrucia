use laravel::config::Section;

#[derive(Clone, Debug, Section)]
pub struct TrustConfig {
    #[env("TRUSTED_HOSTS")]
    pub trusted_hosts: Option<String>,

    #[env("TRUST_PROXY", default = false)]
    pub trust_proxy: bool,
}

/// The middleware decisions derived from `TrustConfig`, kept separate from `MiddlewareConfig` so
/// the wiring can be tested without booting a production application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustSettings {
    /// `None` leaves the framework default (`APP_URL`'s host); `Some` replaces it via
    /// `middleware.trust_hosts`.
    pub hosts: Option<Vec<String>>,
    /// `true` trusts `X-Forwarded-*` from any proxy via `middleware.trust_proxies(["*"])`.
    pub trust_proxy: bool,
}

impl TrustSettings {
    pub fn from_config(config: &TrustConfig) -> Self {
        Self {
            hosts: trusted_hosts(config.trusted_hosts.as_deref()),
            trust_proxy: config.trust_proxy,
        }
    }
}

/// Splits `TRUSTED_HOSTS` (comma separated, `*` allows any host) into host patterns.
/// Returns `None` when nothing is configured so the framework default (`APP_URL`'s host) stays.
pub fn trusted_hosts(raw: Option<&str>) -> Option<Vec<String>> {
    let hosts: Vec<String> = raw
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
        .collect();

    if hosts.is_empty() { None } else { Some(hosts) }
}
