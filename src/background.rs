use crate::{accounts::query, operations};
use laravel::{
    event::Event,
    notification,
    queue::Queueable,
    workflow::{self, Run},
};
use rusqlite::params;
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
            query(move |c| {
                let status = if approved { "approved" } else { "denied" };
                c.execute(
                    "UPDATE access_requests SET status=?
                     WHERE id=? AND status='pending' AND decision=?",
                    params![status, self.id, approved],
                )?;
                Ok(())
            })
            .await
        })
        .await
    }
}
async fn pending_review(id: i64) -> laravel::Result<bool> {
    query(move |c| {
        Ok(c.query_one(
            "SELECT status='pending' FROM access_requests WHERE id=?",
            [id],
            |r| r.get(0),
        )?)
    })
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
        query(move |mut c| {
            let tx = c.transaction()?;
            tx.execute(
                "INSERT INTO notices(user_id,event_key,message) VALUES(?,?,?)
                 ON CONFLICT(event_key) DO NOTHING",
                params![user, message.key, message.text],
            )?;
            tx.execute(
                "DELETE FROM pending_notices WHERE event_key=?",
                [message.key],
            )?;
            tx.commit()?;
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
        let pending = query(|c| {
            Ok(c.prepare(
                "SELECT event_key,user_id,message FROM pending_notices ORDER BY rowid LIMIT 100",
            )?
            .query_map([], |r| {
                Ok((
                    Recipient(r.get(1)?),
                    Message {
                        key: r.get(0)?,
                        text: r.get(2)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
        for (user, msg) in pending {
            notification::to(&user).send(Alert(msg)).await?;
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
    let (pending,decisions)=query(|mut c|{
        let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        operations::reconcile(&tx)?;
        let pending=tx.query_one("SELECT EXISTS(SELECT 1 FROM pending_notices)",[],|r|r.get::<_,bool>(0))?;
        let decisions=tx.prepare("SELECT id,decision FROM access_requests WHERE status='pending' AND decision IS NOT NULL")?
            .query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,bool>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        tx.commit()?;Ok((pending,decisions))
    }).await?;
    for (id, value) in decisions {
        process_decision(id, value).await?;
    }
    if pending {
        InboxReady {}.dispatch().await?;
    }
    let revision =
        query(|c| Ok(c.query_one("SELECT version FROM activity", [], |r| r.get::<_, i64>(0))?))
            .await?;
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
