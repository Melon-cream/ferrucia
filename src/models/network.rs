use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Network {
    pub id: i64,
    pub name: String,
    pub server_host: String,
    #[default]
    pub server_port: i64,
    #[default]
    pub use_tls: bool,
    pub encoding: String,
    pub nickname: String,
    pub username: Option<String>,
    pub realname: Option<String>,
    #[serde(skip)]
    pub password: Option<Encrypted<String>>,
    pub sasl_mechanism: Option<String>,
    #[serde(skip)]
    pub sasl_credentials: Option<Encrypted<String>>,
    #[default]
    pub created_at: Timestamp,
    #[default]
    pub updated_at: Timestamp,
}
