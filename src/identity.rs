//! Optional identity flows using Laravel's built-in social and mail providers.
use crate::accounts::{User, query};
use laravel::auth::{
    Auth, Authenticated, EmailVerification, Passwords,
    social::{self, Provider},
};
use laravel::hash::Password;
use laravel::http::{Json, Redirect, Response};
use laravel::mail::Address;
use laravel::routing::Params;
use laravel::validation::{Valid, Validate};
use rusqlite::{OptionalExtension, params};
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
    let user =
        query(move |mut c| {
            let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let provider = profile.provider.as_str();
            let linked = tx.query_row(
            "SELECT users.* FROM users JOIN social_accounts ON users.id=social_accounts.user_id
             WHERE provider=? AND subject=?",
            params![provider, profile.id],
            User::from_row,
        ).optional()?;
            if let Some(user) = linked {
                return Ok(user);
            }
            let email = email.ok_or_else(|| {
                laravel::abort_with(422, "外部サービスで確認済みのメールアドレスが必要です。")
            })?;
            let name: String = name
                .unwrap_or_else(|| email.clone())
                .chars()
                .take(40)
                .collect();
            let inserted = tx.execute(
                "INSERT INTO users(name,email,verified_at) VALUES(?,?,CURRENT_TIMESTAMP)
             ON CONFLICT(email) DO NOTHING",
                params![name, email],
            )?;
            if inserted == 0 {
                return Err(laravel::abort_with(
                    409,
                    "このアドレスには既存のアカウントがあります。元の方法でログインしてください。",
                ));
            }
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO social_accounts(provider,subject,user_id) VALUES(?,?,?)",
                params![provider, profile.id, id],
            )?;
            let user = tx.query_one("SELECT * FROM users WHERE id=?", [id], User::from_row)?;
            tx.commit()?;
            Ok(user)
        })
        .await?;
    auth.login(&user).await?;
    Ok(Redirect::intended(crate::home, ()))
}
