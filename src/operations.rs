use crate::{
    accounts::User,
    models::Instrument,
    store::{self, IMMEDIATE},
};
use laravel::{
    auth::{Authenticated, Authorizable, policy},
    db::{
        self, col,
        sqlx::{self, Connection as _, sqlite::SqliteConnection},
    },
    http::Json,
    routing::Params,
    validation::Validate,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn conflict(msg: &'static str) -> laravel::Error {
    laravel::abort_with(409, msg)
}
pub async fn permitted(
    c: &mut SqliteConnection,
    user: i64,
    device: i64,
    day: &str,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT category != '顕微鏡' OR EXISTS (
            SELECT 1 FROM access_requests
            WHERE user_id=?1 AND instrument=?2 AND status='approved' AND (kind='training' OR day=?3)
         ) FROM instruments WHERE id=?2",
    )
    .bind(user)
    .bind(device)
    .bind(day)
    .fetch_one(c)
    .await
}

/// Run inside a write transaction so releases, offers and new bookings share the same ordering.
pub async fn reconcile(c: &mut SqliteConnection) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE waitlist SET status='expired'
         WHERE status IN ('waiting','offered') AND (
           unixepoch(day,'-9 hours') + start*60 <= unixepoch()
           OR (status='offered' AND deadline <= unixepoch())
         )",
    )
    .execute(&mut *c)
    .await?;
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT w.id FROM waitlist w JOIN instruments i ON i.id=w.instrument
         WHERE w.status='waiting' AND NOT i.servicing AND NOT EXISTS (
             SELECT 1 FROM bookings b WHERE b.instrument=w.instrument AND b.day=w.day
             AND b.start<w.finish AND w.start<b.finish
         ) ORDER BY w.id",
    )
    .fetch_all(&mut *c)
    .await?;
    for id in ids {
        sqlx::query(
            "UPDATE waitlist AS w SET status='offered',
             deadline=min(unixepoch()+900, unixepoch(day,'-9 hours')+start*60)
             WHERE id=? AND NOT EXISTS (
                 SELECT 1 FROM waitlist h WHERE h.status='offered' AND h.instrument=w.instrument
                 AND h.day=w.day AND h.start<w.finish AND w.start<h.finish
             )",
        )
        .bind(id)
        .execute(&mut *c)
        .await?;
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
    let mut conn = store::writer().await?;
    let mut tx = conn.begin_with(IMMEDIATE).await?;
    let (instrument, day, start, finish): (i64, String, i64, i64) = sqlx::query_as(
        "SELECT instrument,day,start,finish FROM bookings
         WHERE id=? AND user_id IS NOT ? AND unixepoch(day,'-9 hours')+start*60 > unixepoch()",
    )
    .bind(form.booking)
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?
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
    laravel::abort_unless(permitted(&mut tx, user.id, instrument, &day).await?, 403)?;
    let inserted = sqlx::query(
        "INSERT INTO waitlist(user_id,instrument,day,start,finish,purpose)
         VALUES(?,?,?,?,?,?) ON CONFLICT DO NOTHING",
    )
    .bind(user.id)
    .bind(instrument)
    .bind(&day)
    .bind(start)
    .bind(finish)
    .bind(&purpose)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Err(conflict("この枠のキャンセル待ちには登録済みです。"));
    }
    tx.commit().await?;
    Ok(Json(json!({"id": inserted.last_insert_rowid()})))
}

pub async fn withdraw(
    user: Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Json<Value>> {
    let mut conn = store::writer().await?;
    let mut tx = conn.begin_with(IMMEDIATE).await?;
    reconcile(&mut tx).await?;
    let changed = sqlx::query(
        "UPDATE waitlist SET status='withdrawn'
         WHERE id=? AND user_id=? AND status IN ('offered','waiting')",
    )
    .bind(id)
    .bind(user.id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        tx.commit().await?;
        return Err(conflict("このキャンセル待ちは終了しています。"));
    }
    reconcile(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn accept(
    user: Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Json<Value>> {
    let mut conn = store::writer().await?;
    let mut tx = conn.begin_with(IMMEDIATE).await?;
    reconcile(&mut tx).await?;
    let booked = sqlx::query(
        "INSERT INTO bookings(instrument,day,start,finish,purpose,user_id,researcher,owner)
         SELECT w.instrument,w.day,w.start,w.finish,w.purpose,w.user_id,?,''
         FROM waitlist w JOIN instruments i ON i.id=w.instrument
         WHERE w.id=? AND w.user_id=? AND w.status='offered' AND NOT i.servicing",
    )
    .bind(&user.name)
    .bind(id)
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    if booked.rows_affected() == 0 {
        tx.commit().await?;
        return Err(conflict("この優先枠は現在確定できません。"));
    }
    sqlx::query("UPDATE waitlist SET status='booked' WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"id":booked.last_insert_rowid()})))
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
    let email = form.email.as_deref().unwrap_or_default().trim();
    let manager = if email.is_empty() {
        None
    } else {
        Some(
            db::table("users")
                .filter(col("email").eq(email.to_owned()))
                .value::<i64>("id")
                .await?
                .ok_or_else(|| laravel::abort_with(404, "登録済みの利用者が見つかりません。"))?,
        )
    };
    let updated = Instrument::query()
        .filter(Instrument::id.eq(id))
        .update()
        .manager_id(manager)
        .await?;
    laravel::abort_unless(updated == 1, 404)?;
    Ok(Json(json!({"ok":true})))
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
    let id = {
        let mut conn = store::writer().await?;
        let mut tx = conn.begin_with(IMMEDIATE).await?;
        let restricted: Option<bool> =
            sqlx::query_scalar("SELECT category='顕微鏡' FROM instruments WHERE id=?")
                .bind(form.instrument)
                .fetch_optional(&mut *tx)
                .await?;
        laravel::abort_unless(restricted == Some(true), 422)?;
        if permitted(&mut tx, user.id, form.instrument, &day).await? {
            return Err(conflict("既に利用が許可されています。"));
        }
        let inserted = sqlx::query("INSERT INTO access_requests(user_id,instrument,kind,day,reason) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING")
            .bind(user.id)
            .bind(form.instrument)
            .bind(&form.kind)
            .bind(&day)
            .bind(&reason)
            .execute(&mut *tx)
            .await?;
        if inserted.rows_affected() == 0 {
            return Err(conflict("同じ内容の申請があります。"));
        }
        tx.commit().await?;
        inserted.last_insert_rowid()
    };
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
    let (applicant, manager) = db::query!(
        "SELECT r.user_id, i.manager_id FROM access_requests r
         JOIN instruments i ON i.id=r.instrument WHERE r.id={id}"
    )
    .select_one_as::<(i64, Option<i64>)>()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "申請がありません。"))?;
    laravel::abort_unless(applicant != user.id, 403)?;
    user.authorize(ReviewPolicy::review, &manager).await?;
    let reviewer = user.id;
    let updated = db::query!(
        "UPDATE access_requests SET decision={form.approved}, reviewer={reviewer}
         WHERE id={id} AND user_id!={reviewer} AND status='pending' AND decision IS NULL AND (
            EXISTS (SELECT 1 FROM users WHERE id={reviewer} AND role='admin')
            OR EXISTS (SELECT 1 FROM instruments WHERE id=access_requests.instrument AND manager_id={reviewer})
         )"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(conflict("この申請は処理済みか、担当が変更されています。"));
    }
    crate::background::process_decision(id, form.approved).await?;
    Ok(Json(json!({"ok":true})))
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
    laravel::abort_unless(Instrument::query().find(id).await?.is_some(), 404)?;
    let favorites = db::table("favorite_instruments");
    if form.saved {
        favorites
            .insert_or_ignore(db::values! { user_id: user.id, instrument: id })
            .await?;
    } else {
        favorites
            .filter(col("user_id").eq(user.id))
            .filter(col("instrument").eq(id))
            .delete()
            .await?;
    }
    Ok(Json(json!({"saved":form.saved})))
}

#[derive(db::FromRow, Serialize)]
struct Wait {
    id: i64,
    instrument: i64,
    day: String,
    start: i64,
    finish: i64,
    status: String,
    deadline: Option<i64>,
    position: i64,
}
#[derive(db::FromRow, Serialize)]
struct Request {
    id: i64,
    user_id: i64,
    name: String,
    instrument: i64,
    kind: String,
    day: String,
    reason: String,
    status: String,
    decision: Option<i64>,
    reviewer: Option<String>,
    can_review: i64,
}
#[derive(db::FromRow, Serialize)]
struct Hold {
    instrument: i64,
    day: String,
    start: i64,
    finish: i64,
}
#[derive(db::FromRow, Serialize)]
struct Notice {
    message: String,
    created_at: i64,
}

pub async fn snapshot(user: &User, day: &str) -> laravel::Result<Value> {
    let day = day.to_owned();
    let (id, admin) = (user.id, user.role == "admin");
    db::transaction(async |tx| {
        let waits = db::query!(
            tx,
            "SELECT w.id,w.instrument,w.day,w.start,w.finish,w.status,w.deadline,
             (SELECT count(*) FROM waitlist q WHERE q.instrument=w.instrument AND q.day=w.day
              AND q.start<w.finish AND w.start<q.finish AND q.id<=w.id AND q.status IN ('waiting','offered')) AS position
             FROM waitlist w WHERE w.user_id={id} ORDER BY w.id DESC"
        )
        .select_as::<Wait>()
        .await?;
        let requests = db::query!(
            tx,
            "SELECT r.id,r.user_id,u.name,r.instrument,r.kind,r.day,r.reason,r.status,r.decision,reviewer.name AS reviewer,
             (r.user_id!={id} AND (i.manager_id={id} OR {admin})) AS can_review
             FROM access_requests r JOIN instruments i ON i.id=r.instrument
             JOIN users u ON u.id=r.user_id LEFT JOIN users reviewer ON reviewer.id=r.reviewer
             WHERE r.user_id={id} OR i.manager_id={id} OR {admin} ORDER BY r.id DESC"
        )
        .select_as::<Request>()
        .await?;
        let holds = db::query!(
            tx,
            "SELECT instrument,day,start,finish FROM waitlist
             WHERE status='offered' AND deadline>unixepoch() AND day={day}"
        )
        .select_as::<Hold>()
        .await?;
        let notices = db::query!(
            tx,
            "SELECT message,created_at FROM notices WHERE user_id={id} ORDER BY id DESC LIMIT 30"
        )
        .select_as::<Notice>()
        .await?;
        let favorites = db::query!(
            tx,
            "SELECT instrument FROM favorite_instruments WHERE user_id={id} ORDER BY instrument"
        )
        .select_as::<(i64,)>()
        .await?
        .into_iter()
        .map(|(instrument,)| instrument)
        .collect::<Vec<_>>();
        Ok(json!({"favorites":favorites,"waits":waits,"requests":requests,"notices":notices,"holds":holds}))
    })
    .await
}
