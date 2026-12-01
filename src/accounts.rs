use crate::models::{Instrument, Reservation};
use laravel::auth::{
    Auth, Authenticatable, Authenticated, Authorizable, RememberToken, UserProvider, policy,
};
use laravel::console::command;
use laravel::db::{self, col, values};
use laravel::hash::{self, Password, PasswordHash};
use laravel::http::{Json, Response};
use laravel::routing::Params;
use laravel::session::Session;
use laravel::validation::{Valid, Validate};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Authenticatable, laravel::auth::MustVerifyEmail)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    #[auth(email_verified_at)]
    verified: bool,
    pub role: String,
    password: Option<PasswordHash>,
    remember_token: Option<RememberToken>,
}

/// A `users` row as the auth provider reads it.
#[derive(db::FromRow)]
struct Account {
    id: i64,
    name: String,
    email: String,
    role: String,
    password: Option<String>,
    verified_at: Option<String>,
    remember_token: Option<String>,
}
impl From<Account> for User {
    fn from(a: Account) -> Self {
        Self {
            id: a.id,
            name: a.name,
            email: a.email,
            role: a.role,
            password: a.password.map(Into::into),
            verified: a.verified_at.is_some(),
            remember_token: a.remember_token.map(Into::into),
        }
    }
}
impl User {
    fn public(&self) -> Value {
        json!({"id":self.id,"name":self.name,"email":self.email,"role":self.role,"verified":self.verified,"has_password":self.password.is_some()})
    }
}

fn users() -> db::Builder {
    db::table("users")
}
pub async fn find(id: i64) -> laravel::Result<Option<User>> {
    Ok(users()
        .filter(col("id").eq(id))
        .first::<Account>()
        .await?
        .map(User::from))
}

pub struct Users;
impl UserProvider for Users {
    type User = User;
    async fn find(&self, id: &i64) -> laravel::Result<Option<User>> {
        find(*id).await
    }
    async fn find_for_login(&self, email: &str) -> laravel::Result<Option<User>> {
        Ok(users()
            .filter(col("email").eq(email.trim().to_owned()))
            .first::<Account>()
            .await?
            .map(User::from))
    }
    async fn mark_email_as_verified(&self, user: &User) -> laravel::Result<()> {
        users()
            .filter(col("id").eq(user.id))
            .update(values! { verified_at: db::raw!("CURRENT_TIMESTAMP") })
            .await?;
        Ok(())
    }
    async fn update_password(&self, user: &User, password: &PasswordHash) -> laravel::Result<()> {
        let hash = password.as_str();
        db::query!("UPDATE users SET password={hash},remember_token=NULL WHERE id={user.id}")
            .update()
            .await?;
        Ok(())
    }
    async fn update_remember_token(&self, user: &User, token: &str) -> laravel::Result<()> {
        users()
            .filter(col("id").eq(user.id))
            .update(values! { remember_token: token.to_owned() })
            .await?;
        Ok(())
    }
}

/// Grant the administrator role to a registered user.
#[command("promote")]
pub async fn promote(email: String) -> laravel::Result<()> {
    let changed = users()
        .filter(col("email").eq(email.trim().to_owned()))
        .update(values! { role: "admin" })
        .await?;
    if changed != 1 {
        return Err(laravel::abort_with(404, "利用者が見つかりません。"));
    }
    Ok(())
}

#[derive(Deserialize, Validate)]
#[validate(anyone)]
pub struct Registration {
    #[validate(required, max_length(40))]
    name: String,
    #[validate(required, email, max_length(254))]
    email: String,
    #[validate(required, min_length(10))]
    password: Password,
}
#[derive(Deserialize, Validate)]
#[validate(anyone)]
pub struct Login {
    #[validate(required, email, max_length(254))]
    email: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember: bool,
}
#[derive(Deserialize, Validate)]
#[validate(authenticated)]
pub struct ChangePassword {
    #[validate(required, current_password)]
    current_password: Password,
    #[validate(required, min_length(10))]
    password: Password,
}

fn session_info(user: Option<&User>, session: &Session) -> Response {
    Response::new(Json(
        json!({"user":user.map(User::public),"csrf":session.token(),"mail":crate::identity::mail_enabled(),"providers":crate::identity::providers()}),
    ))
    .with_header("cache-control", "no-store")
}
pub async fn session(auth: Auth<User>, session: Session) -> laravel::Result<Response> {
    Ok(session_info(auth.user().await?.as_ref(), &session))
}
pub async fn register(
    auth: Auth<User>,
    session: Session,
    Valid(form): Valid<Registration>,
) -> laravel::Result<Response> {
    let hash = hash::make(&form.password).await?;
    let name = form.name.trim().to_owned();
    laravel::abort_unless(!name.is_empty(), 422)?;
    let email = form.email.trim().to_ascii_lowercase();
    let inserted = users()
        .insert_or_ignore(values! {
            name: name,
            email: email.clone(),
            password: hash.as_str().to_owned(),
        })
        .await?;
    if inserted == 0 {
        return Err(laravel::abort_with(
            409,
            "このメールアドレスは登録済みです。",
        ));
    }
    let user = Users
        .find_for_login(&email)
        .await?
        .ok_or_else(|| laravel::abort_with(500, "登録を完了できませんでした。"))?;
    auth.login(&user).await?;
    Ok(session_info(Some(&user), &session).with_status(201))
}
pub async fn login(
    auth: Auth<User>,
    session: Session,
    Valid(form): Valid<Login>,
) -> laravel::Result<Response> {
    let user = auth
        .attempt(&form.email, &form.password)
        .remember(form.remember)
        .await?;
    Ok(session_info(Some(&user), &session))
}
pub async fn logout(auth: Auth<User>, session: Session) -> laravel::Result<Response> {
    auth.logout().await?;
    Ok(session_info(None, &session))
}
pub async fn change_password(
    auth: Auth<User>,
    session: Session,
    Valid(form): Valid<ChangePassword>,
) -> laravel::Result<Response> {
    auth.update_password(&form.password).await?;
    Ok(session_info(auth.user().await?.as_ref(), &session))
}

struct BookingOwner(Option<i64>);
struct BookingPolicy;
#[policy]
impl BookingPolicy {
    fn manage(user: &User, owner: &BookingOwner) -> bool {
        Some(user.id) == owner.0
    }
}
pub async fn authorize_booking(user: &Authenticated<User>, id: i64) -> laravel::Result<()> {
    let booking = Reservation::query()
        .find(id)
        .await?
        .ok_or_else(|| laravel::abort_with(404, "予約が見つかりません。"))?;
    user.authorize(BookingPolicy::manage, &BookingOwner(booking.user_id))
        .await
}

struct LabPolicy;
#[policy]
impl LabPolicy {
    fn maintain(user: &User) -> bool {
        user.role == "admin"
    }
}
#[derive(Deserialize, Validate)]
pub struct Maintenance {
    servicing: bool,
}
pub async fn maintenance(
    user: Authenticated<User>,
    Params(id): Params<i64>,
    Json(form): Json<Maintenance>,
) -> laravel::Result<Json<Value>> {
    user.authorize(LabPolicy::maintain, ()).await?;
    let n = Instrument::query()
        .filter(Instrument::id.eq(id))
        .update()
        .servicing(form.servicing)
        .await?;
    laravel::abort_unless(n == 1, 404)?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize, Validate)]
pub struct LegacyKey {
    key: String,
}
pub async fn claim(
    user: Authenticated<User>,
    Json(form): Json<LegacyKey>,
) -> laravel::Result<Json<Value>> {
    let key = uuid::Uuid::parse_str(&form.key)
        .map_err(|_| laravel::abort_with(422, "旧予約キーの形式を確認してください。"))?
        .to_string();
    let count = db::table("bookings")
        .filter(col("user_id").is_null())
        .filter(col("owner").eq(key))
        .update(values! { user_id: user.id, owner: "" })
        .await?;
    Ok(Json(json!({"count":count})))
}
