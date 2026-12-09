pub const SERVER_CONNECT: &str = "connect.zenocity.cc";
pub const SERVER_INFO: &str = "https://connect.zenocity.cc/dynamic.json";
pub const TEAMSPEAK_ADDRESS: &str = "ts.zenocity.cc";
pub const GAME_SERVER: &str = "connect.zenocity.cc";
pub const FILE_SERVER: &str = "files.zenocity.cc";
pub const YACA_PORT: u16 = 30125;
pub const FIVEM_URL: &str = "https://runtime.fivem.net/client/FiveM.exe";
pub const TEAMSPEAK_URL: &str =
    "https://files.teamspeak-services.com/releases/client/3.6.2/TeamSpeak3-Client-win64-3.6.2.exe";
pub const DISCORD_URL: &str = "https://discord.com/api/downloads/distributions/app/installers/latest?channel=stable&platform=win&arch=x64";
pub const YACA_VERSIONS: &str = "https://yaca.systems/api/changelog/getDownloads";
pub const YACA_TS_VERSION: &str = "3.6.x";
pub const UPDATE_URL: &str =
    "https://github.com/seltonmt012/zeno-launcher/releases/latest/download/latest.json";
pub const UPDATE_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEMyNThDODRGQkNBNTUzRjMKUldUelU2VzhUOGhZd21KZXhUK3dmYWxOakxvT0o1S3RxbnNoODF0OG9Kb09GUTdXUFB6ZDUwS1MK";
pub const USER_AGENT: &str = concat!("ZenoLauncher/", env!("CARGO_PKG_VERSION"));
pub fn yaca_plugin_url(version: &str) -> String {
    format!("https://cdn.yaca.systems/yaca_{version}_{YACA_TS_VERSION}.ts3_plugin")
}
