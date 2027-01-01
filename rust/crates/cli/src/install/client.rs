//! `xenolith install --client <https-url>`: a computer that uses the library another one hosts. It gets
//! the `xenolith` program, a pairing and the apps' plugins. It has no library, service or tray.
//!
//! In WSL, --windows-apps connects the Windows apps too. They start the client in WSL through wsl.exe,
//! so nothing of Xenolith runs on Windows. An install remembers both, so `xenolith update` and a plain
//! `xenolith install` keep them.

use super::places::Places;
use super::{InstallError, Opts, Ready, Results, apps, created_list, disconnect_apps, grok, info, load_state, replace_file, step, sys, to_json, warn, with_env, write_lf};
use crate::remote::{self, APPS, MAIN};
use serde_json::{Value, json};
use std::path::Path;
use xenolith_core::paths::AppPaths;

pub const MODE: &str = "client";

const CLAUDE_DESKTOP: &str = "Claude desktop";
/// Apps that can't show who is calling: an automatic project pairing is not for them.
const NEED_PAIRING: [&str; 3] = [CLAUDE_DESKTOP, grok::APP, grok::COMMAND];

/// The server this computer is a client of.
pub fn server() -> Option<String> {
    let state: Value = serde_json::from_str(&std::fs::read_to_string(AppPaths::current().install_state()).ok()?).ok()?;
    (state["mode"] == MODE).then(|| state["client"].as_str().unwrap_or_default().to_owned())
}

/// The Windows apps' places, from WSL.
pub fn windows_places(o: &Opts, p: &Places, state: &Value) -> Result<Places, InstallError> {
    let _ = (o, p, state);
    #[cfg(target_os = "linux")]
    {
        let w = match &o.sandbox {
            Some(s) => super::wsl::sandbox(s, &p.agent),
            None => super::wsl::discover(&p.agent)?,
        };
        Ok(Places::for_windows(w, &p.agent))
    }
    #[cfg(not(target_os = "linux"))]
    Err(InstallError("--windows-apps is for a client inside WSL.".into()))
}

fn day(ms: i64) -> String {
    xenolith_core::text::local_date(&xenolith_core::text::from_ms(ms))
}

pub fn install(o: &Opts, mut p: Places, child_env: &[(String, String)], mut state: Value) -> Result<(), InstallError> {
    let dir = p.app.config_dir.clone();
    let saved = remote::pairing(&dir, MAIN);
    let url = match &o.client {
        Some(u) => remote::endpoint(u).ok_or_else(|| InstallError("--client needs the server's address, for example https://memory.example:8443".into()))?,
        None => state["client"].as_str().map(String::from).ok_or_else(|| InstallError("Name the server: xenolith install --client <https-url>".into()))?,
    };
    if p.config.is_file() {
        return Err(InstallError(format!("This computer has a Xenolith library of its own ({}). A client uses the server's library instead. Nothing was changed.", p.config.display())));
    }
    let windows = o.windows_apps.unwrap_or(state["windows"].is_object());
    let mut win = if windows { Some(windows_places(o, &p, &state)?) } else { None };
    let mut created = created_list(&state);
    let mut res = Results(vec![]);
    let mut problems = vec![];
    // Every app's settings are checked before anything is changed.
    let mut ready = Ready::new(&p)?;
    let mut win_ready = win.as_ref().map(Ready::new).transpose()?;

    step("1", "The server");
    if o.pair || saved.is_none_or(|s| s.url != url) {
        remote::pair(&dir, &url, MAIN)
            .ok_or_else(|| InstallError(format!("this computer could not be paired with {url}. Check the address and use a new app code (it works once, for five minutes)")))?;
    }
    let paired = remote::pairing(&dir, MAIN).ok_or_else(|| InstallError(format!("cannot read the pairing in {}", dir.display())))?;
    match remote::probe(&dir, MAIN) {
        Ok(version) => {
            info(&format!("{url} answers: Xenolith {version}{}", paired.expires.map(|at| format!(", access until {}", day(at))).unwrap_or_default()));
            if version != xenolith_core::VERSION {
                info(&format!("this client is {}; run `xenolith update` on the older one", xenolith_core::VERSION));
            }
            res.note("Server", "ok", format!("{url} ({version})"));
        }
        Err(e) => {
            warn(&e);
            res.note("Server", "FAILED", e.clone());
            problems.push(format!("{url}: {e}"));
        }
    }

    step("2", "Program");
    let from = o.from.clone().or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf))).unwrap_or_default();
    let source = from.join(p.agent.file_name().unwrap_or_default());
    info(&format!("{}: {}", p.agent.display(), replace_file(&source, &p.agent)?));

    let app_pairing = remote::pairing(&dir, APPS).is_some();
    let desktop = !paired.projects || app_pairing;
    state["codexPluginId"] = json!(ready.codex_id);
    p.mcp_hooks = paired.projects;
    ready.desktop = desktop;
    ready.connect(&p, o, 3, &mut state, &mut created, &mut res, &mut problems)?;
    let mut last = 8;
    if let (Some(w), Some(r)) = (&mut win, &mut win_ready) {
        println!("\n  Windows apps, which start the client in WSL");
        (w.mcp_hooks, r.desktop) = (paired.projects, desktop);
        let mut own = if state["windows"].is_object() { state["windows"].clone() } else { json!({}) };
        let mut found = Results(vec![]);
        r.connect(w, o, 8, &mut own, &mut created, &mut found, &mut problems)?;
        res.0.extend(found.0.into_iter().map(|(area, status, detail)| (format!("Windows: {area}"), status, detail)));
        state["windows"] = own;
        last = 13;
    } else if state["windows"].is_object() {
        disconnect_apps(&windows_places(o, &p, &state)?, o, &state["windows"], &created)?;
        state["windows"] = Value::Null;
    }
    if !desktop {
        let here = |name: &str, p: &Places| if name == CLAUDE_DESKTOP { !p.claude_desktop_configs().is_empty() } else { grok::found(p).contains(&name) };
        for name in NEED_PAIRING.into_iter().filter(|name| [Some(&p), win.as_ref()].into_iter().flatten().any(|p| here(name, p))) {
            res.note(name, "manual", format!("needs a pairing of its own: xenolith remote connect {url} --app, then xenolith install"));
        }
    }

    step(&last.to_string(), "Self-test");
    let hook = with_env(child_env, || sys::check_hook(&p.agent, &["hook"], &[]));
    if !hook.ok || serde_json::from_str::<Value>(&hook.stdout).ok().is_none_or(|v| v["hookSpecificOutput"]["additionalContext"].as_str().is_none_or(str::is_empty)) {
        return Err(InstallError(format!("the session hook failed: exit {:?}\n{}", hook.code, hook.stderr)));
    }
    info("session hook OK");
    #[cfg(target_os = "linux")]
    if let Some(w) = win.as_ref().and_then(|w| w.windows.as_ref()).filter(|_| o.sandbox.is_none()) {
        super::wsl::check(w)?;
        info(&format!("Windows starts it: {}", w.launch.join(" ")));
    }

    if let Err(InstallError(why)) = super::launcher::change(&p, &mut state, true, o.sandbox.is_some()) {
        warn(&why);
    }
    state["mode"] = json!(MODE);
    state["client"] = json!(url);
    state["version"] = json!(xenolith_core::VERSION);
    state["uninstalledAt"] = Value::Null;
    state["installedAt"] = json!(xenolith_core::text::local_iso(&xenolith_core::text::now()));
    state["created"] = json!(created);
    write_lf(&p.state, &to_json(&state))?;

    println!("\nClient installed{}", if problems.is_empty() { "." } else { ", with problems." });
    for (area, status, detail) in &res.0 {
        println!("  {status:<6} {area}: {}", detail.chars().take(160).collect::<String>());
    }
    println!("\n  Restart the apps to load it. `xenolith doctor` checks the connection, and `xenolith update` updates this client.");
    #[cfg(target_os = "linux")]
    if win.is_none() && o.sandbox.is_none() && std::env::var_os("WSL_DISTRO_NAME").is_some() {
        println!("  To connect the Claude, Codex and ChatGPT apps on Windows too, run: xenolith install --windows-apps");
    }
    if problems.is_empty() { Ok(()) } else { Err(InstallError(format!("the client is installed, but:\n- {}", problems.join("\n- ")))) }
}

/// `xenolith doctor` on a client: the server, the pairings and each app. Exit 1 when one has a problem.
/// `sandbox`: the tests' fake home, for the Windows apps in it.
pub fn doctor(url: &str, json_out: bool, sandbox: Option<std::path::PathBuf>) -> ! {
    let dir = AppPaths::current().config_dir;
    let mut p = Places::new(&xenolith_core::paths::process_env());
    let state = load_state(&p);
    let main = remote::pairing(&dir, MAIN);
    let app = remote::pairing(&dir, APPS);
    let server = remote::probe(&dir, MAIN);
    p.mcp_hooks = main.as_ref().is_some_and(|m| m.projects);
    let needs_pairing = p.mcp_hooks && app.is_none();
    let explain = |a: &mut apps::App| {
        if needs_pairing && NEED_PAIRING.contains(&a.name) {
            a.problem = Some(format!("not connected. It needs a pairing of its own: xenolith remote connect {url} --app, then xenolith install"));
        }
    };
    let mut found: Vec<(String, Option<String>)> = vec![];
    for mut a in apps::check(&p) {
        explain(&mut a);
        found.push((a.name.into(), a.problem));
    }
    if state["windows"].is_object() {
        match windows_places(&Opts { sandbox, ..Opts::default() }, &p, &state) {
            Ok(mut w) => {
                w.mcp_hooks = p.mcp_hooks;
                for mut a in apps::check(&w) {
                    explain(&mut a);
                    found.push((format!("Windows: {}", a.name), a.problem));
                }
            }
            Err(InstallError(e)) => found.push(("Windows apps".into(), Some(e))),
        }
    }
    let ends: Vec<(&str, Option<i64>)> = [("Claude Code and Codex", &main), ("other apps", &app)].into_iter().filter_map(|(n, x)| x.as_ref().map(|x| (n, x.expires))).collect();
    let ok = server.is_ok() && found.iter().all(|(_, problem)| problem.is_none());
    if json_out {
        println!(
            "{}",
            json!({ "ok": ok, "mode": MODE, "server": url, "version": xenolith_core::VERSION, "serverVersion": server.as_ref().ok(), "problem": server.as_ref().err(),
                "access": ends.iter().map(|(n, at)| json!({ "for": n, "until": at.map(day) })).collect::<Vec<_>>(),
                "apps": found.iter().map(|(n, problem)| json!({ "name": n, "problem": problem })).collect::<Vec<_>>() })
        );
        std::process::exit(i32::from(!ok))
    }
    match &server {
        Ok(v) => println!("  server: {url} answers (Xenolith {v}; this client is {})", xenolith_core::VERSION),
        Err(e) => println!("! server: {url}: {e}"),
    }
    for (name, at) in ends {
        println!("  access for {name}: {}", at.map_or_else(|| "see `xenolith access` on the server for its end".into(), |at| format!("until {}", day(at))));
    }
    for (name, problem) in &found {
        match problem {
            None => println!("  {name}: configured"),
            Some(why) => println!("! {name}: {why}"),
        }
    }
    std::process::exit(i32::from(!ok))
}
