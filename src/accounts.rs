use crate::store;
use laravel::auth::{
    Auth, Authenticatable, Authenticated, Authorizable, RememberToken, UserProvider, policy,
};
use laravel::hash::{self, Password, PasswordHash};
use laravel::http::{Json, Response};
use laravel::routing::Params;
use laravel::session::Session;
use laravel::validation::{Valid, Validate};
use rusqlite::{OptionalExtension, params};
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

impl User {
    pub fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get("id")?,
            name: r.get("name")?,
            email: r.get("email")?,
            role: r.get("role")?,
            password: r.get::<_, Option<String>>("password")?.map(Into::into),
            verified: r.get::<_, Option<String>>("verified_at")?.is_some(),
            remember_token: r
                .get::<_, Option<String>>("remember_token")?
                .map(Into::into),
        })
    }
    fn public(&self) -> Value {
        json!({"id":self.id,"name":self.name,"email":self.email,"role":self.role,"verified":self.verified,"has_password":self.password.is_some()})
    }
}

pub async fn query<T: Send + 'static>(
    f: impl FnOnce(rusqlite::Connection) -> laravel::Result<T> + Send + 'static,
) -> laravel::Result<T> {
    tokio::task::spawn_blocking(move || f(store::open()?)).await?
}

pub struct Users;
impl UserProvider for Users {
    type User = User;
    async fn find(&self, id: &i64) -> laravel::Result<Option<User>> {
        let id = *id;
        query(move |c| {
            Ok(
                c.query_row("SELECT * FROM users WHERE id=?", [id], User::from_row)
                    .optional()?,
            )
        })
        .await
    }
    async fn find_for_login(&self, email: &str) -> laravel::Result<Option<User>> {
        let email = email.trim().to_owned();
        query(move |c| {
            Ok(
                c.query_row("SELECT * FROM users WHERE email=?", [email], User::from_row)
                    .optional()?,
            )
        })
        .await
    }
    async fn mark_email_as_verified(&self, user: &User) -> laravel::Result<()> {
        let id = user.id;
        query(move |c| {
            c.execute(
                "UPDATE users SET verified_at=CURRENT_TIMESTAMP WHERE id=?",
                [id],
            )?;
            Ok(())
        })
        .await
    }
    async fn update_password(&self, user: &User, password: &PasswordHash) -> laravel::Result<()> {
        let (id, hash) = (user.id, password.as_str().to_owned());
        query(move |c| {
            c.execute(
                "UPDATE users SET password=?,remember_token=NULL WHERE id=?",
                params![hash, id],
            )?;
            Ok(())
        })
        .await
    }
    async fn update_remember_token(&self, user: &User, token: &str) -> laravel::Result<()> {
        let (id, token) = (user.id, token.to_owned());
        query(move |c| {
            c.execute(
                "UPDATE users SET remember_token=? WHERE id=?",
                params![token, id],
            )?;
            Ok(())
        })
        .await
    }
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
    let user = query(move |c| {
        let inserted = c.execute(
            "INSERT INTO users(name,email,password) VALUES(?,?,?) ON CONFLICT(email) DO NOTHING",
            params![name, form.email.trim().to_ascii_lowercase(), hash.as_str()],
        )?;
        if inserted == 0 {
            return Err(laravel::abort_with(
                409,
                "このメールアドレスは登録済みです。",
            ));
        }
        Ok(c.query_one(
            "SELECT * FROM users WHERE id=?",
            [c.last_insert_rowid()],
            User::from_row,
        )?)
    })
    .await?;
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
    let booking = query(move |c| {
        c.query_row("SELECT user_id FROM bookings WHERE id=?", [id], |r| {
            Ok(BookingOwner(r.get(0)?))
        })
        .optional()?
        .ok_or_else(|| laravel::abort_with(404, "予約が見つかりません。"))
    })
    .await?;
    user.authorize(BookingPolicy::manage, &booking).await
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
    query(move |c| {
        let n = c.execute(
            "UPDATE instruments SET servicing=? WHERE id=?",
            params![form.servicing, id],
        )?;
        laravel::abort_unless(n == 1, 404)?;
        Ok(Json(json!({"ok":true})))
    })
    .await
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
    query(move |c| {
        let count = c.execute(
            "UPDATE bookings SET user_id=?, owner='' WHERE user_id IS NULL AND owner=?",
            params![user.id, key],
        )?;
        Ok(Json(json!({"count":count})))
    })
    .await
}
