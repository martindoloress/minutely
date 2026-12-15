//! Connect to Claude: registers the app's own `minutely-mcp` with Claude Desktop
//! (its `claude_desktop_config.json`) and Claude Code (`claude mcp add`), when
//! the user clicks in Settings. Nothing is edited before that.
//!
//! Claude Desktop's config also holds its preferences and other servers, so the
//! edit keeps everything else as it was: key order, indent, permissions. It's
//! backed up first, and a file that isn't valid JSON is left alone.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;
use serde_json::{Map, Value};

const NAME: &str = "minutely";

/// One client: whether it's installed, and the path its `minutely` entry runs.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    installed: bool,
    connected_to: Option<String>,
    /// Can't tell (e.g. a config that isn't valid JSON).
    problem: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// The `minutely-mcp` this copy of the app would register.
    server: String,
    /// Why this copy can't be registered, if it can't.
    server_problem: Option<String>,
    desktop: Client,
    code: Client,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// The app's own `minutely-mcp`, and why it can't be registered, if it can't.
fn server() -> (PathBuf, Option<String>) {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return (PathBuf::new(), Some(format!("Can't find the app's executable: {e}"))),
    };
    let path = exe.with_file_name("minutely-mcp");
    let text = path.to_string_lossy();
    let problem = if text.contains("/AppTranslocation/") || text.starts_with("/Volumes/") {
        Some("Move Minutely to the Applications folder and open it from there first, so the path stays the same.".into())
    } else if !text.contains(".app/Contents/MacOS/") {
        Some("Only in the built app, not a development build.".into())
    } else if !path.is_file() {
        Some("This copy of Minutely has no minutely-mcp. Reinstall it.".into())
    } else {
        None
    };
    (path, problem)
}

// ---- Claude Desktop ----

fn desktop_dir() -> PathBuf {
    home().join("Library/Application Support/Claude")
}

fn desktop_config() -> PathBuf {
    desktop_dir().join("claude_desktop_config.json")
}

fn desktop_installed() -> bool {
    desktop_dir().is_dir() || Path::new("/Applications/Claude.app").exists()
}

/// The `command` of `mcpServers.minutely` in a config.
fn entry(config: &Value) -> Option<String> {
    config.get("mcpServers")?.get(NAME)?.get("command")?.as_str().map(String::from)
}

fn read_json(path: &Path) -> Result<Option<Value>, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{} isn't valid JSON ({e}), so Minutely leaves it alone.", tilde(path))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Can't read {}: {e}", tilde(path))),
    }
}

fn desktop_status() -> Client {
    let installed = desktop_installed();
    match read_json(&desktop_config()) {
        Ok(config) => Client { installed, connected_to: config.as_ref().and_then(entry), problem: None },
        Err(e) => Client { installed, connected_to: None, problem: Some(e) },
    }
}

/// The config with `mcpServers.minutely` running `server`, or None when it already does.
/// Everything else is kept, in order. `text` is the file, or None when there isn't one.
pub(crate) fn merge(text: Option<&str>, server: &str) -> Result<Option<String>, String> {
    let mut config: Value = match text {
        Some(text) => serde_json::from_str(text)
            .map_err(|e| format!("Claude Desktop's config isn't valid JSON ({e}), so Minutely leaves it alone."))?,
        None => Value::Object(Map::new()),
    };
    let root = config
        .as_object_mut()
        .ok_or("Claude Desktop's config isn't a JSON object, so Minutely leaves it alone.")?;
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or("mcpServers in Claude Desktop's config isn't an object, so Minutely leaves it alone.")?;
    match servers.get_mut(NAME) {
        Some(Value::Object(ours)) => {
            if ours.get("command").and_then(Value::as_str) == Some(server) {
                return Ok(None);
            }
            ours.insert("command".into(), Value::String(server.into()));
        }
        Some(_) => return Err("The minutely entry in Claude Desktop's config isn't an object, so Minutely leaves it alone.".into()),
        None => {
            let mut ours = Map::new();
            ours.insert("command".into(), Value::String(server.into()));
            servers.insert(NAME.into(), Value::Object(ours));
        }
    }
    let mut out = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    if text.is_some_and(|t| t.ends_with('\n')) {
        out.push('\n');
    }
    Ok(Some(out))
}

/// Backs up the config, then writes the new one through a temporary file,
/// with the old one's permissions.
fn write_config(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().ok_or("no folder for Claude Desktop's config")?;
    fs::create_dir_all(dir).map_err(|e| format!("Can't create {}: {e}", tilde(dir)))?;
    let old = fs::metadata(path).ok();
    if old.is_some() {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let backup = dir.join(format!("claude_desktop_config.json.minutely-backup-{secs}"));
        fs::copy(path, &backup).map_err(|e| format!("Can't back up {}: {e}", tilde(path)))?;
    }
    let tmp = dir.join(".claude_desktop_config.json.minutely-tmp");
    let result = (|| {
        fs::write(&tmp, text)?;
        if let Some(old) = &old {
            fs::set_permissions(&tmp, old.permissions())?;
        }
        fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Can't write {}: {e}", tilde(path)));
    }
    Ok(())
}

// ---- Claude Code ----

/// Finds `claude` the way the CLI does (`Notes.findClaude`).
fn find_claude() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MINUTELY_CLAUDE") {
        return Some(PathBuf::from(p)).filter(|p| is_executable(p));
    }
    let home = home();
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain([home.join(".local/bin"), home.join(".claude/local"), "/opt/homebrew/bin".into(), "/usr/local/bin".into()])
        .map(|d| d.join("claude"))
        .find(|p| is_executable(p))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// User-scope servers are in `~/.claude.json`.
fn code_status() -> Client {
    let installed = find_claude().is_some();
    match read_json(&home().join(".claude.json")) {
        Ok(config) => Client { installed, connected_to: config.as_ref().and_then(entry), problem: None },
        Err(e) => Client { installed, connected_to: None, problem: Some(e) },
    }
}

fn run_claude(claude: &Path, args: &[&str]) -> Result<(), String> {
    let out = Command::new(claude)
        .args(args)
        .current_dir(home())
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Can't run Claude Code: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let msg = if err.trim().is_empty() { String::from_utf8_lossy(&out.stdout).into_owned() } else { err.into_owned() };
    Err(format!("claude mcp {} failed: {}", args[1], msg.trim()))
}

// ---- Commands ----

fn view() -> View {
    let (path, problem) = server();
    View { server: path.to_string_lossy().into_owned(), server_problem: problem, desktop: desktop_status(), code: code_status() }
}

#[tauri::command]
pub async fn claude_connections() -> Result<View, String> {
    tauri::async_runtime::spawn_blocking(view).await.map_err(|e| e.to_string())
}

/// Adds or updates the `minutely` entry in "desktop" or "code".
#[tauri::command]
pub async fn connect_claude(client: String) -> Result<View, String> {
    tauri::async_runtime::spawn_blocking(move || connect(&client).map(|_| view())).await.map_err(|e| e.to_string())?
}

fn connect(client: &str) -> Result<(), String> {
    let (path, problem) = server();
    if let Some(problem) = problem {
        return Err(problem);
    }
    let server = path.to_string_lossy();
    match client {
        "desktop" => {
            if !desktop_installed() {
                return Err("Claude Desktop isn't installed.".into());
            }
            let config = desktop_config();
            let text = match fs::read_to_string(&config) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(format!("Can't read {}: {e}", tilde(&config))),
            };
            match merge(text.as_deref(), &server)? {
                Some(new) => write_config(&config, &new),
                None => Ok(()),
            }
        }
        "code" => {
            let claude = find_claude().ok_or("Claude Code isn't installed.")?;
            match code_status().connected_to {
                Some(p) if p == server => return Ok(()),
                Some(_) => run_claude(&claude, &["mcp", "remove", "--scope", "user", NAME])?,
                None => {}
            }
            run_claude(&claude, &["mcp", "add", "--scope", "user", NAME, "--", &server])
        }
        _ => Err(format!("unknown client {client}")),
    }
}

fn tilde(path: &Path) -> String {
    let home = home();
    match path.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::merge;

    const SERVER: &str = "/Applications/Minutely.app/Contents/MacOS/minutely-mcp";

    #[test]
    fn creates_a_missing_file() {
        let out = merge(None, SERVER).unwrap().unwrap();
        assert_eq!(out, format!("{{\n  \"mcpServers\": {{\n    \"minutely\": {{\n      \"command\": \"{SERVER}\"\n    }}\n  }}\n}}"));
    }

    #[test]
    fn refuses_invalid_json() {
        assert!(merge(Some("{ \"mcpServers\": "), SERVER).is_err());
        assert!(merge(Some("[]"), SERVER).is_err());
        assert!(merge(Some("{\"mcpServers\": []}"), SERVER).is_err());
        assert!(merge(Some("{\"mcpServers\": {\"minutely\": \"x\"}}"), SERVER).is_err());
    }

    #[test]
    fn adds_mcp_servers_after_the_other_keys() {
        let out = merge(Some("{\n  \"preferences\": {\n    \"z\": 1.5,\n    \"a\": true\n  }\n}\n"), SERVER).unwrap().unwrap();
        let expected = format!(
            "{{\n  \"preferences\": {{\n    \"z\": 1.5,\n    \"a\": true\n  }},\n  \"mcpServers\": {{\n    \"minutely\": {{\n      \"command\": \"{SERVER}\"\n    }}\n  }}\n}}\n"
        );
        assert_eq!(out, expected);
    }

    #[test]
    fn same_path_changes_nothing() {
        let text = format!("{{\n  \"mcpServers\": {{\n    \"minutely\": {{\n      \"command\": \"{SERVER}\"\n    }}\n  }}\n}}");
        assert_eq!(merge(Some(&text), SERVER).unwrap(), None);
    }

    #[test]
    fn another_path_changes_only_the_command() {
        let text = "{\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"/bin/other\",\n      \"args\": [\n        \"-m\"\n      ],\n      \"env\": {\n        \"K\": \"v\"\n      }\n    },\n    \"minutely\": {\n      \"command\": \"/old/minutely-mcp\",\n      \"args\": []\n    }\n  },\n  \"preferences\": {\n    \"ünï\": \"çödé\"\n  }\n}";
        let out = merge(Some(text), SERVER).unwrap().unwrap();
        assert_eq!(out, text.replace("/old/minutely-mcp", SERVER));
    }
}
