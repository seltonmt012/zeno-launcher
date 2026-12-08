use crate::detect::{fivem_app, teamspeak_plugins};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
pub const TEAMSPEAK_UID: &str = "LWeQIYRjtqvgHQU/K7VQZ1KqSFU=";
pub const INGAME_CHANNEL: u32 = 3228;
const QUERY_PORT: u16 = 25639;
pub struct TsLog {
    pub loaded: bool,
    pub started: bool,
    pub error: Option<String>,
}
#[derive(Default)]
pub struct Session {
    pub when: String,
    pub yaca_started: bool,
    pub yaca_loaded: bool,
    pub tried: bool,
    pub connected: bool,
    pub init_error: bool,
    pub dropped: bool,
    pub script_error: Option<String>,
}
pub struct TsTab {
    pub uid: Option<String>,
    pub channel: Option<u32>,
}
fn config_dir() -> Option<PathBuf> {
    teamspeak_plugins()?.parent().map(Path::to_path_buf)
}
fn newest(dir: &Path, prefix: &str, count: usize) -> Vec<(PathBuf, SystemTime)> {
    let mut files: Vec<(PathBuf, SystemTime)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    files.truncate(count);
    files
}
fn message(line: &str) -> String {
    line.rsplit('|').next().unwrap_or(line).trim().to_string()
}
pub fn teamspeak_log(since: Option<SystemTime>) -> Option<TsLog> {
    let (path, modified) = newest(&config_dir()?.join("logs"), "ts3client_", 1).pop()?;
    if since.is_some_and(|s| modified < s) {
        return Some(TsLog {
            loaded: false,
            started: false,
            error: None,
        });
    }
    let text = std::fs::read_to_string(path).ok()?;
    let lower = text.to_lowercase();
    let error = text
        .lines()
        .rev()
        .find(|l| {
            let l = l.to_lowercase();
            (l.contains("|error")
                || l.contains("|critical")
                || l.contains("failed to open plugin")
                || l.contains("api version"))
                && (l.contains("yaca") || l.contains("yet-another") || l.contains("|plugins"))
        })
        .map(message);
    Some(TsLog {
        loaded: lower.contains("loading plugin: yaca_win64.dll"),
        started: lower.contains("websocket started at"),
        error,
    })
}
fn session_time(path: &Path) -> String {
    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stamp = name.trim_start_matches("CitizenFX_log_");
    match (
        stamp.get(5..7),
        stamp.get(8..10),
        stamp.get(11..13),
        stamp.get(13..15),
    ) {
        (Some(m), Some(d), Some(h), Some(min)) => format!("{d}.{m}. {h}:{min}"),
        _ => stamp.to_string(),
    }
}
pub fn last_session() -> Option<Session> {
    for (path, _) in newest(&fivem_app()?.join("logs"), "CitizenFX_log_", 6) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        if !text.contains("Creating script environments for zeno_core") {
            continue;
        }
        let mut s = Session {
            when: session_time(&path),
            ..Session::default()
        };
        for line in text.lines() {
            if line.contains("Creating script environments for yaca-voice") {
                s.yaca_started = true;
            } else if line.contains("YaCA Client loaded") {
                s.yaca_loaded = true;
            } else if line.contains("Trying to Connect to YaCA WebSocket") {
                s.tried = true;
            } else if line.contains("Successfully connected to the voice plugin") {
                s.connected = true;
                s.dropped = false;
            } else if line.contains("[YACA-Websocket]: client disconnected") && s.connected {
                s.dropped = true;
            } else if line.contains("[YACA-Websocket]: Error while initializing plugin") {
                s.init_error = true;
            } else if line.contains("SCRIPT ERROR") && line.contains("yaca") {
                s.script_error = Some(
                    line.split("SCRIPT ERROR")
                        .nth(1)
                        .unwrap_or(line)
                        .trim_start_matches(':')
                        .trim()
                        .to_string(),
                );
            }
        }
        return Some(s);
    }
    None
}
fn api_key() -> Option<String> {
    std::fs::read_to_string(config_dir()?.join("clientquery.ini"))
        .ok()?
        .lines()
        .find_map(|l| l.trim().strip_prefix("api_key=").map(str::to_string))
        .filter(|k| !k.is_empty())
}
fn unescape(value: &str) -> String {
    value
        .replace("\\/", "/")
        .replace("\\s", " ")
        .replace("\\p", "|")
        .replace("\\\\", "\\")
}
struct Query {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}
impl Query {
    fn open() -> Option<Self> {
        let addr = SocketAddr::from(([127, 0, 0, 1], QUERY_PORT));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
        stream
            .set_read_timeout(Some(Duration::from_millis(1500)))
            .ok()?;
        let writer = stream.try_clone().ok()?;
        let mut query = Query {
            reader: BufReader::new(stream),
            writer,
        };
        let mut line = String::new();
        while query.reader.read_line(&mut line).ok()? > 0 {
            if line.contains("selected schandlerid") {
                break;
            }
            line.clear();
        }
        let key = api_key()?;
        query
            .send(&format!("auth apikey={key}"))?
            .1
            .then_some(query)
    }
    fn send(&mut self, command: &str) -> Option<(Vec<String>, bool)> {
        self.writer
            .write_all(format!("{command}\n").as_bytes())
            .ok()?;
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let line = line.trim_matches(|c| c == '\r' || c == '\n').to_string();
            if let Some(rest) = line.strip_prefix("error ") {
                return Some((lines, rest.starts_with("id=0 ")));
            }
            if !line.is_empty() {
                lines.push(line);
            }
        }
    }
    fn value(&mut self, command: &str, key: &str) -> Option<String> {
        let (lines, ok) = self.send(command)?;
        if !ok {
            return None;
        }
        lines
            .iter()
            .flat_map(|l| l.split(' '))
            .find_map(|p| p.strip_prefix(&format!("{key}=")).map(unescape))
    }
}
pub fn teamspeak_tabs() -> Option<Vec<TsTab>> {
    let mut query = Query::open()?;
    let (lines, ok) = query.send("serverconnectionhandlerlist")?;
    if !ok {
        return None;
    }
    let ids: Vec<String> = lines
        .iter()
        .flat_map(|l| l.split('|'))
        .filter_map(|p| p.strip_prefix("schandlerid=").map(str::to_string))
        .collect();
    let mut tabs = Vec::new();
    for id in ids {
        if !query.send(&format!("use schandlerid={id}"))?.1 {
            continue;
        }
        let uid = query.value(
            "servervariable virtualserver_unique_identifier",
            "virtualserver_unique_identifier",
        );
        let channel = uid
            .as_ref()
            .and_then(|_| query.value("whoami", "cid"))
            .and_then(|c| c.parse().ok());
        tabs.push(TsTab { uid, channel });
    }
    let _ = query.send("quit");
    Some(tabs)
}
pub fn recent_crashes(days: u64) -> usize {
    let Some(dir) = fivem_app().map(|a| a.join("crashes")) else {
        return 0;
    };
    let limit = SystemTime::now() - Duration::from_secs(days * 86_400);
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("dmp"))
        })
        .filter(|e| {
            e.metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t > limit)
        })
        .count()
}
pub fn graphics_mods() -> Vec<PathBuf> {
    let Some(dir) = fivem_app().map(|a| a.join("plugins")) else {
        return Vec::new();
    };
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}
pub fn fivem_cfg() -> Option<PathBuf> {
    crate::util::env_dir("APPDATA")
        .map(|p| p.join(r"CitizenFX\fivem.cfg"))
        .filter(|p| p.is_file())
}
pub fn gta_voice_enabled() -> bool {
    fivem_cfg()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|t| {
            t.lines().any(|l| {
                l.split_whitespace().collect::<Vec<_>>()
                    == ["seta", "\"profile_voiceEnable\"", "\"1\""]
            })
        })
}
pub fn disable_gta_voice() -> Result<(), String> {
    let path = fivem_cfg().ok_or("fivem.cfg nicht gefunden")?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let fixed: Vec<String> = text
        .lines()
        .map(|l| {
            if l.contains("\"profile_voiceEnable\"") {
                "seta \"profile_voiceEnable\" \"0\"".to_string()
            } else {
                l.to_string()
            }
        })
        .collect();
    std::fs::write(path, fixed.join("\n") + "\n").map_err(|e| e.to_string())
}
