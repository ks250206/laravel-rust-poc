use chrono::{FixedOffset, NaiveDate, Timelike, Utc};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

pub type Result<T> = std::result::Result<T, Failure>;
pub struct Failure(pub u16, pub &'static str);
impl From<rusqlite::Error> for Failure {
    fn from(e: rusqlite::Error) -> Self {
        if let rusqlite::Error::SqliteFailure(_, Some(ref detail)) = e {
            match detail.as_str() {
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
pub fn now() -> chrono::DateTime<FixedOffset> {
    Utc::now().with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap())
}
pub fn path() -> PathBuf {
    std::env::var_os("LAB_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|| "data/lab.sqlite3".into())
}
pub fn open() -> rusqlite::Result<Connection> {
    let conn = Connection::open(path())?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(conn)
}
pub fn init() -> anyhow::Result<String> {
    if let Some(parent) = path().parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut conn = open()?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute_batch(include_str!("../database/schema.sql"))?;
    if !tx.query_one(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('bookings') WHERE name='user_id')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        tx.execute_batch(
            "ALTER TABLE bookings ADD COLUMN user_id INTEGER REFERENCES users(id);
                          CREATE INDEX bookings_user ON bookings(user_id,day);",
        )?;
        tx.execute(
            "UPDATE instruments SET description=? WHERE code='SEM-06' AND description=?",
            params![
                "電子光学系を使って試料表面を高倍率で観察する装置です。",
                "電子光学系を点検中です。点検完了まで予約受付を停止しています。"
            ],
        )?;
    }
    use laravel::crypt::{Cipher, Encrypter};
    tx.execute(
        "INSERT OR IGNORE INTO app_settings(name,value) VALUES('app_key',?)",
        [Encrypter::generate_key(Cipher::Aes256Cbc)],
    )?;
    let key = tx.query_one(
        "SELECT value FROM app_settings WHERE name='app_key'",
        [],
        |r| r.get(0),
    )?;
    if tx.query_one("SELECT count(*) FROM instruments", [], |r| {
        r.get::<_, i64>(0)
    })? == 0
    {
        tx.execute_batch(include_str!("../database/instruments.sql"))?;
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
                tx.execute("INSERT INTO bookings(instrument,day,start,finish,researcher,purpose,owner) VALUES(?,?,?,?,?,?,'sample')",
                    params![instrument,day,start,finish,name,purpose])?;
            }
        }
    }
    tx.commit()?;
    Ok(key)
}
fn date(day: &str) -> Result<NaiveDate> {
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
pub fn save(id: Option<i64>, b: Booking, user: crate::accounts::User) -> Result<Value> {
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
    let mut conn = open()?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if !tx.query_one(
        "SELECT EXISTS(SELECT 1 FROM instruments WHERE id=?)",
        [b.instrument],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Failure(404, "装置が見つかりません。"));
    }
    if let Some(id) = id {
        remove_editable(&tx, id, user.id)?;
    }
    tx.execute("INSERT INTO bookings(id,instrument,day,start,finish,researcher,purpose,user_id,owner) VALUES(?,?,?,?,?,?,?,?,'')",
        params![id,b.instrument,b.day,b.start,b.finish,name,purpose,user.id])?;
    let saved_id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(json!({"id":saved_id}))
}
pub fn cancel(id: i64, owner: i64) -> Result<Value> {
    remove_editable(&open()?, id, owner)?;
    Ok(json!({"ok":true}))
}
fn remove_editable(conn: &Connection, id: i64, owner: i64) -> Result<()> {
    let current = now();
    let changed = conn.execute(
        "DELETE FROM bookings WHERE id=? AND user_id=? AND (day>? OR (day=? AND start>=?))",
        params![
            id,
            owner,
            current.date_naive().to_string(),
            current.date_naive().to_string(),
            current.hour() * 60 + current.minute()
        ],
    )?;
    if changed == 0 {
        return Err(Failure(409, "この予約は変更・取消できません。"));
    }
    Ok(())
}
pub fn state(day: String, owner: i64) -> Result<Value> {
    date(&day)?;
    let mut conn = open()?;
    let tx = conn.transaction()?;
    let instruments=tx.prepare("SELECT * FROM instruments ORDER BY id")?.query_map([],|r|Ok(json!({
        "id":r.get::<_,i64>(0)?,"code":r.get::<_,String>(1)?,"name":r.get::<_,String>(2)?,
        "category":r.get::<_,String>(3)?,"room":r.get::<_,String>(4)?,"servicing":r.get::<_,bool>(5)?,"description":r.get::<_,String>(6)?
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let current = now();
    let today = current.date_naive().to_string();
    let bookings=tx.prepare("SELECT id,instrument,day,start,finish,researcher,purpose,COALESCE(user_id=?,0) FROM bookings WHERE day=? OR day=? OR user_id=? ORDER BY day,start,id")?
        .query_map(params![owner,day,today,owner],|r|Ok(json!({
            "id":r.get::<_,i64>(0)?,"instrument":r.get::<_,i64>(1)?,"day":r.get::<_,String>(2)?,
            "start":r.get::<_,i32>(3)?,"finish":r.get::<_,i32>(4)?,"researcher":r.get::<_,String>(5)?,
            "purpose":r.get::<_,String>(6)?,"mine":r.get::<_,bool>(7)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(
        json!({"instruments":instruments,"bookings":bookings,"today":today,"minute":current.hour()*60+current.minute()}),
    )
}
