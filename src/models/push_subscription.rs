use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PushSubscription {
    pub id: i64,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    pub user_id: Option<i64>,
    #[default]
    pub created_at: Timestamp,
}
