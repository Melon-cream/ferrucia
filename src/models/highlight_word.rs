use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct HighlightWord {
    pub id: i64,
    pub word: String,
    #[default]
    pub is_regex: bool,
    #[default]
    pub is_enabled: bool,
    #[default]
    pub created_at: Timestamp,
}
