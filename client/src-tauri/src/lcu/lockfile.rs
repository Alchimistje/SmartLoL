//! Finding the LCU port and auth token.
//!
//! Primary source: the `lockfile` the League client writes into its install
//! directory (`name:pid:port:password:protocol`). Fallback: the command line of
//! `LeagueClientUx.exe`, read through WMI (`Win32_Process.CommandLine`), which is
//! an operating-system API and not memory reading.

use std::path::{Path, PathBuf};

pub const DEFAULT_INSTALL_DIR: &str = r"C:\Riot Games\League of Legends";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LcuCredentials {
    pub port: u16,
    pub password: String,
    pub protocol: String,
}

impl LcuCredentials {
    pub fn base_url(&self) -> String {
        format!("{}://127.0.0.1:{}", self.protocol, self.port)
    }

    pub fn ws_url(&self) -> String {
        let scheme = if self.protocol == "https" { "wss" } else { "ws" };
        format!("{scheme}://127.0.0.1:{}/", self.port)
    }

    /// Value for the `Authorization` header (`Basic base64(riot:<token>)`).
    pub fn auth_header(&self) -> String {
        use base64::Engine;
        let raw = format!("riot:{}", self.password);
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(raw)
        )
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LockfileError {
    #[error("lockfile has {0} fields, expected 5")]
    FieldCount(usize),
    #[error("invalid port: {0}")]
    Port(String),
    #[error("empty password")]
    EmptyPassword,
}

/// Parse lockfile contents: `LeagueClient:<pid>:<port>:<password>:<protocol>`.
pub fn parse_lockfile(contents: &str) -> Result<LcuCredentials, LockfileError> {
    let parts: Vec<&str> = contents.trim().split(':').collect();
    if parts.len() != 5 {
        return Err(LockfileError::FieldCount(parts.len()));
    }
    let port = parts[2]
        .parse::<u16>()
        .map_err(|_| LockfileError::Port(parts[2].to_string()))?;
    if parts[3].is_empty() {
        return Err(LockfileError::EmptyPassword);
    }
    let protocol = match parts[4] {
        "" => "https".to_string(),
        p => p.to_string(),
    };
    Ok(LcuCredentials {
        port,
        password: parts[3].to_string(),
        protocol,
    })
}

/// Values pulled out of the `LeagueClientUx.exe` command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UxArgs {
    pub port: Option<u16>,
    pub token: Option<String>,
    pub install_dir: Option<String>,
}

/// Parse `--app-port=`, `--remoting-auth-token=` and `--install-directory=` from a
/// command line. Values may be quoted (`"--install-directory=C:\Riot Games\..."`).
pub fn parse_ux_command_line(cmdline: &str) -> UxArgs {
    fn value_of(cmdline: &str, key: &str) -> Option<String> {
        let start = cmdline.find(key)? + key.len();
        let rest = &cmdline[start..];
        // A value ends at the closing quote of its argument or at whitespace.
        let end = rest
            .find(|c: char| c == '"' || c.is_whitespace())
            .unwrap_or(rest.len());
        let v = &rest[..end];
        (!v.is_empty()).then(|| v.to_string())
    }
    fn quoted_value_of(cmdline: &str, key: &str) -> Option<String> {
        // Install dir may contain spaces; in that case the whole arg is quoted.
        let start = cmdline.find(key)? + key.len();
        let rest = &cmdline[start..];
        let quoted = cmdline[..start - key.len()].ends_with('"');
        let end = if quoted {
            rest.find('"').unwrap_or(rest.len())
        } else {
            rest.find(char::is_whitespace).unwrap_or(rest.len())
        };
        let v = rest[..end].trim_end_matches(['\\', '/']);
        (!v.is_empty()).then(|| v.to_string())
    }
    UxArgs {
        port: value_of(cmdline, "--app-port=").and_then(|p| p.parse().ok()),
        token: value_of(cmdline, "--remoting-auth-token="),
        install_dir: quoted_value_of(cmdline, "--install-directory="),
    }
}

impl UxArgs {
    pub fn credentials(&self) -> Option<LcuCredentials> {
        Some(LcuCredentials {
            port: self.port?,
            password: self.token.clone()?,
            protocol: "https".into(),
        })
    }
}

fn read_lockfile(dir: &Path) -> Option<LcuCredentials> {
    let contents = std::fs::read_to_string(dir.join("lockfile")).ok()?;
    parse_lockfile(&contents).ok()
}

/// Read the `LeagueClientUx.exe` command line via WMI. Returns `None` when the
/// client is not running. Runs PowerShell without a console window.
#[cfg(windows)]
async fn ux_command_line() -> Option<String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = tokio::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-CimInstance Win32_Process -Filter \"Name='LeagueClientUx.exe'\" | Select-Object -First 1).CommandLine",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(not(windows))]
async fn ux_command_line() -> Option<String> {
    None
}

/// Cheap check used while the client is closed: is the default lockfile there?
pub fn default_lockfile_exists(extra_dir: Option<&Path>) -> bool {
    extra_dir
        .map(|d| d.join("lockfile").exists())
        .unwrap_or(false)
        || Path::new(DEFAULT_INSTALL_DIR).join("lockfile").exists()
}

/// Find LCU credentials. `known_dir` is an install directory learned earlier
/// from the process command line (League installed outside the default path).
pub async fn discover(known_dir: Option<&Path>) -> Option<(LcuCredentials, Option<PathBuf>)> {
    if let Some(dir) = known_dir {
        if let Some(c) = read_lockfile(dir) {
            return Some((c, Some(dir.to_path_buf())));
        }
    }
    if let Some(c) = read_lockfile(Path::new(DEFAULT_INSTALL_DIR)) {
        return Some((c, None));
    }
    let args = parse_ux_command_line(&ux_command_line().await?);
    let dir = args.install_dir.as_ref().map(PathBuf::from);
    if let Some(c) = dir.as_deref().and_then(read_lockfile) {
        return Some((c, dir));
    }
    args.credentials().map(|c| (c, dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lockfile() {
        let c = parse_lockfile("LeagueClient:12345:54321:s3cr3t-TOKEN_x:https\n").unwrap();
        assert_eq!(c.port, 54321);
        assert_eq!(c.password, "s3cr3t-TOKEN_x");
        assert_eq!(c.protocol, "https");
        assert_eq!(c.base_url(), "https://127.0.0.1:54321");
        assert_eq!(c.ws_url(), "wss://127.0.0.1:54321/");
        // base64("riot:s3cr3t-TOKEN_x")
        assert_eq!(c.auth_header(), "Basic cmlvdDpzM2NyM3QtVE9LRU5feA==");
    }

    #[test]
    fn rejects_bad_lockfiles() {
        assert_eq!(parse_lockfile(""), Err(LockfileError::FieldCount(1)));
        assert_eq!(
            parse_lockfile("LeagueClient:1:notaport:pw:https"),
            Err(LockfileError::Port("notaport".into()))
        );
        assert_eq!(
            parse_lockfile("LeagueClient:1:99999:pw:https"),
            Err(LockfileError::Port("99999".into()))
        );
        assert_eq!(
            parse_lockfile("LeagueClient:1:2000::https"),
            Err(LockfileError::EmptyPassword)
        );
        assert_eq!(
            parse_lockfile("a:b:c"),
            Err(LockfileError::FieldCount(3))
        );
    }

    #[test]
    fn parses_ux_command_line() {
        let cmd = r#""C:/Riot Games/League of Legends/LeagueClientUx.exe" "--riotclient-auth-token=abc" "--riotclient-app-port=50000" "--remoting-auth-token=Tok-123_abc" "--app-port=61234" "--install-directory=D:\Games\Riot Games\League of Legends\" "--app-name=LeagueClient""#;
        let a = parse_ux_command_line(cmd);
        assert_eq!(a.port, Some(61234));
        assert_eq!(a.token.as_deref(), Some("Tok-123_abc"));
        assert_eq!(
            a.install_dir.as_deref(),
            Some(r"D:\Games\Riot Games\League of Legends")
        );
        let c = a.credentials().unwrap();
        assert_eq!(c.port, 61234);
        assert_eq!(c.protocol, "https");
    }

    #[test]
    fn ux_command_line_unquoted_and_missing() {
        let a = parse_ux_command_line("LeagueClientUx.exe --app-port=7000 --remoting-auth-token=t");
        assert_eq!(a.port, Some(7000));
        assert_eq!(a.token.as_deref(), Some("t"));
        assert_eq!(a.install_dir, None);
        assert_eq!(parse_ux_command_line("notepad.exe").credentials(), None);
    }
}
