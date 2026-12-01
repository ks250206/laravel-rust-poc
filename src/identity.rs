//! Optional identity flows using Laravel's built-in social and mail providers.
use crate::{
    accounts::{self, User},
    store,
};
use laravel::auth::{
    Auth, Authenticated, EmailVerification, Passwords,
    social::{self, Provider},
};
use laravel::db::sqlx::{self, Connection as _};
use laravel::hash::Password;
use laravel::http::{Json, Redirect, Response};
use laravel::mail::Address;
use laravel::routing::Params;
use laravel::validation::{Valid, Validate};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn mail_enabled() -> bool {
    std::env::var("LAB_MAIL_ENABLED").as_deref() == Ok("1")
}
pub fn providers() -> Vec<&'static str> {
    ["google", "github", "microsoft"]
        .into_iter()
        .filter(|p| laravel::config().social.client(p).is_some())
        .collect()
}
impl From<&User> for Address {
    fn from(user: &User) -> Self {
        Self::new(&user.email)
    }
}
#[derive(Deserialize, Validate)]
#[validate(anyone)]
pub struct Forgot {
    #[validate(required, email, max_length(254))]
    email: String,
}
#[derive(Deserialize, Validate)]
#[validate(anyone)]
pub struct Reset {
    #[validate(required, email, max_length(254))]
    email: String,
    #[validate(required)]
    token: String,
    #[validate(required, min_length(10))]
    password: Password,
}
pub async fn forgot(
    passwords: Passwords<User>,
    Valid(form): Valid<Forgot>,
) -> laravel::Result<Json<Value>> {
    laravel::abort_unless(mail_enabled(), 404)?;
    passwords
        .send_reset_link(&form.email.to_ascii_lowercase())
        .await?;
    Ok(Json(json!({"ok":true})))
}
#[laravel::auth::page(reset_password)]
pub async fn reset_page() -> Response {
    crate::shell()
}
pub async fn reset(
    passwords: Passwords<User>,
    Valid(form): Valid<Reset>,
) -> laravel::Result<Json<Value>> {
    laravel::abort_unless(mail_enabled(), 404)?;
    passwords
        .reset(
            &form.email.to_ascii_lowercase(),
            &form.token,
            &form.password,
        )
        .await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn send_verification(
    user: Authenticated<User>,
    verification: EmailVerification<User>,
) -> laravel::Result<Json<Value>> {
    laravel::abort_unless(mail_enabled(), 404)?;
    verification.send_link(&user).await?;
    Ok(Json(json!({"ok":true})))
}
#[laravel::auth::page(verify_email)]
pub async fn verify(verification: EmailVerification<User>) -> laravel::Result<Redirect> {
    verification.verify().await?;
    Ok(Redirect::to("/#account"))
}

pub async fn social_start(Params(provider): Params<Provider>) -> laravel::Result<Redirect> {
    laravel::abort_unless(providers().contains(&provider.as_str()), 404)?;
    social::redirect(provider)
}
pub async fn callback(
    Params(provider): Params<Provider>,
    auth: Auth<User>,
) -> laravel::Result<Redirect> {
    laravel::abort_unless(providers().contains(&provider.as_str()), 404)?;
    let profile = social::user(provider)
        .await
        .map_err(|_| laravel::abort_with(400, "外部ログインを確認できませんでした。"))?;
    let email = profile.verified_email().map(str::to_ascii_lowercase);
    let name = profile
        .name
        .or(profile.nickname)
        .filter(|name| !name.trim().is_empty());
    let provider = profile.provider.as_str();
    let id = {
        let mut conn = store::writer().await?;
        let mut tx = conn.begin_with(store::IMMEDIATE).await?;
        let linked: Option<i64> = sqlx::query_scalar(
            "SELECT user_id FROM social_accounts WHERE provider=? AND subject=?",
        )
        .bind(provider)
        .bind(&profile.id)
        .fetch_optional(&mut *tx)
        .await?;
        match linked {
            Some(id) => id,
            None => {
                let email = email.ok_or_else(|| {
                    laravel::abort_with(422, "外部サービスで確認済みのメールアドレスが必要です。")
                })?;
                let name: String = name
                    .unwrap_or_else(|| email.clone())
                    .chars()
                    .take(40)
                    .collect();
                let inserted = sqlx::query(
                    "INSERT INTO users(name,email,verified_at) VALUES(?,?,CURRENT_TIMESTAMP)
                     ON CONFLICT(email) DO NOTHING",
                )
                .bind(name)
                .bind(email)
                .execute(&mut *tx)
                .await?;
                if inserted.rows_affected() == 0 {
                    return Err(laravel::abort_with(
                        409,
                        "このアドレスには既存のアカウントがあります。元の方法でログインしてください。",
                    ));
                }
                let id = inserted.last_insert_rowid();
                sqlx::query("INSERT INTO social_accounts(provider,subject,user_id) VALUES(?,?,?)")
                    .bind(provider)
                    .bind(&profile.id)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
                id
            }
        }
    };
    let user = accounts::find(id)
        .await?
        .ok_or_else(|| laravel::abort_with(404, "利用者が見つかりません。"))?;
    auth.login(&user).await?;
    Ok(Redirect::intended(crate::home, ()))
}
