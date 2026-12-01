use laravel::db::AnyTransaction;
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../operations.sql"))
        .unprepared()
        .await?;
    Ok(())
}
