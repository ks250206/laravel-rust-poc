use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE instruments ADD COLUMN uses TEXT NOT NULL DEFAULT '';
              ALTER TABLE instruments ADD COLUMN specification TEXT NOT NULL DEFAULT '';
              ALTER TABLE instruments ADD COLUMN aliases TEXT NOT NULL DEFAULT '';
              CREATE TABLE favorite_instruments (
                  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                  instrument INTEGER NOT NULL REFERENCES instruments(id) ON DELETE CASCADE,
                  PRIMARY KEY(user_id, instrument)
              );").unprepared().await?;
    tx.query(include_str!("../catalog.sql")).unprepared().await?;
    Ok(())
}
