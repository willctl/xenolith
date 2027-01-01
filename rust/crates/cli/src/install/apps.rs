//! Check registrations without running hook commands or changing trust decisions.

use super::files::{SERVER, parse_toml, plugin_version, read_json, read_text};
use super::places::Places;
use super::{CLAUDE_PLUGIN_ID, InstallError, hook_command};
use serde_json::Value;
use std::path::Path;

pub struct App {
    pub name: &'static str,
    pub problem: Option<String>,
}

fn json(file: &Path) -> Value {
    read_json(file).ok().flatten().unwrap_or(Value::Null)
}

fn settings(p: &Places) -> Result<toml::Table, InstallError> {
    parse_toml(read_text(&p.codex_config)?.as_deref().unwrap_or("").trim_start_matches('\u{feff}'))
}

fn ours(command: &str) -> bool {
    let cmd = command.to_ascii_lowercase();
    cmd.contains("xenolith") && cmd.contains(" hook")
}

fn commands(doc: &Value, event: &str) -> Vec<(usize, usize, String)> {
    let mut found = vec![];
    for (group, g) in doc["hooks"][event].as_array().into_iter().flatten().enumerate() {
        for (index, item) in g["hooks"].as_array().into_iter().flatten().enumerate() {
            if let Some(c) = item["command"].as_str().filter(|s| ours(s)) {
                found.push((group, index, c.to_owned()));
            }
        }
    }
    found
}

const EVENTS: [(&str, &str, &str); 2] = [("SessionStart", "session_start", ""), ("Stop", "stop", " stop")];

fn contains_hook(node: &toml::Value) -> bool {
    match node {
        toml::Value::Array(items) => items.iter().any(contains_hook),
        toml::Value::Table(fields) => fields.values().any(contains_hook),
        toml::Value::String(s) => ours(s),
        _ => false,
    }
}

fn direct_mode(p: &Places, config: &toml::Table) -> Result<bool, InstallError> {
    if config.get("mcp_servers").and_then(|m| m.get(SERVER)).is_some() {
        return Err(InstallError("Codex has a direct Xenolith MCP entry in config.toml. Keep one server before installing the plugin.".into()));
    }
    if let Some(t) = config.get("hooks").and_then(|h| h.as_table()) {
        for (event, groups) in t {
            if event != "state" && contains_hook(groups) {
                return Err(InstallError("Conflicting Xenolith hooks in Codex config.toml. Keep one hook source.".into()));
            }
        }
    }
    let user = read_json(&p.codex_hooks)?.unwrap_or_default();
    let mut count = 0;
    for (event, _, suffix) in EVENTS {
        let found = commands(&user, event);
        if found.len() > 1 {
            return Err(InstallError(format!("Duplicate Xenolith {event} hooks in Codex hooks.json.")));
        }
        if let Some((_, _, cmd)) = found.first() {
            if *cmd != format!("{}{suffix}", hook_command(p)) {
                return Err(InstallError(format!("Conflicting Xenolith {event} command in Codex hooks.json. Check the launcher before installing.")));
            }
            count += 1;
        }
    }
    if count == 1 {
        return Err(InstallError("Incomplete Xenolith hooks in Codex hooks.json. Keep both SessionStart and Stop together or use the native plugin alone.".into()));
    }
    Ok(count == 2)
}

const PUBLIC_ID: &str = "xenolith@xenolith";

pub fn personal_market(p: &Places) -> Result<Option<String>, InstallError> {
    let doc = read_json(&p.personal_market)?.unwrap_or_default();
    let mut entries = doc["plugins"].as_array().into_iter().flatten().filter(|v| v["name"] == SERVER);
    let Some(entry) = entries.next() else { return Ok(None) };
    let market = doc["name"].as_str().unwrap_or("personal");
    let source = &entry["source"];
    let valid_name = market.starts_with(|c: char| c.is_ascii_alphanumeric()) && market.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !valid_name || entries.next().is_some() || source["source"] != "local" || !source["path"].as_str().is_some_and(|s| p.home.join(s) == p.rendered) {
        return Err(InstallError("Conflicting Xenolith entry in the personal Codex marketplace. Check its name and plugin path.".into()));
    }
    Ok(Some(market.to_owned()))
}

fn claude_conflict(p: &Places, expected: &str) -> Result<(), InstallError> {
    let dir = p.claude_settings.parent().unwrap_or(&p.home);
    let settings = read_json(&p.claude_settings)?.unwrap_or_default();
    let markets = read_json(&dir.join("plugins/known_marketplaces.json"))?.unwrap_or_default();
    let local = &markets[super::CLAUDE_MARKET];
    if expected == CLAUDE_PLUGIN_ID && !local.is_null() && local["source"]["path"].as_str().or_else(|| local["installLocation"].as_str()).map(|s| p.seen(s)).as_ref() != Some(&p.market) {
        return Err(InstallError("Conflicting Claude Code marketplace. Check the source of xenolith-local.".into()));
    }
    let installed = read_json(&dir.join("plugins/installed_plugins.json"))?.unwrap_or_default();
    for (id, entries) in installed["plugins"].as_object().into_iter().flatten() {
        if id.starts_with("xenolith@") && (id != expected || entries.as_array().is_some_and(|a| a.len() > 1)) {
            return Err(InstallError("Claude Code already has another Xenolith plugin registration. Keep one marketplace and scope.".into()));
        }
    }
    if settings["enabledPlugins"].as_object().is_some_and(|entries| entries.iter().any(|(k, v)| k.starts_with("xenolith@") && k != expected && v != false)) {
        return Err(InstallError("Claude Code has another Xenolith plugin enabled. Keep one marketplace.".into()));
    }
    if settings["enabledPlugins"][expected] == false {
        return Err(InstallError("its Xenolith plugin is turned off".into()));
    }
    for event in ["SessionStart", "Stop", "PreToolUse"] {
        if !commands(&settings, event).is_empty() {
            return Err(InstallError(format!("Conflicting Xenolith {event} hook in Claude Code settings.json. The plugin supplies this hook.")));
        }
    }
    for path in [p.home.join(".claude.json"), dir.join(".claude.json")] {
        if read_json(&path)?.is_some_and(|j| !j["mcpServers"][SERVER].is_null()) {
            return Err(InstallError("Claude Code has a direct Xenolith MCP entry. Keep one server before installing the plugin.".into()));
        }
    }
    Ok(())
}

fn codex_conflict(p: &Places, config: &toml::Table, id: &str) -> Result<(), InstallError> {
    if id == CLAUDE_PLUGIN_ID
        && let Some(m) = config.get("marketplaces").and_then(|v| v.get(super::CLAUDE_MARKET))
        && (m.get("source_type").and_then(toml::Value::as_str) != Some("local") || m.get("source").and_then(toml::Value::as_str).map(|s| p.seen(s)).as_ref() != Some(&p.market))
    {
        return Err(InstallError("Conflicting Codex marketplace. Check the source of xenolith-local.".into()));
    }
    for (name, plugin) in config.get("plugins").and_then(|p| p.as_table()).into_iter().flatten() {
        if name.starts_with("xenolith@") {
            let enabled = plugin.get("enabled").and_then(toml::Value::as_bool);
            if name == id && enabled == Some(false) {
                return Err(InstallError("Codex has the Xenolith plugin disabled.".into()));
            }
            if name != id && enabled != Some(false) {
                return Err(InstallError("Codex already has another Xenolith plugin registration. Keep one marketplace.".into()));
            }
        }
    }
    Ok(())
}

pub fn preflight(p: &Places, id: &str) -> Result<bool, InstallError> {
    claude_conflict(p, CLAUDE_PLUGIN_ID)?;
    let config = settings(p)?;
    codex_conflict(p, &config, id)?;
    direct_mode(p, &config)
}

fn trust_recorded(config: &toml::Table, key: &str) -> bool {
    config
        .get("hooks")
        .and_then(|v| v.get("state"))
        .and_then(|v| v.get(key))
        .is_some_and(|entry| entry.get("enabled").and_then(toml::Value::as_bool) != Some(false) && entry.get("trusted_hash").and_then(toml::Value::as_str).is_some_and(|hash| !hash.is_empty()))
}

pub fn codex_has_approvals(p: &Places, id: &str, direct: bool) -> bool {
    let Ok(config) = settings(p) else { return false };
    let doc = json(&p.codex_hooks);
    EVENTS.iter().all(|(event, key, _)| {
        let prefix = if direct {
            let Some((group, item, _)) = commands(&doc, event).into_iter().next() else { return false };
            format!("{}:{key}:{group}:{item}", p.native(&p.codex_hooks))
        } else {
            format!("{id}:plugin.json#hooks[0]:{key}:0:0")
        };
        trust_recorded(&config, &prefix)
    })
}

fn expected_hook(p: &Places, public: bool) -> String {
    if public { "xenolith hook".to_owned() } else { hook_command(p) }
}

fn check_server(p: &Places, dir: &Path, public: bool) -> Option<String> {
    let servers = json(&dir.join(".mcp.json"));
    let entry = &servers["mcpServers"][SERVER];
    let want = if public { serde_json::json!({ "command": SERVER, "args": ["serve"] }) } else { p.server_entry() };
    (entry["command"] != want["command"] || entry["args"] != want["args"]).then(|| "its plugin uses a different Xenolith MCP launcher".into())
}

fn project_hooks() -> Value {
    serde_json::from_str(super::files::PROJECT_HOOKS).expect("project hooks")
}

fn claude_code(p: &Places, version: &str) -> Option<String> {
    let dir = p.claude_settings.parent()?;
    let installed = json(&dir.join("plugins/installed_plugins.json"));
    let public = !installed["plugins"][PUBLIC_ID].is_null();
    const PROJECTS_ID: &str = "xenolith@xenolith-projects";
    let id = if public {
        PUBLIC_ID
    } else if !installed["plugins"][PROJECTS_ID].is_null() {
        PROJECTS_ID
    } else {
        CLAUDE_PLUGIN_ID
    };
    if let Err(e) = claude_conflict(p, id) {
        return Some(e.0);
    }
    if json(&p.claude_settings)["disableAllHooks"] == true {
        return Some("Claude Code hooks are disabled.".into());
    }
    let Some(at) = installed["plugins"][id][0]["installPath"].as_str() else { return Some(format!("it has no {id} plugin")) };
    let at = &p.seen(at);
    if id == PROJECTS_ID {
        let expected = project_hooks();
        let server: Value = serde_json::from_str(include_str!("../../../../../integrations/claude-projects/plugin/.mcp.json")).expect("project server");
        return (json(&at.join("hooks/hooks.json")) != expected || json(&at.join(".mcp.json")) != server).then(|| "Check the Claude Code project plugin hooks and MCP launcher.".into());
    }
    if json(&at.join(".claude-plugin/plugin.json"))["version"] != version {
        return Some(format!("its plugin version does not match {version}"));
    }
    let hooks = json(&at.join("hooks/hooks.json"));
    if p.mcp_hooks && !public {
        return if hooks == project_hooks() { check_server(p, at, public) } else { Some("its plugin doesn't have this pairing's access check".into()) };
    }
    for (ev, suffix) in [("SessionStart", ""), ("Stop", " stop"), ("PreToolUse", " role")] {
        if commands(&hooks, ev) != [(0, 0, format!("{}{suffix}", expected_hook(p, public)))] {
            return Some(format!("missing, duplicate or conflicting Claude Code {ev} hook"));
        }
    }
    check_server(p, at, public)
}

fn codex(p: &Places, version: &str) -> Option<String> {
    let config = match settings(p) {
        Ok(c) => c,
        Err(_) => return Some("cannot read Codex config.toml".into()),
    };
    let personal = match personal_market(p) {
        Ok(name) => name,
        Err(e) => return Some(e.0),
    };
    let public = config.get("plugins").and_then(|p| p.get(PUBLIC_ID)).and_then(|v| v.get("enabled")).and_then(toml::Value::as_bool) == Some(true) && personal.is_none();
    let market = if public { SERVER } else { personal.as_deref().unwrap_or(super::CLAUDE_MARKET) };
    let id = format!("xenolith@{market}");
    if let Err(e) = codex_conflict(p, &config, &id) {
        return Some(e.0);
    }
    let direct = match direct_mode(p, &config) {
        Ok(m) => m,
        Err(e) => return Some(e.0),
    };
    let cache = p.codex_config.parent()?.join("plugins/cache").join(market).join(SERVER);
    let dir = cache.join(version);
    if json(&dir.join(".codex-plugin/plugin.json"))["version"] != version {
        let found = std::fs::read_dir(cache).into_iter().flatten().flatten().filter(|d| d.path().is_dir()).map(|d| d.file_name().to_string_lossy().into_owned()).max();
        return Some(found.map_or_else(|| "it has no xenolith plugin".into(), |v| format!("its plugin is at {v}, not {version}")));
    }
    let manifest = json(&dir.join(".codex-plugin/plugin.json"));
    let fallback = json(&dir.join("hooks/hooks.json"));
    let hooks = manifest.get("hooks").unwrap_or(&fallback);
    for (event, _, suffix) in EVENTS {
        let found = commands(hooks, event);
        if direct && !found.is_empty() {
            return Some(format!("Duplicate Xenolith {event} in Codex plugin and hooks.json."));
        }
        if !direct && found != [(0, 0, format!("{}{suffix}", expected_hook(p, public)))] {
            return Some(format!("missing, duplicate or conflicting Codex {event} hook"));
        }
    }
    if !codex_has_approvals(p, &id, direct) {
        return Some("Review and approve both Xenolith hooks with /hooks in Codex.".into());
    }
    check_server(p, &dir, public)
}

fn desktop(p: &Places, config: &Path) -> Option<String> {
    let entry = json(config)["mcpServers"][SERVER].clone();
    match entry["command"].as_str() {
        None => Some("its config has no xenolith entry (it may have removed it: \"Allow user-added MCP servers\")".into()),
        Some(c) if !p.is_server_entry(&entry) => Some(format!("its xenolith entry starts another program ({c})")),
        Some(_) => None,
    }
}

/// The apps set up on this computer. Empty when Xenolith isn't installed in its usual place.
pub fn check(p: &Places) -> Vec<App> {
    let version = &plugin_version();
    let mut out = vec![];
    if !p.agent.is_file() && !p.codex_config.is_file() && !p.claude_settings.is_file() {
        return out;
    }
    if p.claude_settings.parent().is_some_and(Path::is_dir) {
        out.push(App { name: "Claude Code", problem: claude_code(p, version) });
    }
    if p.codex_config.parent().is_some_and(Path::is_dir) {
        out.push(App { name: "Codex and ChatGPT", problem: codex(p, version) });
    }
    out.extend(p.claude_desktop_configs().iter().map(|c| App { name: "Claude desktop", problem: desktop(p, c) }));
    out.extend(super::grok::check(p).into_iter().map(|(name, problem)| App { name, problem }));
    out
}
