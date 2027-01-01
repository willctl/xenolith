//! Where the installer puts things: Xenolith's own standard folders (xenolith_core::paths) and the
//! apps' configuration files it edits. Computed from an environment map, so a sandboxed run (tests)
//! uses a fake home without touching the real one.

use std::path::{Path, PathBuf};
use xenolith_core::paths::{AppPaths, Env};

pub const EXE: &str = if cfg!(windows) { ".exe" } else { "" };

/// Windows' folders and apps, seen from WSL.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Windows {
    /// The profile folder as Windows names it, and where WSL has it.
    pub profile: (String, PathBuf),
    pub local: PathBuf,
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    pub desktop_running: bool,
    /// What starts the client in WSL from Windows: `wsl.exe -d <distribution> --exec <xenolith>`.
    pub launch: Vec<String>,
}

pub struct Places {
    pub windows: Option<Windows>,
    /// The Claude Code plugin checks callers over its own MCP connection (an automatic project pairing).
    pub mcp_hooks: bool,
    os: &'static str,
    pub home: PathBuf,
    pub app: AppPaths,
    pub config: PathBuf,
    pub state: PathBuf,
    pub runtime: PathBuf,
    /// `xenolith`: the stdio server, the hook and the commands.
    pub agent: PathBuf,
    /// `xenolith-service`: the HTTP service, the curator and the Windows service.
    pub service: PathBuf,
    pub tray_dir: PathBuf,
    /// On macOS inside `Xenolith.app`, which gives it a name and an icon.
    pub tray_exe: PathBuf,
    pub tray_ini: PathBuf,
    pub icons: PathBuf,
    pub webview: PathBuf,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub task_xml: PathBuf,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub service_ini: PathBuf,
    pub market: PathBuf,
    pub rendered: PathBuf,
    pub paste: PathBuf,
    pub curator_codex_home: PathBuf,
    pub default_wiki: PathBuf,
    pub personal_market: PathBuf,
    pub codex_config: PathBuf,
    pub codex_agents: PathBuf,
    /// Existing user hooks retain their positions and approvals.
    pub codex_hooks: PathBuf,
    pub claude_md: PathBuf,
    pub claude_settings: PathBuf,
    /// The folder of Grok Build's app, which has kept its name from when the app was called Cursor.
    pub cursor: PathBuf,
    /// The folder of the `grok` command.
    pub grok: PathBuf,
    /// What earlier versions installed and this one replaces (removed when found).
    pub legacy_tray_exe: PathBuf,
    pub legacy_tray_ini: PathBuf,
    pub legacy_ui_profile: PathBuf,
    env: Env,
}

impl Places {
    pub fn new(env: &Env) -> Places {
        // The installer always installs to the standard folders, whatever XENOLITH_* overrides the
        // calling shell has (those are for the programs and the tests).
        let env: Env = env.iter().filter(|(k, _)| !k.starts_with("XENOLITH_")).map(|(k, v)| (k.clone(), v.clone())).collect();
        let home = xenolith_core::paths::home_dir(&env);
        Places::at(env, std::env::consts::OS, home)
    }

    /// The places of the Windows apps, for a client in WSL that connects them. Everything the
    /// installer writes for them is under the Windows profile. The program stays in WSL.
    #[cfg(target_os = "linux")]
    pub fn for_windows(w: Windows, agent: &Path) -> Places {
        let env = Env::from([("LOCALAPPDATA".to_string(), w.local.to_string_lossy().into_owned())]);
        Places { agent: agent.to_path_buf(), ..Places::at(env, "windows", w.profile.1.clone()) }.with(w)
    }

    #[cfg(target_os = "linux")]
    fn with(mut self, w: Windows) -> Places {
        self.windows = Some(w);
        self
    }

    fn at(env: Env, os: &'static str, home: PathBuf) -> Places {
        let app = AppPaths::for_platform(&env, os, &home);
        let data = app.data_dir.clone();
        let runtime = app.runtime_dir();
        let tray_dir = data.join("tray");
        let service_dir = data.join("service");
        let market = data.join("marketplace");
        let codex_home = env.get("CODEX_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".codex"));
        let claude_dir = env.get("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".claude"));
        let grok = env.get("GROK_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".grok"));
        Places {
            windows: None,
            mcp_hooks: false,
            os,
            config: app.config_file(),
            state: app.install_state(),
            agent: runtime.join(format!("xenolith{EXE}")),
            service: runtime.join(format!("xenolith-service{EXE}")),
            runtime,
            tray_exe: if cfg!(target_os = "macos") { tray_dir.join(super::posix_app::EXE) } else { tray_dir.join(format!("xenolith-tray{EXE}")) },
            tray_ini: tray_dir.join("xenolith-tray.ini"),
            icons: tray_dir.join("icons"),
            webview: tray_dir.join("webview"),
            task_xml: tray_dir.join("XenolithTray.task.xml"),
            // Windows: the C# tray's. macOS: the program on its own, before it was in an app.
            legacy_tray_exe: tray_dir.join(if cfg!(target_os = "macos") { "xenolith-tray" } else { "XenolithTray.exe" }),
            legacy_tray_ini: tray_dir.join("XenolithTray.ini"),
            tray_dir,
            service_ini: service_dir.join("XenolithService.ini"),
            rendered: market.join("plugins").join("xenolith"),
            market,
            paste: data.join("paste-into-app-settings.md"),
            curator_codex_home: app.curator_codex_home(),
            default_wiki: home.join("Xenolith"),
            personal_market: home.join(".agents").join("plugins").join("marketplace.json"),
            codex_config: codex_home.join("config.toml"),
            codex_agents: codex_home.join("AGENTS.md"),
            codex_hooks: codex_home.join("hooks.json"),
            claude_md: claude_dir.join("CLAUDE.md"),
            claude_settings: claude_dir.join("settings.json"),
            cursor: home.join(".cursor"),
            grok,
            legacy_ui_profile: app.cache_dir.join("ui-profile"),
            home,
            app,
            env,
        }
    }

    pub fn var(&self, k: &str) -> Option<&str> {
        self.env.get(k).map(String::as_str).filter(|v| !v.is_empty())
    }

    /// What an app starts, before its arguments: the program, or for the Windows apps of a client in
    /// WSL, `wsl.exe` and the program there.
    pub fn launch(&self) -> Vec<String> {
        self.windows.as_ref().map_or_else(|| vec![fwd(&self.agent)], |w| w.launch.clone())
    }

    /// The MCP server entry the apps get.
    pub fn server_entry(&self) -> serde_json::Value {
        let mut words = self.launch();
        words.push("serve".into());
        serde_json::json!({ "command": words[0], "args": words[1..] })
    }

    /// Whether an app's server entry is the one it would get here. Windows' own path to wsl.exe is
    /// the same program.
    pub fn is_server_entry(&self, entry: &serde_json::Value) -> bool {
        let want = self.server_entry();
        let command = entry["command"].as_str().unwrap_or_default();
        let same = want["command"] == command || (self.windows.is_some() && command.replace('/', "\\").to_lowercase().ends_with(r"\system32\wsl.exe"));
        same && entry["args"] == want["args"]
    }

    /// A path as the apps know it.
    pub fn native(&self, file: &Path) -> String {
        match self.windows.as_ref().map(|w| (&w.profile, file.strip_prefix(&w.profile.1))) {
            Some(((root, _), Ok(rel))) => format!("{root}\\{}", rel.to_string_lossy().replace('/', "\\")),
            _ => file.to_string_lossy().into_owned(),
        }
    }

    /// Where a path an app named is for this program.
    pub fn seen(&self, path: &str) -> PathBuf {
        if let Some(w) = &self.windows {
            let (root, at) = &w.profile;
            let path = path.replace('/', "\\");
            if path.get(..root.len()).is_some_and(|head| head.eq_ignore_ascii_case(root)) && path[root.len()..].starts_with('\\') {
                return path[root.len() + 1..].split('\\').fold(at.clone(), |p, part| p.join(part));
            }
        }
        PathBuf::from(path)
    }

    /// claude_desktop_config.json files Claude desktop reads. Windows: %LOCALAPPDATA%\Claude-Data, or
    /// in earlier versions the MSIX LocalCache copy (what Store installs read), else %APPDATA%\Claude.
    /// Only folders that exist (the app is installed).
    pub fn claude_desktop_configs(&self) -> Vec<PathBuf> {
        let mut found = vec![];
        if self.os == "windows" {
            let local = self.var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| self.home.join("AppData").join("Local"));
            for (packages, inside) in [("Claude-Data", ""), ("Packages", "LocalCache/Roaming/Claude")] {
                let mut dirs: Vec<PathBuf> = std::fs::read_dir(local.join(packages))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with("claude_"))
                    .map(|e| inside.split('/').filter(|s| !s.is_empty()).fold(e.path(), |p, s| p.join(s)))
                    .filter(|d| d.is_dir())
                    .collect();
                dirs.sort();
                if found.is_empty() {
                    found.extend(dirs.into_iter().map(|d| d.join("claude_desktop_config.json")));
                }
            }
            let appdata = self.var("APPDATA").map(PathBuf::from).unwrap_or_else(|| self.home.join("AppData").join("Roaming")).join("Claude");
            if found.is_empty() && appdata.is_dir() {
                found.push(appdata.join("claude_desktop_config.json"));
            }
        } else {
            let dir = if self.os == "macos" { self.home.join("Library").join("Application Support").join("Claude") } else { self.home.join(".config").join("Claude") };
            if dir.is_dir() {
                found.push(dir.join("claude_desktop_config.json"));
            }
        }
        found
    }
}

/// Forward slashes, as the JSON and Markdown the installer writes have always shown paths.
pub fn fwd(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}
