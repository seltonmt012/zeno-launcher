use crate::util::env_dir;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub installed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Gta {
    pub legacy: Option<String>,
    pub enhanced: Option<String>,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub gta: Gta,
    pub fivem: Component,
    pub teamspeak: Component,
    pub yaca: Component,
    pub discord: Component,
}
fn reg_string(root: winreg::HKEY, key: &str, value: &str) -> Option<String> {
    RegKey::predef(root)
        .open_subkey(key)
        .ok()?
        .get_value::<String, _>(value)
        .ok()
}
fn command_exe(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    let path = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?.to_string(),
        None => command.split(".exe").next()?.to_string() + ".exe",
    };
    let path = PathBuf::from(path);
    path.is_file().then_some(path)
}
fn protocol_exe(protocol: &str) -> Option<PathBuf> {
    let key = format!(r"Software\Classes\{protocol}\shell\open\command");
    reg_string(HKEY_CURRENT_USER, &key, "")
        .or_else(|| {
            reg_string(
                HKEY_CLASSES_ROOT,
                &format!(r"{protocol}\shell\open\command"),
                "",
            )
        })
        .and_then(|c| command_exe(&c))
}
pub fn fivem_exe() -> Option<PathBuf> {
    protocol_exe("fivem").or_else(|| {
        let exe = env_dir("LOCALAPPDATA")?.join(r"FiveM\FiveM.exe");
        exe.is_file().then_some(exe)
    })
}
pub fn fivem_app() -> Option<PathBuf> {
    let app = fivem_exe()?.parent()?.join("FiveM.app");
    app.is_dir().then_some(app)
}
fn fivem() -> Component {
    match (fivem_exe(), fivem_app()) {
        (Some(exe), Some(_)) => Component {
            installed: true,
            version: None,
            path: Some(exe.display().to_string()),
        },
        _ => Component::default(),
    }
}
pub fn teamspeak_exe() -> Option<PathBuf> {
    protocol_exe("ts3server").or_else(|| {
        [
            env_dir("ProgramFiles"),
            env_dir("LOCALAPPDATA").map(|p| p.join("Programs")),
        ]
        .into_iter()
        .flatten()
        .map(|p| p.join(r"TeamSpeak 3 Client\ts3client_win64.exe"))
        .find(|p| p.is_file())
    })
}
fn teamspeak_version() -> Option<String> {
    let key = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\TeamSpeak 3 Client";
    reg_string(HKEY_LOCAL_MACHINE, key, "DisplayVersion")
        .or_else(|| reg_string(HKEY_CURRENT_USER, key, "DisplayVersion"))
}
fn teamspeak() -> Component {
    match teamspeak_exe() {
        Some(exe) => Component {
            installed: true,
            version: teamspeak_version(),
            path: Some(exe.display().to_string()),
        },
        None => Component::default(),
    }
}
pub fn teamspeak_plugins() -> Option<PathBuf> {
    let local = teamspeak_exe()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .filter(|dir| {
            std::fs::read_to_string(dir.join("config.ini"))
                .map(|c| c.replace(' ', "").contains("ConfigLocation=1"))
                .unwrap_or(false)
        })
        .map(|dir| dir.join(r"config\plugins"));
    local.or_else(|| env_dir("APPDATA").map(|p| p.join(r"TS3Client\plugins")))
}
pub fn yaca_state(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|p| p.join("yaca-version"))
}
fn yaca(app: &AppHandle) -> Component {
    let Some(dll) = teamspeak_plugins()
        .map(|p| p.join("yaca_win64.dll"))
        .filter(|p| p.is_file())
    else {
        return Component::default();
    };
    let version = yaca_state(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|v| v.trim().to_string());
    Component {
        installed: true,
        version,
        path: Some(dll.display().to_string()),
    }
}
fn discord() -> Component {
    let found = env_dir("LOCALAPPDATA")
        .map(|p| p.join(r"Discord\Update.exe"))
        .filter(|p| p.is_file());
    Component {
        installed: found.is_some(),
        version: None,
        path: found.map(|p| p.display().to_string()),
    }
}
fn steam_libraries() -> Vec<PathBuf> {
    let root = reg_string(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
        .or_else(|| {
            reg_string(
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Valve\Steam",
                "InstallPath",
            )
        })
        .map(PathBuf::from);
    let Some(root) = root else { return Vec::new() };
    let mut libraries = vec![root.clone()];
    if let Ok(vdf) = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")) {
        for line in vdf.lines() {
            let parts: Vec<&str> = line.split('"').filter(|s| !s.trim().is_empty()).collect();
            if parts.len() == 2 && parts[0] == "path" {
                libraries.push(PathBuf::from(parts[1].replace(r"\\", r"\")));
            }
        }
    }
    libraries
}
fn gta_candidates() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(ini) =
        fivem_app().and_then(|a| std::fs::read_to_string(a.join("CitizenFX.ini")).ok())
    {
        dirs.extend(
            ini.lines()
                .filter_map(|l| l.strip_prefix("IVPath="))
                .map(|p| PathBuf::from(p.trim())),
        );
    }
    for library in steam_libraries() {
        dirs.push(library.join(r"steamapps\common\Grand Theft Auto V"));
        dirs.push(library.join(r"steamapps\common\Grand Theft Auto V Enhanced"));
    }
    if let Ok(rockstar) =
        RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\WOW6432Node\Rockstar Games")
    {
        for name in rockstar.enum_keys().flatten() {
            if let Ok(key) = rockstar.open_subkey(&name) {
                for (value, _) in key.enum_values().flatten() {
                    if value.starts_with("InstallFolder") {
                        if let Ok(path) = key.get_value::<String, _>(&value) {
                            dirs.push(PathBuf::from(path));
                        }
                    }
                }
            }
        }
    }
    if let Some(manifests) =
        env_dir("ProgramData").map(|p| p.join(r"Epic\EpicGamesLauncher\Data\Manifests"))
    {
        for entry in std::fs::read_dir(manifests).into_iter().flatten().flatten() {
            let Ok(text) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            if json["DisplayName"]
                .as_str()
                .is_some_and(|n| n.contains("Grand Theft Auto V"))
            {
                if let Some(path) = json["InstallLocation"].as_str() {
                    dirs.push(PathBuf::from(path));
                }
            }
        }
    }
    dirs
}
fn gta() -> Gta {
    let mut result = Gta::default();
    for dir in gta_candidates() {
        if result.legacy.is_none() && dir.join("GTA5.exe").is_file() {
            result.legacy = Some(dir.display().to_string());
        }
        if result.enhanced.is_none() && dir.join("GTA5_Enhanced.exe").is_file() {
            result.enhanced = Some(dir.display().to_string());
        }
    }
    result
}
pub fn collect(app: &AppHandle) -> Status {
    Status {
        gta: gta(),
        fivem: fivem(),
        teamspeak: teamspeak(),
        yaca: yaca(app),
        discord: discord(),
    }
}
#[tauri::command]
pub async fn status(app: AppHandle) -> Status {
    tauri::async_runtime::spawn_blocking(move || collect(&app))
        .await
        .unwrap_or_default()
}
