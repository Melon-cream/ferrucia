use laravel::config::Section;

#[derive(Clone, Debug, Section)]
pub struct PushConfig {
    #[env("VAPID_PUBLIC_KEY")]
    pub public_key: Option<String>,

    #[env("VAPID_PRIVATE_KEY")]
    pub private_key: Option<String>,

    #[env("VAPID_SUBJECT", default = "mailto:admin@localhost")]
    pub subject: String,
}
