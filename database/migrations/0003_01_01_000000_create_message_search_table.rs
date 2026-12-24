use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.driver() != Driver::Sqlite {
        return Ok(());
    }

    tx.query(
        "CREATE VIRTUAL TABLE message_search USING fts5(sender_nick, content, tokenize = 'trigram')",
    )
    .unprepared()
    .await?;

    Ok(())
}
