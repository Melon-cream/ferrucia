use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct ApiToken {
    pub id: i64,
    pub token_hash: String,
    #[default]
    pub created_at: Timestamp,
}
