use chrono::{FixedOffset, NaiveDate, Timelike, Utc};
use laravel::db::{
    self,
    sqlx::{
        self, Connection as _, Sqlite,
        pool::PoolConnection,
        sqlite::{SqliteConnectOptions, SqliteConnection, SqliteJournalMode},
    },
    values,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub type Result<T> = std::result::Result<T, Failure>;
#[derive(Debug)]
pub struct Failure(pub u16, pub &'static str);
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(ref detail) = e {
            match detail.message() {
                "overlap" => {
                    return Failure(409, "この時間帯は予約済みです。別の枠を選んでください。");
                }
                "maintenance" => return Failure(409, "メンテナンス中の装置です。"),
                _ => {}
            }
        }
        eprintln!("SQLite: {e}");
        Failure(500, "データベースを利用できません。")
    }
}
impl From<laravel::Error> for Failure {
    fn from(e: laravel::Error) -> Self {
        eprintln!("database: {e}");
        Failure(500, "データベースを利用できません。")
    }
}
pub fn now() -> chrono::DateTime<FixedOffset> {
    Utc::now().with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap())
}
pub fn path() -> PathBuf {
    std::env::var_os("LAB_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|| "data/lab.sqlite3".into())
}
/// Connection settings shared by Laravel's pool and the pre-boot key setup.
pub fn options(path: impl AsRef<Path>) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(path)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5))
}

/// SQLite's default `BEGIN` is deferred: a transaction that reads before it writes can fail with
/// `SQLITE_BUSY` when another writer commits in between, and the busy timeout doesn't help. Booking
/// changes take the write lock up front so they wait their turn instead.
pub const IMMEDIATE: &str = "BEGIN IMMEDIATE";

/// Check out a native SQLx connection from Laravel's pool for a `BEGIN IMMEDIATE` transaction:
///
/// ```ignore
/// let mut conn = store::writer().await?;
/// let mut tx = conn.begin_with(store::IMMEDIATE).await?;
/// ```
///
/// Dropping the transaction without committing it rolls it back.
pub async fn writer() -> laravel::Result<PoolConnection<Sqlite>> {
    db::default_connection_for::<Sqlite>()?.acquire().await
}

/// Create the database file and its encryption key before Laravel boots, because the key is part
/// of Laravel's configuration.
pub fn key() -> anyhow::Result<String> {
    if let Some(parent) = path().parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            use laravel::crypt::{Cipher, Encrypter};
            let mut conn = SqliteConnection::connect_with(
                &options(path())
                    .create_if_missing(true)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await?;
            let mut tx = conn.begin_with(IMMEDIATE).await?;
            sqlx::query(
                "CREATE TABLE IF NOT EXISTS app_settings (name TEXT PRIMARY KEY,value TEXT NOT NULL)",
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query("INSERT OR IGNORE INTO app_settings(name,value) VALUES('app_key',?)")
                .bind(Encrypter::generate_key(Cipher::Aes256Cbc))
                .execute(&mut *tx)
                .await?;
            let key: String =
                sqlx::query_scalar("SELECT value FROM app_settings WHERE name='app_key'")
                    .fetch_one(&mut *tx)
                    .await?;
            tx.commit().await?;
            conn.close().await?;
            Ok(key)
        })
}

/// Demo instruments and bookings for an empty database. `migrate --seed` runs this in one
/// transaction, and startup holds a file lock around it so processes seed one at a time.
#[db::seeder(default)]
pub async fn demo() -> laravel::Result<()> {
    if db::table("instruments").exists().await? {
        return Ok(());
    }
    let connection = db::default_connection()?;
    connection
        .query(include_str!("../database/instruments.sql"))
        .unprepared()
        .await?;
    connection
        .query(include_str!("../database/catalog.sql"))
        .unprepared()
        .await?;
    let mut rows = Vec::new();
    for offset in 0..3 {
        let day = (now().date_naive() + chrono::Duration::days(offset)).to_string();
        for (instrument, start, finish, name, purpose) in [
            (1, 540, 660, "佐藤 葵", "試料の観察"),
            (1, 810, 960, "中村 凛", "画像取得"),
            (2, 600, 720, "鈴木 悠", "試料分離"),
            (3, 540, 750, "田中 蓮", "成分分析"),
            (3, 840, 1020, "高橋 杏", "定量分析"),
            (4, 720, 840, "伊藤 澪", "吸収スペクトル測定"),
            (5, 900, 1020, "渡辺 陸", "温度試験"),
        ] {
            rows.push(values! {
                instrument: instrument,
                day: day.clone(),
                start: start,
                finish: finish,
                researcher: name,
                purpose: purpose,
                owner: "sample",
            });
        }
    }
    db::table("bookings").insert(rows).await?;
    Ok(())
}
pub fn date(day: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .ok()
        .filter(|d| d.to_string() == day)
        .ok_or(Failure(422, "日付を確認してください。"))
}
#[derive(Deserialize, laravel::validation::Validate)]
pub struct Booking {
    pub instrument: i64,
    pub day: String,
    pub start: i32,
    pub finish: i32,

    pub purpose: String,
}
pub async fn save(id: Option<i64>, b: Booking, user: crate::accounts::User) -> Result<Value> {
    let day = date(&b.day)?;
    let current = now();
    if day < current.date_naive()
        || (day == current.date_naive()
            && b.start < (current.hour() * 60 + current.minute()) as i32)
    {
        return Err(Failure(422, "過去の時間帯には予約できません。"));
    }
    if b.start < 480
        || b.finish > 1200
        || b.start >= b.finish
        || b.start % 30 != 0
        || b.finish % 30 != 0
    {
        return Err(Failure(
            422,
            "08:00〜20:00 の範囲で、30分単位の時間帯を指定してください。",
        ));
    }
    let name = &user.name;
    let purpose = b.purpose.trim();
    if purpose.is_empty() || purpose.chars().count() > 160 {
        return Err(Failure(422, "利用目的（160文字以内）を入力してください。"));
    }
    let mut conn = writer().await?;
    let mut tx = conn.begin_with(IMMEDIATE).await?;
    match sqlx::query_scalar::<_, bool>("SELECT servicing FROM instruments WHERE id=?")
        .bind(b.instrument)
        .fetch_optional(&mut *tx)
        .await?
    {
        None => return Err(Failure(404, "装置が見つかりません。")),
        Some(true) => return Err(Failure(409, "メンテナンス中の装置です。")),
        Some(false) => {}
    }
    if !crate::operations::permitted(&mut tx, user.id, b.instrument, &b.day).await? {
        return Err(Failure(
            403,
            "この装置は講習修了または利用日の例外承認が必要です。",
        ));
    }
    crate::operations::reconcile(&mut tx).await?;
    let held: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM waitlist WHERE status='offered' AND instrument=? AND day=? AND start<? AND finish>?)",
    )
    .bind(b.instrument)
    .bind(&b.day)
    .bind(b.finish)
    .bind(b.start)
    .fetch_one(&mut *tx)
    .await?;
    if held {
        return Err(Failure(409, "この枠はキャンセル待ちの方に案内中です。"));
    }
    if let Some(id) = id {
        remove_editable(&mut tx, id, user.id).await?;
    }
    let saved_id = sqlx::query("INSERT INTO bookings(id,instrument,day,start,finish,researcher,purpose,user_id,owner) VALUES(?,?,?,?,?,?,?,?,'')")
        .bind(id)
        .bind(b.instrument)
        .bind(&b.day)
        .bind(b.start)
        .bind(b.finish)
        .bind(name)
        .bind(purpose)
        .bind(user.id)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    crate::operations::reconcile(&mut tx).await?;
    tx.commit().await?;
    Ok(json!({"id":saved_id}))
}
pub async fn cancel(id: i64, owner: i64) -> Result<Value> {
    let mut conn = writer().await?;
    let mut tx = conn.begin_with(IMMEDIATE).await?;
    remove_editable(&mut tx, id, owner).await?;
    crate::operations::reconcile(&mut tx).await?;
    tx.commit().await?;
    Ok(json!({"ok":true}))
}
async fn remove_editable(conn: &mut SqliteConnection, id: i64, owner: i64) -> Result<()> {
    let current = now();
    let today = current.date_naive().to_string();
    let changed = sqlx::query(
        "DELETE FROM bookings WHERE id=? AND user_id=? AND (day>? OR (day=? AND start>=?))",
    )
    .bind(id)
    .bind(owner)
    .bind(&today)
    .bind(&today)
    .bind(current.hour() * 60 + current.minute())
    .execute(conn)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(Failure(409, "この予約は変更・取消できません。"));
    }
    Ok(())
}
