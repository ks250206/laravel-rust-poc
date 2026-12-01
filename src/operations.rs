use crate::{
    accounts::{self, User},
    store,
};
use laravel::{
    auth::{Authenticated, Authorizable, policy},
    http::Json,
    routing::Params,
    validation::Validate,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};

fn conflict(msg: &'static str) -> laravel::Error {
    laravel::abort_with(409, msg)
}
pub fn permitted(c: &Connection, user: i64, device: i64, day: &str) -> rusqlite::Result<bool> {
    c.query_one(
        "SELECT category != '顕微鏡' OR EXISTS (
            SELECT 1 FROM access_requests
            WHERE user_id=?1 AND instrument=?2 AND status='approved' AND (kind='training' OR day=?3)
         ) FROM instruments WHERE id=?2",
        params![user, device, day],
        |row| row.get(0),
    )
}

/// Run inside a write transaction so releases, offers and new bookings share the same ordering.
pub fn reconcile(c: &Connection) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE waitlist SET status='expired'
         WHERE status IN ('waiting','offered') AND (
           unixepoch(day,'-9 hours') + start*60 <= unixepoch()
           OR (status='offered' AND deadline <= unixepoch())
         )",
        [],
    )?;
    let mut waiting = c.prepare(
        "SELECT w.id FROM waitlist w JOIN instruments i ON i.id=w.instrument
         WHERE w.status='waiting' AND NOT i.servicing AND NOT EXISTS (
             SELECT 1 FROM bookings b WHERE b.instrument=w.instrument AND b.day=w.day
             AND b.start<w.finish AND w.start<b.finish
         ) ORDER BY w.id",
    )?;
    let ids = waiting
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        c.execute(
            "UPDATE waitlist AS w SET status='offered',
             deadline=min(unixepoch()+900, unixepoch(day,'-9 hours')+start*60)
             WHERE id=? AND NOT EXISTS (
                 SELECT 1 FROM waitlist h WHERE h.status='offered' AND h.instrument=w.instrument
                 AND h.day=w.day AND h.start<w.finish AND w.start<h.finish
             )",
            [id],
        )?;
    }
    Ok(())
}
#[derive(Deserialize, Validate)]
pub struct Join {
    booking: i64,
    day: Option<String>,
    instrument: Option<i64>,
    start: Option<i64>,
    finish: Option<i64>,
    purpose: String,
}
pub async fn join(
    user: Authenticated<User>,
    Json(form): Json<Join>,
) -> laravel::Result<Json<Value>> {
    let purpose = form.purpose.trim().to_owned();
    laravel::abort_unless(!purpose.is_empty() && purpose.chars().count() <= 160, 422)?;
    accounts::query(move |mut c| {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (instrument, day, start, finish): (i64, String, i64, i64) = tx
            .query_row(
                "SELECT instrument,day,start,finish FROM bookings
             WHERE id=? AND user_id IS NOT ? AND unixepoch(day,'-9 hours')+start*60 > unixepoch()",
                params![form.booking, user.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or_else(|| conflict("この予約はキャンセル待ちを受け付けていません。"))?;
        if form.day.as_ref().is_some_and(|expected| expected != &day)
            || form
                .instrument
                .is_some_and(|expected| expected != instrument)
        {
            return Err(conflict(
                "予約先が変更されています。空き枠を検索し直してください。",
            ));
        }
        let (start, finish) = match (form.start, form.finish) {
            (None, None) => (start, finish),
            (Some(from), Some(to))
                if start <= from && from < to && to <= finish && from % 30 == 0 && to % 30 == 0 =>
            {
                (from, to)
            }
            _ => {
                return Err(laravel::abort_with(
                    422,
                    "対象の予約内で30分単位の時間帯を選んでください。",
                ));
            }
        };
        laravel::abort_unless(permitted(&tx, user.id, instrument, &day)?, 403)?;
        let inserted = tx.execute(
            "INSERT INTO waitlist(user_id,instrument,day,start,finish,purpose)
             VALUES(?,?,?,?,?,?) ON CONFLICT DO NOTHING",
            params![user.id, instrument, day, start, finish, purpose],
        )?;
        if inserted == 0 {
            return Err(conflict("この枠のキャンセル待ちには登録済みです。"));
        }
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(Json(json!({"id": id})))
    })
    .await
}

pub async fn withdraw(
    user: Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Json<Value>> {
    accounts::query(move |mut c| {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        reconcile(&tx)?;
        let changed = tx.execute(
            "UPDATE waitlist SET status='withdrawn'
             WHERE id=? AND user_id=? AND status IN ('offered','waiting')",
            params![id, user.id],
        )?;
        if changed == 0 {
            tx.commit()?;
            return Err(conflict("このキャンセル待ちは終了しています。"));
        }
        reconcile(&tx)?;
        tx.commit()?;
        Ok(Json(json!({"ok":true})))
    })
    .await
}
pub async fn accept(
    user: Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Json<Value>> {
    accounts::query(move |mut c| {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        reconcile(&tx)?;
        let booked = tx.execute(
            "INSERT INTO bookings(instrument,day,start,finish,purpose,user_id,researcher,owner)
             SELECT w.instrument,w.day,w.start,w.finish,w.purpose,w.user_id,?,''
             FROM waitlist w JOIN instruments i ON i.id=w.instrument
             WHERE w.id=? AND w.user_id=? AND w.status='offered' AND NOT i.servicing",
            params![user.name, id, user.id],
        )?;
        if booked == 0 {
            tx.commit()?;
            return Err(conflict("この優先枠は現在確定できません。"));
        }
        let booking = tx.last_insert_rowid();
        tx.execute("UPDATE waitlist SET status='booked' WHERE id=?", [id])?;
        tx.commit()?;
        Ok(Json(json!({"id":booking})))
    })
    .await
}

struct ReviewPolicy;
#[policy]
impl ReviewPolicy {
    fn review(user: &User, manager: &Option<i64>) -> bool {
        user.role == "admin" || *manager == Some(user.id)
    }
    fn assign(user: &User) -> bool {
        user.role == "admin"
    }
}
#[derive(Deserialize, Validate)]
pub struct Manager {
    email: Option<String>,
}
pub async fn manager(
    user: Authenticated<User>,
    Params(id): Params<i64>,
    Json(form): Json<Manager>,
) -> laravel::Result<Json<Value>> {
    user.authorize(ReviewPolicy::assign, ()).await?;
    accounts::query(move |c| {
        let email = form.email.as_deref().unwrap_or_default().trim();
        let manager = if email.is_empty() {
            None
        } else {
            Some(
                c.query_row("SELECT id FROM users WHERE email=?", [email], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?
                .ok_or_else(|| laravel::abort_with(404, "登録済みの利用者が見つかりません。"))?,
            )
        };
        laravel::abort_unless(
            c.execute(
                "UPDATE instruments SET manager_id=? WHERE id=?",
                params![manager, id],
            )? == 1,
            404,
        )?;
        Ok(Json(json!({"ok":true})))
    })
    .await
}
#[derive(Deserialize, Validate)]
pub struct Application {
    instrument: i64,
    kind: String,
    day: Option<String>,
    reason: String,
}
pub async fn apply(
    user: Authenticated<User>,
    Json(form): Json<Application>,
) -> laravel::Result<Json<Value>> {
    let reason = form.reason.trim().to_owned();
    laravel::abort_unless(!reason.is_empty() && reason.chars().count() <= 200, 422)?;
    let day = match form.kind.as_str() {
        "training" => String::new(),
        "exception" => {
            let selected = form.day.unwrap_or_default();
            let day = store::date(&selected).map_err(|e| laravel::abort_with(e.0, e.1))?;
            laravel::abort_unless(day >= store::now().date_naive(), 422)?;
            selected
        }
        _ => return Err(laravel::abort_with(422, "申請種別を確認してください。")),
    };
    let id=accounts::query(move|mut c|{
        let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let restricted=tx.query_row("SELECT category='顕微鏡' FROM instruments WHERE id=?",[form.instrument],|r|r.get::<_,bool>(0)).optional()?;
        laravel::abort_unless(restricted==Some(true),422)?;
        if permitted(&tx,user.id,form.instrument,&day)? {
            return Err(conflict("既に利用が許可されています。"));
        }
        let n=tx.execute("INSERT INTO access_requests(user_id,instrument,kind,day,reason) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING",
            params![user.id,form.instrument,form.kind,day,reason])?;
        if n == 0 {
            return Err(conflict("同じ内容の申請があります。"));
        }
        let id=tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }).await?;
    crate::background::ensure_review(id).await?;
    Ok(Json(json!({"id":id})))
}
#[derive(Deserialize, Validate)]
pub struct Decision {
    approved: bool,
}
pub async fn decide(
    user: Authenticated<User>,
    Params(id): Params<i64>,
    Json(form): Json<Decision>,
) -> laravel::Result<Json<Value>> {
    let (applicant, manager) = accounts::query(move |c| {
        c.query_row(
            "SELECT r.user_id, i.manager_id FROM access_requests r
             JOIN instruments i ON i.id=r.instrument WHERE r.id=?",
            [id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)),
        )
        .optional()?
        .ok_or_else(|| laravel::abort_with(404, "申請がありません。"))
    })
    .await?;
    laravel::abort_unless(applicant != user.id, 403)?;
    user.authorize(ReviewPolicy::review, &manager).await?;
    accounts::query(move |c| {
        let updated = c.execute(
            "UPDATE access_requests SET decision=?1, reviewer=?2
             WHERE id=?3 AND user_id!=?2 AND status='pending' AND decision IS NULL AND (
                EXISTS (SELECT 1 FROM users WHERE id=?2 AND role='admin')
                OR EXISTS (SELECT 1 FROM instruments WHERE id=access_requests.instrument AND manager_id=?2)
             )",
            params![form.approved,user.id,id],
        )?;
        if updated == 0 {
            return Err(conflict("この申請は処理済みか、担当が変更されています。"));
        }
        Ok(())
    }).await?;
    crate::background::process_decision(id, form.approved).await?;
    Ok(Json(json!({"ok":true})))
}

fn records(c: &Connection, sql: &str, args: impl rusqlite::Params) -> rusqlite::Result<Vec<Value>> {
    use rusqlite::types::ValueRef;
    let mut query = c.prepare(sql)?;
    let columns = query
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    query
        .query_map(args, |r| {
            let mut row = serde_json::Map::new();
            for (i, key) in columns.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    ValueRef::Integer(v) => json!(v),
                    ValueRef::Text(v) => json!(String::from_utf8_lossy(v)),
                    _ => Value::Null,
                };
                row.insert(key.clone(), v);
            }
            Ok(Value::Object(row))
        })?
        .collect()
}
#[derive(Deserialize, Validate)]
pub struct Favorite {
    saved: bool,
}
pub async fn favorite(
    user: Authenticated<User>,
    Params(id): Params<i64>,
    Json(form): Json<Favorite>,
) -> laravel::Result<Json<Value>> {
    accounts::query(move |mut c| {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists = tx.query_one(
            "SELECT EXISTS(SELECT 1 FROM instruments WHERE id=?)",
            [id],
            |row| row.get(0),
        )?;
        laravel::abort_unless(exists, 404)?;
        if form.saved {
            tx.execute(
                "INSERT INTO favorite_instruments(user_id,instrument) VALUES(?,?) ON CONFLICT DO NOTHING",
                params![user.id, id],
            )?;
        } else {
            tx.execute(
                "DELETE FROM favorite_instruments WHERE user_id=? AND instrument=?",
                params![user.id, id],
            )?;
        }
        tx.commit()?;
        Ok(Json(json!({"saved":form.saved})))
    }).await
}

pub async fn snapshot(user: &User, day: &str) -> laravel::Result<Value> {
    let day = day.to_owned();
    let (id, admin) = (user.id, user.role == "admin");
    accounts::query(move|mut c|{
        let tx=c.transaction()?;
        let waits=records(&tx,"SELECT w.id,w.instrument,w.day,w.start,w.finish,w.status,w.deadline,
         (SELECT count(*) FROM waitlist q WHERE q.instrument=w.instrument AND q.day=w.day
          AND q.start<w.finish AND w.start<q.finish AND q.id<=w.id AND q.status IN ('waiting','offered')) AS position
         FROM waitlist w WHERE w.user_id=? ORDER BY w.id DESC",[id])?;
        let requests=records(&tx,"SELECT r.id,r.user_id,u.name,r.instrument,r.kind,r.day,r.reason,r.status,r.decision,reviewer.name AS reviewer,
        (r.user_id!=?1 AND (i.manager_id=?1 OR ?2)) AS can_review FROM access_requests r JOIN instruments i ON i.id=r.instrument
        JOIN users u ON u.id=r.user_id LEFT JOIN users reviewer ON reviewer.id=r.reviewer WHERE r.user_id=?1 OR i.manager_id=?1 OR ?2 ORDER BY r.id DESC",params![id,admin])?;
        let holds=records(&tx,"SELECT instrument,day,start,finish FROM waitlist WHERE status='offered' AND deadline>unixepoch() AND day=?",[day])?;
        let notes=records(&tx,"SELECT message,created_at FROM notices WHERE user_id=? ORDER BY id DESC LIMIT 30",[id])?;
        let favorites = tx
            .prepare("SELECT instrument FROM favorite_instruments WHERE user_id=? ORDER BY instrument")?
            .query_map([id], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"favorites":favorites,"waits":waits,"requests":requests,"notices":notes,"holds":holds}))
    }).await
}
