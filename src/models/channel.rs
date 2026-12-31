use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Channel {
    pub id: i64,
    pub network_id: i64,
    pub name: String,
    pub topic: Option<String>,
    #[default]
    pub joined: bool,
    #[default]
    pub exclude_from_all_logs: bool,
    pub position: Option<i64>,
    #[default]
    pub created_at: Timestamp,
}
