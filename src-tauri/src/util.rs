use crate::config::USER_AGENT;
use futures_util::StreamExt;
use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
const NO_WINDOW: u32 = 0x0800_0000;
pub type Res<T> = Result<T, String>;
pub trait Fail<T> {
    fn fail(self) -> Res<T>;
}
impl<T, E: std::fmt::Display> Fail<T> for Result<T, E> {
    fn fail(self) -> Res<T> {
        self.map_err(|e| e.to_string())
    }
}
#[derive(Clone, Serialize)]
pub struct Progress<'a> {
    id: &'a str,
    done: u64,
    total: u64,
}
pub fn env_dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).map(PathBuf::from)
}
pub fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("zeno-launcher-{name}"))
}
pub fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(NO_WINDOW);
    command
}
pub fn running(image: &str) -> bool {
    hidden("tasklist")
        .args(["/FI", &format!("IMAGENAME eq {image}"), "/NH", "/FO", "CSV"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .to_lowercase()
                .contains(&image.to_lowercase())
        })
        .unwrap_or(false)
}
pub fn processes() -> std::collections::HashSet<String> {
    hidden("tasklist")
        .args(["/NH", "/FO", "CSV"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.split("\",\"").next())
                .map(|n| n.trim_matches('"').to_lowercase())
                .collect()
        })
        .unwrap_or_default()
}
pub fn port_owner(port: u16) -> Option<String> {
    let out = hidden("netstat")
        .args(["-ano", "-p", "TCP"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let pid = text.lines().find_map(|l| {
        let cols: Vec<&str> = l.split_whitespace().collect();
        (cols.len() == 5 && cols[1].ends_with(&format!(":{port}")) && cols[3] == "LISTENING")
            .then(|| cols[4].to_string())
    })?;
    let out = hidden("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .split(',')
        .next()
        .map(|n| n.trim().trim_matches('"').to_string())
        .filter(|n| !n.is_empty() && n.contains('.'))
}
pub fn kill(image: &str) {
    let _ = hidden("taskkill").args(["/IM", image, "/F"]).status();
}
pub fn client() -> Res<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .build()
        .fail()
}
pub async fn download(app: &AppHandle, id: &str, url: &str, target: &Path) -> Res<()> {
    let response = client()?
        .get(url)
        .send()
        .await
        .fail()?
        .error_for_status()
        .fail()?;
    let total = response.content_length().unwrap_or(0);
    let part = target.with_extension("part");
    let mut file = tokio::fs::File::create(&part).await.fail()?;
    let mut stream = response.bytes_stream();
    let mut done = 0u64;
    let mut last = Instant::now();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.fail()?;
        file.write_all(&chunk).await.fail()?;
        done += chunk.len() as u64;
        if last.elapsed() > Duration::from_millis(120) {
            last = Instant::now();
            let _ = app.emit("progress", Progress { id, done, total });
        }
    }
    file.flush().await.fail()?;
    drop(file);
    let _ = app.emit(
        "progress",
        Progress {
            id,
            done,
            total: total.max(done),
        },
    );
    tokio::fs::rename(&part, target).await.fail()
}
pub fn dir_size(path: &Path) -> u64 {
    std::fs::read_dir(path)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| match e.file_type() {
                    Ok(t) if t.is_dir() => dir_size(&e.path()),
                    _ => e.metadata().map(|m| m.len()).unwrap_or(0),
                })
                .sum()
        })
        .unwrap_or(0)
}
