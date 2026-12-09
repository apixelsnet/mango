//! Numbers about this Mango, in the Prometheus text format, for a monitoring tool to read
//! (`GET /api/metrics`, signed in or with an API token). They are the asking account's: its
//! library, its queue and its backups, with the server's own beside them.

use crate::{api::AppState, error::Result, offsite, settings};
use std::fmt::Write;

/// One number: its name, what it is, its kind and its value. None leaves it out.
struct Metric {
    name: &'static str,
    help: &'static str,
    kind: &'static str,
    value: Option<f64>,
}

const fn gauge(name: &'static str, help: &'static str, value: f64) -> Metric {
    Metric { name, help, kind: "gauge", value: Some(value) }
}

pub async fn text(app: &AppState) -> Result<String> {
    let counts = app
        .db
        .call(|conn| {
            let one = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0));
            Ok((
                one("SELECT COUNT(*) FROM manga WHERE in_library = 1")?,
                one("SELECT COUNT(*) FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE m.in_library = 1")?,
                one("SELECT COUNT(*) FROM chapters c JOIN manga m ON m.id = c.manga_id WHERE m.in_library = 1 AND c.read = 0")?,
                one("SELECT COUNT(*) FROM chapters WHERE download_path IS NOT NULL")?,
                one("SELECT COUNT(*) FROM downloads WHERE state <> 'failed'")?,
                one("SELECT COUNT(*) FROM downloads WHERE state = 'failed'")?,
                one("SELECT COUNT(*) FROM update_errors")?,
                [settings::get::<i64>(conn, "updates.lastRun").unwrap_or(0), settings::get::<i64>(conn, "backup.lastRun").unwrap_or(0)],
                settings::get::<offsite::Sent>(conn, offsite::LAST),
            ))
        })
        .await?;
    let (titles, chapters, unread, downloaded, queued, failed, update_errors, [updated_at, backed_up_at], sent) = counts;
    let host = app.host.status();
    let cache = app.images.cache_size().await;
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    let metrics = [
        gauge("mango_library_titles", "Titles in the library.", titles as f64),
        gauge("mango_library_chapters", "Chapters of library titles.", chapters as f64),
        gauge("mango_library_chapters_unread", "Chapters of library titles not read yet.", unread as f64),
        gauge("mango_downloaded_chapters", "Chapters kept on this server.", downloaded as f64),
        gauge("mango_download_queue", "Chapters waiting to download.", queued as f64),
        gauge("mango_download_failed", "Chapters whose download failed.", failed as f64),
        gauge("mango_update_failed_titles", "Titles whose last update failed.", update_errors as f64),
        gauge("mango_update_last_run_seconds", "When the library was last checked for new chapters, in epoch seconds; 0 for never.", updated_at as f64),
        gauge("mango_backup_last_run_seconds", "When the last backup was made, in epoch seconds; 0 for never.", backed_up_at as f64),
        Metric {
            name: "mango_backup_copy_ok",
            help: "1 when the last backup copied off this server got there; absent with no place set.",
            kind: "gauge",
            value: sent.map(|sent| flag(sent.ok)),
        },
        gauge("mango_page_cache_bytes", "What this account's page cache takes.", cache as f64),
        gauge("mango_extension_host_running", "1 while the extension host runs; it sleeps when nothing needs it.", flag(host["state"] == "running")),
        Metric { name: "mango_extension_host_starts_total", help: "Times the extension host was started.", kind: "counter", value: host["starts"].as_f64() },
    ];
    let mut out = String::new();
    let _ = writeln!(out, "# HELP mango_build_info The version of Mango running.\n# TYPE mango_build_info gauge");
    let _ = writeln!(out, "mango_build_info{{version=\"{}\"}} 1", env!("MANGO_VERSION"));
    for metric in metrics {
        let Some(value) = metric.value else { continue };
        let _ = writeln!(out, "# HELP {0} {1}\n# TYPE {0} {2}\n{0} {3}", metric.name, metric.help, metric.kind, value);
    }
    Ok(out)
}
