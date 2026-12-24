use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("networks", |table| {
            table.id();
            table.string("name").unique();
            table.string("server_host");
            table
                .integer("server_port")
                .default(6667);
            table.boolean("use_tls").default(true);
            table.string("encoding").default("utf-8");
            table.string("nickname");
            table.string("username").nullable();
            table.string("realname").nullable();
            table.string("password").nullable();
            table.string("sasl_mechanism").nullable();
            table.string("sasl_credentials").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("channels", |table| {
            table.id();
            table.foreign_id("network_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("topic").nullable();
            table.boolean("joined").default(false);
            table.timestamp("created_at").use_current();

            table.unique(["network_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("messages", |table| {
            table.id();
            table.foreign_id("network_id").constrained().cascade_on_delete();
            table.foreign_id("channel_id").nullable().constrained().cascade_on_delete();
            table.string("message_type");
            table.string("sender_nick");
            table.string("sender_ident").nullable();
            table.timestamp("timestamp");
            table.string("log_file_path");
            table.integer("log_file_line");
            table.boolean("is_outgoing").default(false);
            table.timestamp("created_at").use_current();

            table.index(["channel_id", "timestamp"]);
        })
        .await
}
