use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("push_subscriptions", |table| {
            table.id();
            table.text("endpoint").unique();
            table.string("p256dh");
            table.string("auth");
            table.integer("user_id").nullable();
            table.timestamp("created_at").use_current();
        })
        .await?;

    tx.schema()
        .create("highlight_words", |table| {
            table.id();
            table.string("word").unique();
            table.boolean("is_regex").default(false);
            table.boolean("is_enabled").default(true);
            table.timestamp("created_at").use_current();
        })
        .await
}
