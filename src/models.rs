use laravel::model::{BelongsTo, HasMany, model};
use serde_json::{Value, json};

#[model(table = "users")]
pub struct Member {
    pub id: i64,
    pub name: String,
    #[has_many(foreign_key = "user_id")]
    pub reservations: HasMany<Reservation>,
}
#[model(table = "instruments")]
pub struct Instrument {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub category: String,
    pub room: String,
    pub servicing: bool,
    pub description: String,
    pub uses: String,
    pub aliases: String,
    pub specification: String,
    pub manager_id: Option<i64>,
    #[belongs_to(foreign_key = "manager_id")]
    pub manager: BelongsTo<Option<Member>>,
    #[has_many(foreign_key = "instrument")]
    pub reservations: HasMany<Reservation>,
}
#[model(table = "bookings")]
pub struct Reservation {
    pub id: i64,
    pub instrument: i64,
    pub user_id: Option<i64>,
    pub day: String,
    pub start: i64,
    pub finish: i64,
    pub researcher: String,
    pub purpose: String,
    #[belongs_to(foreign_key = "instrument")]
    pub device: BelongsTo<Instrument>,
    #[belongs_to(foreign_key = "user_id")]
    pub member: BelongsTo<Option<Member>>,
}

pub async fn board(day: String, user: &crate::accounts::User) -> laravel::Result<Value> {
    use crate::store;
    use chrono::Timelike;
    store::date(&day).map_err(|e| laravel::abort_with(e.0, e.1))?;
    let now = store::now();
    let today = now.date_naive().to_string();
    let devices = Instrument::query()
        .with(Instrument::manager)
        .order_by(Instrument::id)
        .get()
        .await?;
    let bookings = Reservation::query()
        .with((Reservation::member, Reservation::device))
        .filter(laravel::db::any([
            Reservation::day.is_in([day, today.clone()]),
            Reservation::user_id.eq(user.id),
        ]))
        .order_by(Reservation::day)
        .order_by(Reservation::start)
        .order_by(Reservation::id)
        .get()
        .await?;
    let instruments = devices
        .iter()
        .map(|device| {
            json!({
                "id": device.id,
                "code": device.code,
                "name": device.name,
                "room": device.room,
                "description": device.description,
                "category": device.category,
                "uses": device.uses.split('|').filter(|s| !s.is_empty()).collect::<Vec<_>>(),
                "aliases": device.aliases.split('|').filter(|s| !s.is_empty()).collect::<Vec<_>>(),
                "specification": device.specification,
                "servicing": device.servicing,
                "restricted": device.category == "顕微鏡",
                "manager_id": device.manager_id,
                "manager_name": device.manager.as_ref().map(|manager| &manager.name)
            })
        })
        .collect::<Vec<_>>();
    let bookings = bookings
        .iter()
        .map(|booking| {
            json!({
                "id": booking.id,
                "instrument": booking.device.id,
                "day": booking.day,
                "start": booking.start,
                "finish": booking.finish,
                "researcher": booking.researcher,
                "purpose": booking.purpose,
                "mine": booking.member.as_ref().is_some_and(|member| member.id == user.id)
            })
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"instruments":instruments,"bookings":bookings,"today":today,"minute":now.hour()*60+now.minute()}),
    )
}
