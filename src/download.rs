use crate::{Msg, Proxy};
use anyhow::{Result, bail};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tao::window::WindowId;
use tokio::{io::AsyncWriteExt, sync::watch};

/// Чистое имя файла с расширением для интерфейса (полный путь остаётся
/// только внутри как ключ записи и для открытия файла).
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Открывает файл программой по умолчанию (установка .exe/.msi тоже сюда).
pub fn open_path(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &path.to_string_lossy()])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// Показывает файл в папке, подсветив его (Проводник / Finder; на Linux —
/// открывает родительскую папку).
pub fn reveal_path(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").args(["-R"]).arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(dir) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }
}

pub fn start(
    url: &str,
    id: WindowId,
    proxy: Proxy,
    dir: &Path,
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
    let Some(path) = rfd::FileDialog::new()
        .set_directory(dir)
        .set_file_name(filename)
        .save_file()
    else {
        return Ok(None);
    };
    let name = path.display().to_string();
    let label = name.clone();
    let short = display_name(&path);
    let done_path = path.clone();
    let (tx, mut pause) = watch::channel(false);
    tokio::spawn(async move {
        // Во фронтенд уходит карточка: полный путь — только ключ,
        // name — короткое имя файла, size — скачано байт (по ходу загрузки).
        let report = |status: String, size: Option<u64>| {
            let _ = proxy.send_event(Msg::Update(
                id,
                "download",
                json!({"path": label, "name": short, "size": size, "status": status}),
            ));
        };
        report("Подключение".into(), None);
        let result: Result<()> = async {
            let mut response = reqwest::get(remote).await?.error_for_status()?;
            let total = response.content_length();
            let mut temp = path.as_os_str().to_owned();
            temp.push(".splashwave-part");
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
                    report("Пауза".into(), Some(count));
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
                    report(format!("{size} · {speed:.0} КБ/с"), Some(count));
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
        let done_size = if result.is_ok() {
            std::fs::metadata(&done_path).ok().map(|m| m.len())
        } else {
            None
        };
        report(
            match result {
                Ok(_) => "Готово".into(),
                Err(e) => format!("Ошибка: {e}"),
            },
            done_size,
        );
    });
    Ok(Some((name, tx)))
}
