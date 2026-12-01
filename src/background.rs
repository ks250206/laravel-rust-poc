use crate::{
    operations,
    store::{self, IMMEDIATE},
};
use laravel::{
    db::{
        self, col,
        sqlx::{self, Connection as _},
    },
    event::Event,
    notification,
    queue::Queueable,
    workflow::{self, Run},
};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use tokio::sync::watch;

#[derive(Queueable)]
pub struct Review {
    id: i64,
}
fn token(id: i64) -> String {
    format!("lab.access.{id}")
}
#[workflow::workflow(name = "lab.review")]
impl Review {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        if !run.step("check request", pending_review(self.id)).await? {
            return Ok(());
        }
        let approved = run.wait_for::<bool>(token(self.id)).await?;
        run.step("record decision", async {
            let status = if approved { "approved" } else { "denied" };
            db::table("access_requests")
                .filter(col("id").eq(self.id))
                .filter(col("status").eq("pending"))
                .filter(col("decision").eq(approved))
                .update(db::values! { status: status })
                .await?;
            Ok(())
        })
        .await
    }
}
async fn pending_review(id: i64) -> laravel::Result<bool> {
    db::table("access_requests")
        .filter(col("id").eq(id))
        .filter(col("status").eq("pending"))
        .exists()
        .await
}
pub async fn ensure_review(id: i64) -> laravel::Result<()> {
    Review { id }
        .start()
        .claim(token(id))
        .unique(token(id))
        .on_connection("sync")
        .await?;
    Ok(())
}
pub async fn process_decision(id: i64, approved: bool) -> laravel::Result<()> {
    if workflow::resume(token(id), approved).await? == workflow::Resumed::NotFound
        && pending_review(id).await?
    {
        ensure_review(id).await?;
        workflow::resume(token(id), approved).await?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Inbox;
#[derive(Clone, Serialize, Deserialize)]
struct Message {
    key: String,
    text: String,
}
#[notification::channel(name = "lab-inbox")]
impl Inbox {
    async fn send(user: i64, message: Message) -> laravel::Result<()> {
        db::transaction(async |tx| {
            db::query!(
                tx,
                "INSERT INTO notices(user_id,event_key,message) VALUES({user},{message.key},{message.text})
                 ON CONFLICT(event_key) DO NOTHING"
            )
            .insert()
            .await?;
            db::query!(tx, "DELETE FROM pending_notices WHERE event_key={message.key}")
                .delete()
                .await?;
            Ok(())
        })
        .await
    }
}
struct Recipient(i64);
impl notification::Receives<Inbox> for Recipient {
    fn route(&self) -> Option<i64> {
        Some(self.0)
    }
}
struct Alert(Message);
#[notification]
impl Alert {
    #[via(Inbox)]
    fn inbox(&self, _user: &Recipient) -> Message {
        self.0.clone()
    }
}
#[derive(Queueable)]
struct DeliverInbox {}
#[laravel::queue::job(name = "lab.deliver-inbox")]
impl DeliverInbox {
    async fn handle(self) -> laravel::Result<()> {
        let pending = db::query!(
            "SELECT event_key,user_id,message FROM pending_notices ORDER BY rowid LIMIT 100"
        )
        .select_as::<(String, i64, String)>()
        .await?;
        for (key, user, text) in pending {
            notification::to(&Recipient(user))
                .send(Alert(Message { key, text }))
                .await?;
        }
        Ok(())
    }
}
#[derive(Event)]
struct InboxReady {}
async fn deliver(_: Event<InboxReady>) -> laravel::Result<()> {
    DeliverInbox {}.dispatch().on_connection("sync").await?;
    Ok(())
}
pub fn listeners(events: &mut laravel::event::Dispatcher) {
    events.listen(deliver);
}
#[derive(Event)]
#[event(broadcast(public = "lab.schedule", name = "schedule.changed", immediately))]
struct BoardChanged {
    pub revision: i64,
}

static LIVE: LazyLock<watch::Sender<i64>> = LazyLock::new(|| watch::channel(-1).0);
pub async fn live() -> laravel::http::sse::EventStream {
    use laravel::http::sse::{Event, EventStream};
    let mut rx = LIVE.subscribe();
    EventStream::channel(async move |sse| {
        loop {
            let v = rx.borrow_and_update().to_string();
            sse.send(Event::new("schedule.changed", v)).await?;
            if rx.changed().await.is_err() {
                break;
            }
        }
        Ok(())
    })
}
pub async fn sweep() -> laravel::Result<()> {
    let (pending, decisions) = {
        let mut conn = store::writer().await?;
        let mut tx = conn.begin_with(IMMEDIATE).await?;
        operations::reconcile(&mut tx).await?;
        let pending: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pending_notices)")
            .fetch_one(&mut *tx)
            .await?;
        let decisions: Vec<(i64, bool)> = sqlx::query_as(
            "SELECT id,decision FROM access_requests WHERE status='pending' AND decision IS NOT NULL",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        (pending, decisions)
    };
    for (id, value) in decisions {
        process_decision(id, value).await?;
    }
    if pending {
        InboxReady {}.dispatch().await?;
    }
    let revision = db::table("activity")
        .value::<i64>("version")
        .await?
        .unwrap_or_default();
    if *LIVE.borrow() != revision {
        LIVE.send_replace(revision);
    }
    static BROADCAST_REVISION: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(-1);
    use std::sync::atomic::Ordering;
    if laravel::config().broadcasting.default == "reverb"
        && BROADCAST_REVISION.load(Ordering::Relaxed) != revision
    {
        BoardChanged { revision }.dispatch().await?;
        BROADCAST_REVISION.store(revision, Ordering::Relaxed);
    }
    Ok(())
}
pub fn transport() -> serde_json::Value {
    if laravel::config().broadcasting.default == "reverb"
        && let (Ok(url), Ok(key)) = (
            std::env::var("LAB_REVERB_WS_URL"),
            std::env::var("REVERB_APP_KEY"),
        )
    {
        return serde_json::json!({"url":url,"key":key});
    }
    serde_json::Value::Null
}
