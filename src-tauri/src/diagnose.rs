use crate::config::{FILE_SERVER, GAME_SERVER, TEAMSPEAK_ADDRESS, YACA_PORT};
use crate::detect::{self, fivem_app, fivem_exe, teamspeak_exe, teamspeak_plugins, Status};
use crate::util::{download, env_dir, hidden, kill, running, temp_file, Fail, Res};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;
const LAYERS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const MICROPHONE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
const VC_REDIST: &str = "https://aka.ms/vs/17/release/vc_redist.x64.exe";
const DIRECTX: &str = "https://download.microsoft.com/download/1/7/1/1718CCC4-6315-4D8E-9543-8E28A4E18C4C/dxwebsetup.exe";
const VOICE_PLUGINS: [&str; 3] = ["saltychat", "tokovoip", "task_force_radio"];
const TEAMSPEAK_PROCESS: &str = "ts3client_win64.exe";
const FIVEM_PROCESSES: [&str; 4] = [
    "FiveM.exe",
    "FiveM_b3407_GTAProcess.exe",
    "FiveM_ChromeBrowser.exe",
    "FiveM_SteamChild.exe",
];
#[derive(Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Warn,
    Error,
}
#[derive(Serialize)]
pub struct Check {
    id: &'static str,
    group: &'static str,
    title: String,
    level: Level,
    detail: String,
    fix: Option<&'static str>,
}
struct Addon {
    key: String,
    value: String,
    info: String,
    enabled: bool,
}
fn check(
    id: &'static str,
    group: &'static str,
    title: impl Into<String>,
    level: Level,
    detail: impl Into<String>,
    fix: Option<&'static str>,
) -> Check {
    Check {
        id,
        group,
        title: title.into(),
        level,
        detail: detail.into(),
        fix,
    }
}
fn runs_as_admin(exe: &Path) -> bool {
    let name = exe.display().to_string();
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .any(|root| {
            RegKey::predef(root)
                .open_subkey(LAYERS)
                .and_then(|k| k.get_value::<String, _>(&name))
                .is_ok_and(|v| {
                    v.split_whitespace()
                        .any(|f| f.eq_ignore_ascii_case("RUNASADMIN"))
                })
        })
}
fn remove_admin_flag(exe: &Path) -> Res<()> {
    let name = exe.display().to_string();
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(LAYERS, KEY_READ | KEY_SET_VALUE)
        .fail()?;
    let Ok(value) = key.get_value::<String, _>(&name) else {
        return Err("Der Admin-Start ist für alle Benutzer gesetzt. Rechtsklick auf die Verknüpfung, Eigenschaften, Kompatibilität und den Haken bei „Als Administrator ausführen“ entfernen.".into());
    };
    let rest: Vec<&str> = value
        .split_whitespace()
        .filter(|f| !f.eq_ignore_ascii_case("RUNASADMIN"))
        .collect();
    if rest.iter().all(|f| *f == "~") {
        key.delete_value(&name).fail()
    } else {
        key.set_value(&name, &rest.join(" ")).fail()
    }
}
fn other_teamspeaks() -> Vec<String> {
    let mut names = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let Ok(uninstall) = RegKey::predef(root).open_subkey(UNINSTALL) else {
            continue;
        };
        for key in uninstall.enum_keys().flatten() {
            let Ok(entry) = uninstall.open_subkey(&key) else {
                continue;
            };
            let Ok(name) = entry.get_value::<String, _>("DisplayName") else {
                continue;
            };
            if name.starts_with("TeamSpeak")
                && !name.starts_with("TeamSpeak 3")
                && !name.contains("SDK")
            {
                names.push(name);
            }
        }
    }
    names.sort();
    names.dedup();
    names
}
fn settings_db() -> Option<PathBuf> {
    let db = teamspeak_plugins()?.parent()?.join("settings.db");
    db.is_file().then_some(db)
}
fn addons() -> Vec<Addon> {
    let Some(db) = settings_db() else {
        return Vec::new();
    };
    let Ok(conn) = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare("SELECT key, value FROM Addons") else {
        return Vec::new();
    };
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
    let Ok(rows) = rows else { return Vec::new() };
    rows.flatten()
        .map(|(key, value)| {
            let info = value
                .lines()
                .find_map(|l| l.trim().strip_prefix("info="))
                .unwrap_or_default()
                .to_lowercase();
            let enabled = !value.lines().any(|l| l.trim() == "enabled=false");
            Addon {
                key,
                value,
                info,
                enabled,
            }
        })
        .collect()
}
fn set_addons(matches: &dyn Fn(&str) -> bool, enabled: bool) -> Res<usize> {
    if running(TEAMSPEAK_PROCESS) {
        kill(TEAMSPEAK_PROCESS);
        std::thread::sleep(Duration::from_millis(1200));
    }
    let db = settings_db().ok_or("TeamSpeak-Einstellungen nicht gefunden")?;
    let _ = std::fs::copy(&db, db.with_extension("db.zeno-backup"));
    let conn = Connection::open(db).fail()?;
    let mut changed = 0;
    for addon in addons()
        .into_iter()
        .filter(|a| matches(&a.info) && a.enabled != enabled)
    {
        let mut lines: Vec<&str> = addon
            .value
            .lines()
            .filter(|l| !l.trim().starts_with("enabled="))
            .collect();
        if !enabled {
            lines.push("enabled=false");
        }
        conn.execute(
            "UPDATE Addons SET value = ?1 WHERE key = ?2",
            (lines.join("\n"), &addon.key),
        )
        .fail()?;
        changed += 1;
    }
    Ok(changed)
}
fn is_voice_plugin(name: &str) -> bool {
    let name = name.to_lowercase();
    VOICE_PLUGINS.iter().any(|v| name.contains(v))
}
fn conflicting_plugins() -> Vec<PathBuf> {
    let Some(dir) = teamspeak_plugins() else {
        return Vec::new();
    };
    let disabled: Vec<String> = addons()
        .into_iter()
        .filter(|a| !a.enabled)
        .map(|a| a.info)
        .collect();
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")))
        .filter(|p| {
            let stem = p
                .file_stem()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_lowercase();
            is_voice_plugin(&stem)
                && !disabled
                    .iter()
                    .any(|d| !d.is_empty() && stem.starts_with(d.as_str()))
        })
        .collect()
}
fn system_file(name: &str) -> bool {
    env_dir("SystemRoot").is_some_and(|s| s.join("System32").join(name).is_file())
}
fn vc_runtime_ok() -> bool {
    ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"]
        .iter()
        .all(|f| system_file(f))
}
fn port_in_use(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_err()
}
fn reachable(host: &str, port: u16) -> bool {
    (host, port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .is_some_and(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(4)).is_ok())
}
fn microphone_blocked() -> bool {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    [MICROPHONE.to_string(), format!(r"{MICROPHONE}\NonPackaged")]
        .iter()
        .any(|k| {
            root.open_subkey(k)
                .and_then(|k| k.get_value::<String, _>("Value"))
                .is_ok_and(|v| v == "Deny")
        })
}
fn steam_gta(status: &Status) -> bool {
    status
        .gta
        .legacy
        .as_deref()
        .is_some_and(|p| p.to_lowercase().contains("steamapps"))
}
fn teamspeak_checks(status: &Status, list: &mut Vec<Check>) {
    let group = "TeamSpeak und YaCA";
    let Some(exe) = teamspeak_exe() else {
        list.push(check("ts_missing", group, "TeamSpeak 3 fehlt", Level::Error, "Ohne TeamSpeak 3 hast du keinen Sprachchat. Im Tab Installation richtet der Launcher es ein.", None));
        return;
    };
    let is_32bit = exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_lowercase().contains("win32"));
    match status.teamspeak.version.as_deref() {
        _ if is_32bit => list.push(check("ts_version", group, "32-Bit-TeamSpeak installiert", Level::Error, "YaCA gibt es nur für die 64-Bit-Version. TeamSpeak meldet dann „This add-on is not available for your platform“.", Some("64-Bit installieren"))),
        Some(v) if !v.starts_with("3.6") => list.push(check("ts_version", group, "TeamSpeak ist veraltet", Level::Error, format!("Installiert ist Version {v}. YaCA läuft nur mit TeamSpeak 3.6."), Some("Aktualisieren"))),
        v => list.push(check("ts_version", group, "TeamSpeak 3 ist installiert", Level::Ok, v.map(|v| format!("Version {v}")).unwrap_or_else(|| exe.display().to_string()), None)),
    }
    if runs_as_admin(&exe) {
        list.push(check("ts_admin", group, "TeamSpeak startet als Administrator", Level::Error, "TeamSpeak und FiveM müssen mit denselben Rechten laufen. Sonst kommen Tastendrücke aus dem Spiel nicht an und Funk geht nicht.", Some("Admin-Start abschalten")));
    }
    let others = other_teamspeaks();
    if running("TeamSpeak.exe") {
        list.push(check("ts_new", group, "TeamSpeak 5 oder 6 läuft", Level::Warn, "Mit der neuen TeamSpeak-Version funktioniert YaCA nicht. Schließe sie und starte TeamSpeak 3.", None));
    } else if !others.is_empty() {
        list.push(check(
            "ts_new",
            group,
            "Neuere TeamSpeak-Version gefunden",
            Level::Warn,
            format!(
                "{} ist installiert. Für Zeno City immer TeamSpeak 3 starten.",
                others.join(", ")
            ),
            None,
        ));
    }
    let all = addons();
    if !status.yaca.installed {
        list.push(check(
            "yaca",
            group,
            "YaCA-Plugin fehlt",
            Level::Error,
            "Das Plugin liegt nicht im TeamSpeak-Pluginordner.",
            Some("Installieren"),
        ));
    } else if all.iter().any(|a| a.info.contains("yaca") && !a.enabled) {
        list.push(check("yaca_disabled", group, "YaCA ist in TeamSpeak ausgeschaltet", Level::Error, "Im Spiel steht dann „Das Voice-Plugin wurde noch nicht initialisiert“. Der Launcher schaltet es wieder ein, TeamSpeak wird dafür kurz geschlossen.", Some("Einschalten")));
    } else if running(TEAMSPEAK_PROCESS) {
        if port_in_use(YACA_PORT) {
            list.push(check(
                "yaca_live",
                group,
                "YaCA läuft",
                Level::Ok,
                "TeamSpeak ist gestartet und YaCA wartet auf FiveM.",
                None,
            ));
        } else {
            list.push(check("yaca_live", group, "YaCA antwortet nicht", Level::Error, "TeamSpeak läuft, aber das Plugin ist nicht geladen. Meist fehlt DirectX oder das Plugin ist unter Extras, Plugins abgehakt. Neu installieren hilft fast immer.", Some("Neu installieren")));
        }
    } else {
        list.push(check(
            "yaca_live",
            group,
            "YaCA ist installiert",
            Level::Ok,
            "Starte TeamSpeak vor FiveM, dann verbindet sich YaCA von selbst.",
            Some("TeamSpeak starten"),
        ));
    }
    let conflicts = conflicting_plugins();
    if !conflicts.is_empty() {
        let names: Vec<String> = conflicts
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        list.push(check("voice_conflict", group, "Anderes Voice-Plugin aktiv", Level::Warn, format!("{} kommt von einem anderen Server und kann YaCA stören. Der Launcher schaltet es nur aus, löschen musst du nichts.", names.join(", ")), Some("Ausschalten")));
    }
    if !system_file("X3DAudio1_7.dll") {
        list.push(check("directx", group, "DirectX-Laufzeit fehlt", Level::Error, "YaCA braucht X3DAudio1_7.dll aus der DirectX-Laufzeit. Ohne sie meldet TeamSpeak „Failed to open Plugin“.", Some("Installieren")));
    }
    if !vc_runtime_ok() {
        list.push(check(
            "vc_runtime",
            group,
            "Visual C++ Runtime fehlt",
            Level::Error,
            "TeamSpeak und FiveM brauchen die Microsoft Visual C++ Runtime (x64).",
            Some("Installieren"),
        ));
    }
    if microphone_blocked() {
        list.push(check("microphone", group, "Windows blockiert dein Mikrofon", Level::Error, "In den Datenschutz-Einstellungen ist der Mikrofonzugriff für Desktop-Apps aus. Dann hört dich niemand.", Some("Einstellungen öffnen")));
    }
}
fn game_checks(status: &Status, list: &mut Vec<Check>) {
    let group = "FiveM und GTA V";
    match fivem_exe() {
        None => list.push(check("fivem_missing", group, "FiveM fehlt", Level::Error, "Im Tab Installation richtet der Launcher FiveM ein.", None)),
        Some(exe) if runs_as_admin(&exe) => list.push(check("fivem_admin", group, "FiveM startet als Administrator", Level::Error, "FiveM meldet dann oft „Could not validate game ownership“ und YaCA funktioniert nicht.", Some("Admin-Start abschalten"))),
        Some(exe) => list.push(check("fivem", group, "FiveM ist installiert", Level::Ok, exe.display().to_string(), None)),
    }
    if let Some(legacy) = &status.gta.legacy {
        list.push(check(
            "gta",
            group,
            "GTA V Legacy gefunden",
            Level::Ok,
            legacy.clone(),
            None,
        ));
    } else if status.gta.enhanced.is_some() {
        list.push(check("gta", group, "Nur GTA V Enhanced installiert", Level::Error, "FiveM läuft nur mit der Legacy-Version. Bei Steam heißt sie einfach „Grand Theft Auto V“.", None));
    } else {
        list.push(check(
            "gta",
            group,
            "GTA V nicht gefunden",
            Level::Warn,
            "Liegt GTA V in einem eigenen Ordner, fragt FiveM beim ersten Start danach.",
            None,
        ));
    }
    if steam_gta(status) && !running("steam.exe") {
        list.push(check("steam", group, "Steam läuft nicht", Level::Warn, "Dein GTA kommt von Steam. Starte Steam vor FiveM, sonst kommt „Could not validate game ownership“.", Some("Steam starten")));
    }
    let net = "Verbindung";
    if reachable(GAME_SERVER, 443) {
        list.push(check(
            "server",
            net,
            "Zeno City ist erreichbar",
            Level::Ok,
            GAME_SERVER,
            None,
        ));
    } else {
        list.push(check("server", net, "Zeno City ist nicht erreichbar", Level::Error, "Entweder ist der Server gerade down oder deine Verbindung blockiert ihn. Schau in den Discord, ob ein Neustart läuft.", None));
    }
    if reachable(FILE_SERVER, 80) {
        list.push(check(
            "files",
            net,
            "Download-Server ist erreichbar",
            Level::Ok,
            FILE_SERVER,
            None,
        ));
    } else {
        list.push(check("files", net, "Download-Server ist blockiert", Level::Error, format!("{FILE_SERVER} antwortet nicht. Dann hängt FiveM bei „Downloading … (0 of …)“. Häufig blockt eine Router-Kindersicherung, eine Firewall oder ein VPN."), None));
    }
}
pub fn run(status: &Status) -> Vec<Check> {
    let mut list = Vec::new();
    teamspeak_checks(status, &mut list);
    game_checks(status, &mut list);
    list
}
async fn elevated_setup(app: &AppHandle, id: &str, url: &str, args: &str) -> Res<bool> {
    let setup = temp_file(&format!("{id}.exe"));
    download(app, id, url, &setup).await?;
    let script = format!("$p = Start-Process -FilePath '{}' -ArgumentList {args} -Verb RunAs -Wait -PassThru; exit $p.ExitCode", setup.display().to_string().replace('\'', "''"));
    let status = tauri::async_runtime::spawn_blocking(move || {
        hidden("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
    })
    .await
    .fail()?
    .fail()?;
    let _ = tokio::fs::remove_file(&setup).await;
    Ok(status.success())
}
pub async fn fix(app: &AppHandle, id: &str) -> Res<String> {
    match id {
        "ts_admin" => {
            remove_admin_flag(&teamspeak_exe().ok_or("TeamSpeak nicht gefunden")?)?;
            Ok("TeamSpeak startet ab jetzt ohne Adminrechte. Starte es einmal neu.".into())
        }
        "fivem_admin" => {
            remove_admin_flag(&fivem_exe().ok_or("FiveM nicht gefunden")?)?;
            Ok("FiveM startet ab jetzt ohne Adminrechte.".into())
        }
        "ts_version" => {
            crate::install::install_teamspeak(app.clone()).await?;
            Ok("TeamSpeak 3.6.2 (64 Bit) ist installiert.".into())
        }
        "yaca" | "yaca_live" if id == "yaca" || running(TEAMSPEAK_PROCESS) => {
            let version = crate::install::install_yaca(app.clone(), true).await?;
            Ok(format!(
                "YaCA {version} ist installiert. Starte TeamSpeak neu."
            ))
        }
        "yaca_live" => tool(app, "reconnect_ts").await,
        "yaca_disabled" => {
            let changed = tauri::async_runtime::spawn_blocking(|| {
                set_addons(&|info| info.contains("yaca"), true)
            })
            .await
            .fail()??;
            Ok(if changed > 0 {
                "YaCA ist wieder eingeschaltet. Starte TeamSpeak neu.".into()
            } else {
                "YaCA war schon eingeschaltet.".into()
            })
        }
        "voice_conflict" => {
            tauri::async_runtime::spawn_blocking(|| {
                set_addons(&is_voice_plugin, false)?;
                let rest = conflicting_plugins();
                if !rest.is_empty() {
                    let target = teamspeak_plugins()
                        .and_then(|p| p.parent().map(|d| d.join("plugins_deaktiviert")))
                        .ok_or("Pluginordner nicht gefunden")?;
                    std::fs::create_dir_all(&target).fail()?;
                    for file in rest {
                        if let Some(name) = file.file_name() {
                            std::fs::rename(&file, target.join(name)).fail()?;
                        }
                    }
                }
                Res::Ok(())
            })
            .await
            .fail()??;
            Ok("Das andere Voice-Plugin ist ausgeschaltet. Unter Extras, Plugins kannst du es jederzeit wieder einschalten.".into())
        }
        "directx" => {
            elevated_setup(app, "directx", DIRECTX, "'/Q'").await?;
            if system_file("X3DAudio1_7.dll") {
                Ok("DirectX-Laufzeit ist installiert. Starte TeamSpeak neu.".into())
            } else {
                Err("Installation abgebrochen. Bitte die Windows-Abfrage bestätigen.".into())
            }
        }
        "vc_runtime" => {
            let ok = elevated_setup(
                app,
                "vc_runtime",
                VC_REDIST,
                "'/install','/passive','/norestart'",
            )
            .await?;
            if ok || vc_runtime_ok() {
                Ok("Visual C++ Runtime ist installiert.".into())
            } else {
                Err("Installation abgebrochen. Bitte die Windows-Abfrage bestätigen.".into())
            }
        }
        "microphone" => {
            app.opener()
                .open_url("ms-settings:privacy-microphone", None::<&str>)
                .fail()?;
            Ok("Schalte „Desktop-Apps den Zugriff auf das Mikrofon erlauben“ ein.".into())
        }
        "steam" => {
            app.opener()
                .open_url("steam://open/main", None::<&str>)
                .fail()?;
            Ok("Steam wird gestartet.".into())
        }
        _ => Err("Dafür gibt es keine automatische Reparatur".into()),
    }
}
fn open_dir(app: &AppHandle, dir: Option<PathBuf>, missing: &str) -> Res<String> {
    let dir = dir
        .filter(|d| d.is_dir())
        .ok_or_else(|| missing.to_string())?;
    app.opener()
        .open_path(dir.display().to_string(), None::<&str>)
        .fail()?;
    Ok(String::new())
}
pub async fn tool(app: &AppHandle, id: &str) -> Res<String> {
    match id {
        "clear_cache" => crate::game::clear_cache()
            .await
            .map(|freed| format!("{} MB freigegeben.", freed / 1_048_576)),
        "fix_ros" => {
            if FIVEM_PROCESSES.iter().any(|p| running(p)) || running("GTA5.exe") {
                return Err("Bitte FiveM und GTA vorher schließen".into());
            }
            let mut removed = 0;
            if let Some(dir) = env_dir("LOCALAPPDATA")
                .map(|p| p.join("DigitalEntitlements"))
                .filter(|d| d.is_dir())
            {
                std::fs::remove_dir_all(dir).fail()?;
                removed += 1;
            }
            if let Some(file) = env_dir("APPDATA")
                .map(|p| p.join(r"CitizenFX\ros_id.dat"))
                .filter(|f| f.is_file())
            {
                std::fs::remove_file(file).fail()?;
                removed += 1;
            }
            Ok(if removed > 0 {
                "Rockstar-Anmeldung zurückgesetzt. Starte FiveM neu.".into()
            } else {
                "Nichts zu reparieren, hier ist alles sauber.".into()
            })
        }
        "kill_fivem" => {
            let open: Vec<&str> = FIVEM_PROCESSES.into_iter().filter(|p| running(p)).collect();
            open.iter().for_each(|p| kill(p));
            Ok(if open.is_empty() {
                "FiveM lief nicht.".into()
            } else {
                "FiveM ist beendet.".into()
            })
        }
        "reconnect_ts" => {
            if teamspeak_exe().is_none() {
                return Err("TeamSpeak 3 ist nicht installiert".into());
            }
            app.opener()
                .open_url(format!("ts3server://{TEAMSPEAK_ADDRESS}"), None::<&str>)
                .fail()?;
            Ok("TeamSpeak verbindet sich mit Zeno City.".into())
        }
        "open_plugins" => open_dir(
            app,
            teamspeak_plugins(),
            "TeamSpeak-Pluginordner nicht gefunden",
        ),
        "open_crashes" => open_dir(
            app,
            fivem_app().map(|a| a.join("crashes")),
            "Keine Absturzberichte vorhanden",
        ),
        "open_logs" => open_dir(
            app,
            fivem_app().map(|a| a.join("logs")),
            "Keine FiveM-Logs vorhanden",
        ),
        _ => Err("Unbekanntes Werkzeug".into()),
    }
}
pub fn report(app: &AppHandle, status: &Status, checks: &[Check]) -> String {
    let windows = hidden("cmd")
        .args(["/C", "ver"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let line = |name: &str, c: &detect::Component| {
        format!(
            "{name}: {}{}{}",
            if c.installed { "ja" } else { "nein" },
            c.version
                .as_ref()
                .map(|v| format!(", {v}"))
                .unwrap_or_default(),
            c.path
                .as_ref()
                .map(|p| format!(", {p}"))
                .unwrap_or_default()
        )
    };
    let yes = |b: bool| if b { "ja" } else { "nein" };
    let mut out = vec![
        format!("Zeno City Launcher {}", app.package_info().version),
        windows,
        format!(
            "GTA V Legacy: {}",
            status.gta.legacy.as_deref().unwrap_or("nicht gefunden")
        ),
        format!(
            "GTA V Enhanced: {}",
            status.gta.enhanced.as_deref().unwrap_or("nicht gefunden")
        ),
        line("FiveM", &status.fivem),
        line("TeamSpeak 3", &status.teamspeak),
        line("YaCA", &status.yaca),
        line("Discord", &status.discord),
        format!(
            "TeamSpeak-Plugins: {}",
            teamspeak_plugins()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        ),
        format!(
            "Läuft: TeamSpeak {}, FiveM {}, Steam {}, YaCA-Port {}",
            yes(running(TEAMSPEAK_PROCESS)),
            yes(running("FiveM.exe")),
            yes(running("steam.exe")),
            yes(port_in_use(YACA_PORT))
        ),
        String::from("Prüfung:"),
    ];
    for c in checks {
        let mark = match c.level {
            Level::Ok => "OK",
            Level::Warn => "HINWEIS",
            Level::Error => "FEHLER",
        };
        out.push(format!("[{mark}] {}: {}", c.title, c.detail));
    }
    out.join("\n")
}
