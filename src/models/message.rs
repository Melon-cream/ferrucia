use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Message {
    pub id: i64,
    pub network_id: i64,
    pub channel_id: Option<i64>,
    pub message_type: String,
    pub sender_nick: String,
    pub sender_ident: Option<String>,
    pub timestamp: Timestamp,
    pub log_file_path: String,
    pub log_file_line: i64,
    #[default]
    pub is_outgoing: bool,
    #[default]
    pub created_at: Timestamp,
}
