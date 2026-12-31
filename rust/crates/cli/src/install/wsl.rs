//! Windows as WSL sees it: the profile, the apps' commands, and how Windows starts a program here.

use super::InstallError;
use super::places::Windows;
use super::sys::{CLAUDE_DESKTOP, run_in};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn text(cmd: &Path, args: &[&str], dir: Option<&Path>) -> Result<String, InstallError> {
    let r = run_in(cmd, args, dir, &[], Duration::from_secs(30));
    if r.ok { Ok(r.stdout.trim().to_owned()) } else { Err(InstallError(format!("{} failed: {}", cmd.display(), r.last_line()))) }
}

fn here(path: &str) -> Result<PathBuf, InstallError> {
    text(Path::new("wslpath"), &["-u", path], None).map(PathBuf::from)
}

fn system() -> Result<PathBuf, InstallError> {
    let dir = here(r"C:\Windows\System32")?;
    if dir.is_dir() { Ok(dir) } else { Err(InstallError("Windows' drive C: isn't mounted in this distribution.".into())) }
}

pub fn discover(agent: &Path) -> Result<Windows, InstallError> {
    let distro = std::env::var("WSL_DISTRO_NAME").map_err(|_| InstallError("--windows-apps is for a client inside WSL.".into()))?;
    let system = system()?;
    let script = format!(
        r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
$find = {{ param($n) Get-Command "$n.exe" -All -CommandType Application -ErrorAction SilentlyContinue | Where-Object {{ $_.Source -notmatch '\\WindowsApps\\' }} | Select-Object -First 1 -ExpandProperty Source }}
$local = [Environment]::GetFolderPath('LocalApplicationData')
@{{ profile = [Environment]::GetFolderPath('UserProfile'); local = $local; claude = (& $find claude); codex = (& $find codex)
  desktop = {CLAUDE_DESKTOP}; own = (Test-Path (Join-Path $local 'Xenolith\runtime\xenolith.exe')) }} | ConvertTo-Json -Compress"#
    );
    let out = text(&system.join("WindowsPowerShell/v1.0/powershell.exe"), &["-NoProfile", "-NonInteractive", "-Command", &script], Some(&system))
        .map_err(|InstallError(e)| InstallError(format!("Windows could not be asked about its apps: {e}")))?;
    let v: Value = serde_json::from_str(&out).map_err(|e| InstallError(format!("Windows gave no answer about its apps: {e}")))?;
    if v["own"] == true {
        return Err(InstallError("Windows has a Xenolith of its own, which its apps use. Uninstall that one first, or leave out --windows-apps.".into()));
    }
    let field = |k: &str| v[k].as_str().filter(|s| !s.is_empty());
    let profile = field("profile").ok_or_else(|| InstallError("Windows did not name your profile folder.".into()))?.to_owned();
    let at = here(&profile)?;
    let local = here(field("local").unwrap_or_default())?;
    if !local.starts_with(&at) {
        return Err(InstallError("Windows keeps your AppData outside your profile, which --windows-apps does not support.".into()));
    }
    let program = |k: &str| field(k).map(here).transpose();
    // Windows starts a distribution as its default user, who may be someone else.
    let user = text(Path::new("id"), &["-un"], None)?;
    let default = text(&system.join("wsl.exe"), &["-d", &distro, "--exec", "id", "-un"], Some(&system))?;
    let mut launch = vec!["wsl.exe".to_owned(), "-d".into(), distro];
    if default != user {
        launch.extend(["-u".into(), user]);
    }
    launch.extend(["--exec".into(), agent.to_string_lossy().into_owned()]);
    // The hook command is one line that cmd, PowerShell and bash must all read the same way.
    if let Some(word) = launch.iter().find(|w| !w.chars().all(|c| c.is_ascii_alphanumeric() || "_./+-".contains(c))) {
        return Err(InstallError(format!("Windows can't start {word:?} from a hook. Use a distribution and a home folder named without spaces or symbols.")));
    }
    Ok(Windows { profile: (profile, at), local, claude: program("claude")?, codex: program("codex")?, desktop_running: v["desktop"].as_u64().unwrap_or(0) > 0, launch })
}

/// Starts the installed client the way the Windows apps will.
pub fn check(w: &Windows) -> Result<(), InstallError> {
    let system = system()?;
    let mut args: Vec<&str> = w.launch[1..].iter().map(String::as_str).collect();
    args.push("--version");
    let said = text(&system.join(&w.launch[0]), &args, Some(&system))?;
    if said == xenolith_core::VERSION { Ok(()) } else { Err(InstallError(format!("Windows starts another version of the client: {said}"))) }
}

/// A test's fake Windows profile.
pub fn sandbox(dir: &Path, agent: &Path) -> Windows {
    let at = dir.join("windows");
    Windows {
        profile: (r"C:\Users\test".into(), at.clone()),
        local: at.join("AppData").join("Local"),
        claude: None,
        codex: None,
        desktop_running: false,
        launch: ["wsl.exe", "-d", "Test", "--exec"].map(String::from).into_iter().chain([agent.to_string_lossy().into_owned()]).collect(),
    }
}
