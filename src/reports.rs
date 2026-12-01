use crate::{models::Instrument, store};
use chrono::{Datelike, Months, NaiveDate};
use laravel::{
    console::{Console, command},
    db::{self, col},
    http::{Json, Response},
    routing::Params,
};
use serde::Serialize;
use std::{collections::HashMap, io::Write, path::PathBuf};
#[derive(Serialize)]
struct Line {
    code: String,
    name: String,
    count: i64,
    minutes: i64,
}

async fn lines(month: &str) -> laravel::Result<Vec<Line>> {
    let first = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
        .map_err(|_| laravel::abort_with(422, "年月を YYYY-MM で指定してください。"))?;
    laravel::abort_unless(
        month.len() == 7 && first.format("%Y-%m").to_string() == month,
        422,
    )?;
    let end = first
        .checked_add_months(Months::new(1))
        .ok_or_else(|| laravel::abort_with(422, "年月を確認してください。"))?;
    let rows = db::table("bookings")
        .select((
            "instrument",
            col("id").count().alias("bookings"),
            (col("finish") - col("start")).sum().alias("minutes"),
        ))
        .filter(col("day").ge(first.to_string()))
        .filter(col("day").lt(end.to_string()))
        .group_by(["instrument"])
        .get::<(i64, i64, i64)>()
        .await?;
    let mut counts = HashMap::<i64, (i64, i64)>::new();
    for (id, count, minutes) in rows {
        counts.insert(id, (count, minutes));
    }
    Ok(Instrument::query()
        .order_by(Instrument::id)
        .get()
        .await?
        .into_iter()
        .map(|d| {
            let (count, minutes) = counts.remove(&d.id).unwrap_or_default();
            Line {
                code: d.code,
                name: d.name,
                count,
                minutes,
            }
        })
        .collect())
}
fn csv(lines: &[Line]) -> String {
    let mut out = String::from("\u{feff}管理番号,装置名,予約件数,予約時間（分）\r\n");
    for l in lines {
        out.push_str(&format!(
            "\"{}\",\"{}\",{},{}\r\n",
            l.code.replace('"', "\"\""),
            l.name.replace('"', "\"\""),
            l.count,
            l.minutes
        ));
    }
    out
}
pub async fn report(Params(month): Params<String>) -> laravel::Result<Json<serde_json::Value>> {
    Ok(Json(
        serde_json::json!({"month":month,"rows":lines(&month).await?}),
    ))
}
pub async fn download(Params(month): Params<String>) -> laravel::Result<Response> {
    Ok(Response::new(csv(&lines(&month).await?))
        .with_header("content-type", "text/csv; charset=utf-8")
        .with_header(
            "content-disposition",
            format!("attachment; filename=\"lab-{month}.csv\""),
        ))
}
async fn export(month: &str) -> laravel::Result<PathBuf> {
    let data = csv(&lines(month).await?);
    let folder = store::path().with_extension("reports");
    std::fs::create_dir_all(&folder)?;
    let mut file = tempfile::NamedTempFile::new_in(&folder)?;
    file.write_all(data.as_bytes())?;
    let path = folder.join(format!("{month}.csv"));
    file.persist(&path)?;
    Ok(path)
}
/// Write a monthly instrument report to the SQLite database's reports directory.
#[command("lab:report")]
pub async fn monthly_report(month: String, console: &mut Console) -> laravel::Result<()> {
    console.line(export(&month).await?.display().to_string());
    Ok(())
}
pub async fn archive_previous() -> laravel::Result<()> {
    let first = store::now().date_naive().with_day(1).unwrap();
    let month = first.pred_opt().unwrap().format("%Y-%m").to_string();
    if !store::path()
        .with_extension("reports")
        .join(format!("{month}.csv"))
        .exists()
    {
        export(&month).await?;
    }
    Ok(())
}
