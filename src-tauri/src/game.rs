use crate::config::{SERVER_CONNECT, SERVER_INFO, TEAMSPEAK_ADDRESS};
use crate::detect::{fivem_app, fivem_exe, teamspeak_exe};
use crate::util::{client, dir_size, running, Fail, Res};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    online: bool,
    players: u32,
    max_players: u32,
}
#[derive(Deserialize)]
struct Dynamic {
    clients: u32,
    sv_maxclients: String,
}
#[tauri::command]
pub async fn server_status() -> ServerStatus {
    let fetch = async {
        let dynamic: Dynamic = client()?
            .get(SERVER_INFO)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .fail()?
            .error_for_status()
            .fail()?
            .json()
            .await
            .fail()?;
        Res::Ok(ServerStatus {
            online: true,
            players: dynamic.clients,
            max_players: dynamic.sv_maxclients.trim().parse().unwrap_or(0),
        })
    };
    fetch.await.unwrap_or(ServerStatus {
        online: false,
        players: 0,
        max_players: 0,
    })
}
#[tauri::command]
pub async fn play(app: AppHandle, with_teamspeak: bool) -> Res<()> {
    if fivem_exe().is_none() {
        return Err("FiveM ist nicht installiert".into());
    }
    if with_teamspeak && teamspeak_exe().is_some() {
        app.opener()
            .open_url(format!("ts3server://{TEAMSPEAK_ADDRESS}"), None::<&str>)
            .fail()?;
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
    app.opener()
        .open_url(format!("fivem://connect/{SERVER_CONNECT}"), None::<&str>)
        .fail()
}
#[tauri::command]
pub async fn clear_cache() -> Res<u64> {
    if running("FiveM.exe") || running("FiveM_GTAProcess.exe") {
        return Err("Bitte FiveM vorher schließen".into());
    }
    let data = fivem_app()
        .ok_or("FiveM ist nicht installiert")?
        .join("data");
    tauri::async_runtime::spawn_blocking(move || {
        let mut freed = 0;
        for name in ["cache", "server-cache", "server-cache-priv"] {
            let dir = data.join(name);
            if dir.is_dir() {
                freed += dir_size(&dir);
                std::fs::remove_dir_all(&dir).map_err(|e| format!("{name}: {e}"))?;
            }
        }
        Ok(freed)
    })
    .await
    .fail()?
}
