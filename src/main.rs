mod accounts;
mod identity;
mod store;
use accounts::{User, Users};
use laravel::auth::{Authenticate, Authenticated};
use laravel::http::middleware::Throttle;

use laravel::Application;
use laravel::http::{Json, Response};
use laravel::routing::Params;
use serde_json::{Value, json};
use store::{Booking, Failure};

fn shell() -> Response {
    Response::new(include_str!("../public/index.html"))
        .with_header("content-type", "text/html; charset=utf-8")
        .with_header("referrer-policy", "no-referrer")
}
#[laravel::auth::page(login)]
async fn login_page() -> Response {
    shell()
}
#[laravel::auth::page(home)]
async fn home() -> Response {
    shell()
}
async fn after_login() -> laravel::http::Redirect {
    laravel::http::Redirect::intended(home, ())
}
async fn database(
    action: impl FnOnce() -> store::Result<Value> + Send + 'static,
    success: u16,
) -> Response {
    let result = tokio::task::spawn_blocking(action)
        .await
        .unwrap_or_else(|err| {
            eprintln!("database task: {err}");
            Err(Failure(500, "処理を完了できませんでした。"))
        });
    let (status, body) = match result {
        Ok(v) => (success, v),
        Err(Failure(status, message)) => (status, json!({"error":message})),
    };
    Response::new(Json(body))
        .with_status(status)
        .with_header("cache-control", "no-store")
}
async fn state(Params(day): Params<String>, user: Authenticated<User>) -> Response {
    database(move || store::state(day, user.id), 200).await
}
async fn reserve(
    Authenticated(user): Authenticated<User>,
    Json(booking): Json<Booking>,
) -> Response {
    database(move || store::save(None, booking, user), 201).await
}
async fn update(
    Params(id): Params<i64>,
    user: Authenticated<User>,
    Json(booking): Json<Booking>,
) -> laravel::Result<Response> {
    accounts::authorize_booking(&user, id).await?;
    Ok(database(move || store::save(Some(id), booking, user.0), 200).await)
}
async fn cancel(Params(id): Params<i64>, user: Authenticated<User>) -> laravel::Result<Response> {
    accounts::authorize_booking(&user, id).await?;
    Ok(database(move || store::cancel(id, user.id), 200).await)
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let key = store::init()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        anyhow::ensure!(
            args.len() == 2 && args[0] == "promote",
            "Usage: labdeck promote EMAIL"
        );
        let changed = store::open()?.execute(
            "UPDATE users SET role='admin' WHERE email=?",
            [args[1].trim()],
        )?;
        anyhow::ensure!(changed == 1, "そのメールアドレスの利用者が見つかりません。");
        println!("管理者権限を付与しました。");
        return Ok(());
    }
    let app = Application::configure()
        .with_services(|app| {
            app.instance(Users);
        })
        .with_auth(|auth, _| {
            auth.session::<Users>().discover(env!("CARGO_CRATE_NAME"));
        })
        .with_config(move |config, _| {
            config.app.key.get_or_insert(key);
            config
                .mail
                .queue_connection
                .get_or_insert_with(|| "sync".into());
            config.session.driver = laravel::config::session::Driver::File;
            config.session.files = store::path().with_extension("sessions");
            config.session.cookie = "labdeck_session".into();
        })
        .with_middleware(|middleware, _| {
            let mut hosts = vec![
                "localhost".to_owned(),
                "127.0.0.1".to_owned(),
                "[::1]".to_owned(),
            ];
            hosts.extend(std::env::var("LAB_HOST"));
            middleware.trust_hosts(hosts);
        })
        .with_routing(|routing, _| {
            routing.health("/up").routes(|r| {
                r.get("/", home);
                r.get("/login", login_page);
                r.get("/style.css", || async {
                    Response::new(include_str!("../public/style.css"))
                        .with_header("content-type", "text/css; charset=utf-8")
                });
                r.get("/account.js", || async {
                    Response::new(include_str!("../public/account.js"))
                        .with_header("content-type", "text/javascript; charset=utf-8")
                });
                r.get("/app.js", || async {
                    Response::new(include_str!("../public/app.js"))
                        .with_header("content-type", "text/javascript; charset=utf-8")
                });
                r.get("/microscopes.jpg", || async {
                    Response::new(&include_bytes!("../public/microscopes.jpg")[..])
                        .with_header("content-type", "image/jpeg")
                });
            });
            routing.web(|r| {
                r.get("/reset-password/{token}", identity::reset_page);
                r.get("/auth/{provider}/redirect", identity::social_start);
                r.get("/auth/{provider}/callback", identity::callback);
                r.post("/api/forgot-password", identity::forgot)
                    .middleware(Throttle::per_minute(5).bucket("recovery"));
                r.post("/api/reset-password", identity::reset)
                    .middleware(Throttle::per_minute(10).bucket("reset"));
                r.get("/api/session", accounts::session);
                r.post("/api/register", accounts::register)
                    .middleware(Throttle::per_minute(10).bucket("register"));
                r.post("/api/login", accounts::login)
                    .middleware(Throttle::per_minute(10).bucket("login"));
                r.middleware(Authenticate).group(|r| {
                    r.post("/api/verify-email", identity::send_verification)
                        .middleware(Throttle::per_minute(3).bucket("verify"));
                    r.get("/verify-email/{id}/{hash}", identity::verify);
                    r.get("/after-login", after_login);
                    r.post("/api/logout", accounts::logout);
                    r.put("/api/password", accounts::change_password)
                        .middleware(Throttle::per_minute(10).bucket("password"));
                    r.post("/api/bookings/claim", accounts::claim);
                    r.put("/api/instruments/{id}/maintenance", accounts::maintenance);
                    r.get("/api/state/{day}", state);
                    r.post("/api/bookings", reserve);
                    r.put("/api/bookings/{id}", update);
                    r.delete("/api/bookings/{id}", cancel);
                });
            });
        })
        .create();
    let _logger = app.init_logging()?;
    app.serve(std::env::var("LAB_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".into()))
        .await?;
    Ok(())
}
