use crate::{Msg, Proxy};
use anyhow::{Result, bail};
use serde_json::json;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tao::window::WindowId;
use tokio::{io::AsyncWriteExt, sync::watch};
pub fn start(
    url: &str,
    id: WindowId,
    proxy: Proxy,
) -> Result<Option<(String, watch::Sender<bool>)>> {
    let remote = reqwest::Url::parse(url)?;
    if !matches!(remote.scheme(), "http" | "https") {
        bail!("Требуется ссылка HTTP(S)")
    }
    let filename = remote
        .path_segments()
        .and_then(|mut p| p.next_back())
        .filter(|s| !s.is_empty() && !s.contains(['/', '\\', ':']))
        .unwrap_or("page.html");
    let Some(path) = rfd::FileDialog::new().set_file_name(filename).save_file() else {
        return Ok(None);
    };
    let name = path.display().to_string();
    let label = name.clone();
    let (tx, mut pause) = watch::channel(false);
    tokio::spawn(async move {
        let report = |s: String| {
            let _ = proxy.send_event(Msg::Update(id, "download", json!([label, s])));
        };
        report("Подключение".into());
        let result: Result<()> = async {
            let mut response = reqwest::get(remote).await?.error_for_status()?;
            let total = response.content_length();
            let mut temp = path.as_os_str().to_owned();
            temp.push(".orbit-part");
            let temp = PathBuf::from(temp);
            let mut file = tokio::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .await?;
            let mut count = 0u64;
            let mut prev = 0;
            let mut time = Instant::now();
            loop {
                if pause.has_changed().is_err() {
                    bail!("Остановлено")
                }
                while *pause.borrow_and_update() {
                    report("Пауза".into());
                    pause.changed().await?;
                    time = Instant::now();
                    prev = count;
                }
                let Some(chunk) = response.chunk().await? else {
                    break;
                };
                file.write_all(&chunk).await?;
                count += chunk.len() as u64;
                if time.elapsed() > Duration::from_millis(350) {
                    let speed = (count - prev) as f64 / time.elapsed().as_secs_f64() / 1024.;
                    let size = total.map_or_else(
                        || format!("{} КБ", count / 1024),
                        |n| format!("{}%", count * 100 / n.max(1)),
                    );
                    report(format!("{size} · {speed:.0} КБ/с"));
                    prev = count;
                    time = Instant::now()
                }
            }
            file.flush().await?;
            drop(file);
            tokio::fs::rename(temp, path).await?;
            Ok(())
        }
        .await;
        report(match result {
            Ok(_) => "Готово".into(),
            Err(e) => format!("Ошибка: {e}"),
        });
    });
    Ok(Some((name, tx)))
}
