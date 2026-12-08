use crate::config::{
    yaca_plugin_url, DISCORD_URL, FIVEM_URL, TEAMSPEAK_URL, YACA_TS_VERSION, YACA_VERSIONS,
};
use crate::detect::{teamspeak_exe, teamspeak_plugins, yaca_state};
use crate::util::{client, download, env_dir, hidden, kill, running, temp_file, Fail, Res};
use serde::Deserialize;
use std::io::Read;
use std::path::Path;
use tauri::AppHandle;
const TEAMSPEAK_PROCESS: &str = "ts3client_win64.exe";
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct YacaRelease {
    version: String,
    supported_ts_versions: String,
}
#[tauri::command]
pub async fn install_fivem(app: AppHandle) -> Res<()> {
    let dir = env_dir("LOCALAPPDATA")
        .ok_or("LOCALAPPDATA fehlt")?
        .join("FiveM");
    tokio::fs::create_dir_all(&dir).await.fail()?;
    let exe = dir.join("FiveM.exe");
    download(&app, "fivem", FIVEM_URL, &exe).await?;
    hidden(&exe).current_dir(&dir).spawn().fail()?;
    Ok(())
}
#[tauri::command]
pub async fn install_teamspeak(app: AppHandle) -> Res<()> {
    let setup = temp_file("teamspeak-setup.exe");
    download(&app, "teamspeak", TEAMSPEAK_URL, &setup).await?;
    let script = format!("$p = Start-Process -FilePath '{}' -ArgumentList '/S' -Verb RunAs -Wait -PassThru; exit $p.ExitCode", setup.display().to_string().replace('\'', "''"));
    let status = tauri::async_runtime::spawn_blocking(move || {
        hidden("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
    })
    .await
    .fail()?
    .fail()?;
    let _ = tokio::fs::remove_file(&setup).await;
    if !status.success() || teamspeak_exe().is_none() {
        return Err(
            "TeamSpeak wurde nicht installiert. Bitte die Admin-Abfrage bestätigen.".into(),
        );
    }
    Ok(())
}
#[tauri::command]
pub async fn yaca_latest() -> Res<String> {
    let releases: Vec<YacaRelease> = client()?
        .get(YACA_VERSIONS)
        .send()
        .await
        .fail()?
        .error_for_status()
        .fail()?
        .json()
        .await
        .fail()?;
    releases
        .into_iter()
        .find(|r| {
            serde_json::from_str::<Vec<String>>(&r.supported_ts_versions)
                .is_ok_and(|v| v.iter().any(|t| t == YACA_TS_VERSION))
        })
        .map(|r| r.version)
        .ok_or_else(|| "Keine passende YaCA-Version gefunden".into())
}
fn extract_plugin(file: &Path, target: &Path) -> Res<()> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(file).fail()?).fail()?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).fail()?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let Ok(relative) = name.strip_prefix("plugins") else {
            continue;
        };
        if relative.as_os_str().is_empty() {
            continue;
        }
        let out = target.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).fail()?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).fail()?;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).fail()?;
        std::fs::write(&out, bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    Ok(())
}
#[tauri::command]
pub async fn install_yaca(app: AppHandle, close_teamspeak: bool) -> Res<String> {
    if teamspeak_exe().is_none() {
        return Err("Zuerst TeamSpeak 3 installieren".into());
    }
    if running(TEAMSPEAK_PROCESS) {
        if !close_teamspeak {
            return Err("teamspeak-running".into());
        }
        kill(TEAMSPEAK_PROCESS);
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
    }
    let version = yaca_latest().await?;
    let file = temp_file("yaca.ts3_plugin");
    download(&app, "yaca", &yaca_plugin_url(&version), &file).await?;
    let plugins = teamspeak_plugins().ok_or("TeamSpeak-Pluginordner nicht gefunden")?;
    let source = file.clone();
    tauri::async_runtime::spawn_blocking(move || extract_plugin(&source, &plugins))
        .await
        .fail()??;
    let _ = tokio::fs::remove_file(&file).await;
    if let Some(state) = yaca_state(&app) {
        if let Some(parent) = state.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let _ = tokio::fs::write(state, &version).await;
    }
    Ok(version)
}
#[tauri::command]
pub async fn install_discord(app: AppHandle) -> Res<()> {
    let setup = temp_file("discord-setup.exe");
    download(&app, "discord", DISCORD_URL, &setup).await?;
    hidden(&setup).spawn().fail()?;
    Ok(())
}
