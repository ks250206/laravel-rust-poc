mod store;

use laravel::Application;
use laravel::http::{Json, Request, Response};
use laravel::routing::Params;
use serde_json::{Value, json};
use store::{Booking, Failure};

fn owner(request: &Request) -> store::Result<String> {
    request
        .header("x-lab-key")
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
        .filter(|id| id.get_version_num() == 4)
        .map(|id| id.to_string())
        .ok_or(Failure(401, "ブラウザの利用キーを確認してください。"))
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
async fn state(Params(day): Params<String>, req: Request) -> Response {
    database(move || store::state(day, owner(&req)?), 200).await
}
async fn reserve(req: Request) -> Response {
    save(None, req).await
}
async fn update(Params(id): Params<i64>, req: Request) -> Response {
    save(Some(id), req).await
}
async fn save(id: Option<i64>, req: Request) -> Response {
    let key = owner(&req);
    let bytes = laravel::axum::body::to_bytes(req.into_http().into_body(), 8192).await;
    database(
        move || {
            let key = key?;
            let bytes = bytes.map_err(|_| Failure(413, "入力が長すぎます。"))?;
            let b: Booking = serde_json::from_slice(&bytes)
                .map_err(|_| Failure(422, "入力内容を確認してください。"))?;
            store::save(id, b, key)
        },
        if id.is_some() { 200 } else { 201 },
    )
    .await
}
async fn cancel(Params(id): Params<i64>, req: Request) -> Response {
    database(move || store::cancel(id, owner(&req)?), 200).await
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    store::init()?;
    let app = Application::configure()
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
                r.get("/", || async {
                    Response::new(include_str!("../public/index.html"))
                        .with_header("content-type", "text/html; charset=utf-8")
                });
                r.get("/style.css", || async {
                    Response::new(include_str!("../public/style.css"))
                        .with_header("content-type", "text/css; charset=utf-8")
                });
                r.get("/app.js", || async {
                    Response::new(include_str!("../public/app.js"))
                        .with_header("content-type", "text/javascript; charset=utf-8")
                });
                r.get("/microscopes.jpg", || async {
                    Response::new(&include_bytes!("../public/microscopes.jpg")[..])
                        .with_header("content-type", "image/jpeg")
                });
                r.get("/api/state/{day}", state);
                r.post("/api/bookings", reserve);
                r.put("/api/bookings/{id}", update);
                r.delete("/api/bookings/{id}", cancel);
            });
        })
        .create();
    app.serve(std::env::var("LAB_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".into()))
        .await?;
    Ok(())
}
