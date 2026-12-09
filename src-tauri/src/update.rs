use crate::config::{UPDATE_KEY, UPDATE_URL};
use crate::util::{client, download, Fail, Res};
use base64::Engine;
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use std::path::PathBuf;
use tauri::AppHandle;
#[derive(Deserialize)]
struct Release {
    version: String,
    url: String,
    signature: String,
}
fn parts(version: &str) -> Vec<u64> {
    version
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}
fn current_exe() -> Res<PathBuf> {
    std::env::current_exe().fail()
}
async fn latest() -> Res<Release> {
    client()?
        .get(UPDATE_URL)
        .send()
        .await
        .fail()?
        .error_for_status()
        .fail()?
        .json()
        .await
        .fail()
}
fn decode(text: &str) -> Res<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .fail()?;
    String::from_utf8(bytes).fail()
}
pub fn cleanup() {
    if let Ok(exe) = current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old"));
        let _ = std::fs::remove_file(exe.with_extension("part"));
    }
}
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Res<Option<String>> {
    let release = latest().await?;
    let current = app.package_info().version.to_string();
    Ok((parts(&release.version) > parts(&current)).then_some(release.version))
}
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Res<()> {
    let release = latest().await?;
    let exe = current_exe()?;
    let fresh = exe.with_extension("new");
    download(&app, "update", &release.url, &fresh).await?;
    let key = PublicKey::decode(&decode(UPDATE_KEY)?).fail()?;
    let signature = Signature::decode(&decode(&release.signature)?).fail()?;
    let bytes = tokio::fs::read(&fresh).await.fail()?;
    if key.verify(&bytes, &signature, true).is_err() {
        let _ = tokio::fs::remove_file(&fresh).await;
        return Err("Die Signatur des Updates stimmt nicht. Lade den Launcher neu von zenocity.cc/launcher.".into());
    }
    let old = exe.with_extension("old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).fail()?;
    if let Err(error) = std::fs::rename(&fresh, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(error.to_string());
    }
    std::process::Command::new(&exe).spawn().fail()?;
    app.exit(0);
    Ok(())
}
