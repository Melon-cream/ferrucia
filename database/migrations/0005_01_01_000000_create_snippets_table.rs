use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("snippets", |table| {
            table.id();
            table.string("name").unique();
            table.text("content");
            table.timestamp("created_at").use_current();
        })
        .await
}
