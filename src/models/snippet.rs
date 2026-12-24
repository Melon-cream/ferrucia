use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Snippet {
    pub id: i64,
    pub name: String,
    pub content: String,
    #[default]
    pub created_at: Timestamp,
}
