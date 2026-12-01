use laravel::db::AnyTransaction;
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../schema.sql")).unprepared().await?;
    let exists = tx
        .query("SELECT name FROM pragma_table_info('bookings') WHERE name='user_id'")
        .select()
        .await?;
    if exists.is_empty() {
        tx.query(
            "ALTER TABLE bookings ADD COLUMN user_id INTEGER REFERENCES users(id);
                  CREATE INDEX bookings_user ON bookings(user_id,day);",
        )
        .unprepared()
        .await?;
    }
    tx.query("UPDATE instruments SET description='電子光学系を使って試料表面を高倍率で観察する装置です。'
              WHERE code='SEM-06' AND description='電子光学系を点検中です。点検完了まで予約受付を停止しています。'").statement().await?;
    Ok(())
}
