//! Grok Build: its desktop app, which keeps the folders it had when it was called Cursor, and the
//! `grok` command. Both read the plugin in Claude Code's format.
//!
//! Both also load the plugins Claude Code has. `grok` keeps one plugin per name and takes its own
//! first, so it always gets a copy. The app would run Claude Code's copy and its own side by side, so
//! it gets one only when Claude Code has none for it.

use super::files::{SERVER, edit_file, grok_plugin, parse_toml, read_json, read_text, same_tree, walk, write_tree};
use super::places::{EXE, Places, fwd};
use super::{AUTHOR, InstallError, PLUGIN, Results, hook_command, info, warn};
use serde_json::Value;
use std::path::{Path, PathBuf};
use toml_edit::{Array, DocumentMut, Item, TableLike};

pub const APP: &str = "Grok Build";
pub const COMMAND: &str = "Grok Build command line";

/// The rule that lets `grok` call the plugin's tools without asking.
const RULE: &str = "mcp__xenolith";

/// The app makes this folder when it first runs, and loads what is in its `local` folder.
fn has_app(p: &Places) -> bool {
    p.cursor.join("plugins").is_dir()
}

/// The app makes the folder too: only the command, or its settings, say that `grok` is here.
fn has_command(p: &Places) -> bool {
    settings_file(p).is_file() || p.grok.join("bin").join(format!("grok{}", if p.windows.is_some() { ".exe" } else { EXE })).is_file()
}

fn settings_file(p: &Places) -> PathBuf {
    p.grok.join("config.toml")
}

fn app_copy(p: &Places) -> PathBuf {
    p.cursor.join("plugins").join("local").join(PLUGIN)
}

fn command_copy(p: &Places) -> PathBuf {
    p.grok.join("plugins").join(PLUGIN)
}

/// The ones set up here, by name.
pub fn found(p: &Places) -> Vec<&'static str> {
    [(APP, has_app(p)), (COMMAND, has_command(p))].into_iter().filter_map(|(name, here)| here.then_some(name)).collect()
}

fn json(file: &Path) -> Value {
    read_json(file).ok().flatten().unwrap_or(Value::Null)
}

fn is_xenolith(dir: &Path) -> bool {
    let manifest = json(&dir.join(".claude-plugin").join("plugin.json"));
    manifest["name"] == PLUGIN && manifest["author"]["name"] == AUTHOR
}

#[derive(PartialEq)]
enum Folder {
    Empty,
    Xenolith,
    /// A link, or a plugin of someone else's.
    Other,
}

fn folder(dir: &Path) -> Folder {
    match dir.symlink_metadata() {
        Err(_) => Folder::Empty,
        Ok(m) if m.is_symlink() => Folder::Other,
        Ok(_) if is_xenolith(dir) => Folder::Xenolith,
        Ok(_) if walk(dir).is_empty() => Folder::Empty,
        Ok(_) => Folder::Other,
    }
}

/// Whether the app loads Claude Code's Xenolith plugin: on for the whole user, in ~/.claude. The app
/// looks nowhere else, even when Claude Code keeps its settings in another folder.
fn borrows(p: &Places) -> bool {
    let dir = p.home.join(".claude");
    let on = json(&dir.join("settings.json"));
    let installed = json(&dir.join("plugins").join("installed_plugins.json"));
    installed["plugins"].as_object().into_iter().flatten().any(|(id, entries)| {
        let here = |e: &Value| e["scope"] == "user" && e["installPath"].as_str().is_some_and(|at| p.seen(at).is_dir());
        id.starts_with("xenolith@") && on["enabledPlugins"][id] == true && entries.as_array().is_some_and(|all| all.iter().any(here))
    })
}

/// Whether the person registered the server in the app's own MCP list.
fn app_entry(p: &Places) -> bool {
    !json(&p.cursor.join("mcp.json"))["mcpServers"][SERVER].is_null()
}

/// What `grok`'s config.toml says about Xenolith.
struct Settings {
    /// A server the person registered themselves.
    entry: bool,
    on: bool,
    /// Turned off by the person, by its name or its full ID (`user/<hash>/xenolith`).
    off: bool,
}

fn settings(p: &Places) -> Result<Settings, InstallError> {
    let text = read_text(&settings_file(p))?.unwrap_or_default();
    let t = parse_toml(text.trim_start_matches('\u{feff}')).map_err(|_| InstallError(format!("{} is not valid TOML. Fix it, then install again.", fwd(&settings_file(p)))))?;
    let listed = |key: &str| {
        let names = t.get("plugins").and_then(|v| v.get(key)).and_then(toml::Value::as_array);
        names.into_iter().flatten().filter_map(toml::Value::as_str).any(|n| n.rsplit('/').next() == Some(PLUGIN))
    };
    Ok(Settings { entry: t.get("mcp_servers").and_then(|m| m.get(SERVER)).is_some(), on: listed("enabled"), off: listed("disabled") })
}

/// A copy the person installed with `grok plugin install`, which names the folder after its source.
fn managed(p: &Places) -> bool {
    let all = std::fs::read_dir(p.grok.join("installed-plugins"));
    all.into_iter().flatten().flatten().any(|e| is_xenolith(&e.path()))
}

fn list<'a>(table: &'a mut dyn TableLike, key: &str) -> Option<&'a mut Array> {
    table.get_mut(key).and_then(Item::as_array_mut)
}

/// Puts `word` in a list of config.toml, or takes it out: the new text, or None for no change. What
/// else is there stays as it is written, with its comments.
fn listed(text: Option<&str>, table: &str, key: &str, word: &str, on: bool) -> Result<Option<String>, InstallError> {
    let bad = |why: &str| InstallError(format!("Grok's config.toml was left alone: {why}"));
    let mut doc: DocumentMut = text.unwrap_or_default().parse().map_err(|_| bad("it is not valid TOML"))?;
    if on {
        let t = doc.entry(table).or_insert_with(toml_edit::table).as_table_like_mut().ok_or_else(|| bad(&format!("{table} is not a table")))?;
        let words = t.entry(key).or_insert_with(|| toml_edit::value(Array::new())).as_array_mut().ok_or_else(|| bad(&format!("{table}.{key} is not a list")))?;
        if words.iter().any(|w| w.as_str() == Some(word)) {
            return Ok(None);
        }
        words.push(word);
        return Ok(Some(doc.to_string()));
    }
    let Some(t) = doc.get_mut(table).and_then(Item::as_table_like_mut) else { return Ok(None) };
    let Some(words) = list(t, key) else { return Ok(None) };
    let before = words.len();
    words.retain(|w| w.as_str() != Some(word));
    if words.len() == before {
        return Ok(None);
    }
    if words.is_empty() {
        t.remove(key);
        let noted = doc.get(table).and_then(Item::as_table).and_then(|t| t.decor().prefix()).and_then(|d| d.as_str()).is_some_and(|d| d.contains('#'));
        if !noted && doc.get(table).and_then(Item::as_table_like).is_some_and(TableLike::is_empty) {
            doc.remove(table);
        }
    }
    Ok(Some(doc.to_string()))
}

fn plugin(p: &Places) -> Result<Vec<(&'static str, String)>, InstallError> {
    grok_plugin(&hook_command(p), &p.server_entry())
}

/// Removes a copy of ours. Anything else there stays.
fn remove(dir: &Path) -> Result<bool, InstallError> {
    if folder(dir) != Folder::Xenolith {
        return Ok(false);
    }
    std::fs::remove_dir_all(dir).map_err(|e| InstallError(format!("cannot remove {}: {e}", fwd(dir))))?;
    info(&format!("removed {}", fwd(dir)));
    Ok(true)
}

fn connect_app(p: &Places) -> Result<(&'static str, String), InstallError> {
    let dir = app_copy(p);
    if folder(&dir) == Folder::Other {
        return Ok(("check", format!("{} is not Xenolith's own copy, so it was left alone", fwd(&dir))));
    }
    if app_entry(p) {
        remove(&dir)?;
        return Ok(("check", format!("kept the {SERVER} server you added in {}", fwd(&p.cursor.join("mcp.json")))));
    }
    if borrows(p) {
        remove(&dir)?;
        return Ok(("ok", "uses the Claude Code plugin".into()));
    }
    let new = write_tree(&dir, &plugin(p)?)?;
    Ok(("ok", format!("{} ({})", fwd(&dir), if new { "written" } else { "unchanged" })))
}

fn connect_command(p: &Places, created: &mut Vec<String>) -> Result<(&'static str, String), InstallError> {
    let (dir, file) = (command_copy(p), settings_file(p));
    let has = settings(p)?;
    if folder(&dir) == Folder::Other {
        return Ok(("check", format!("{} is not Xenolith's own copy, so it was left alone", fwd(&dir))));
    }
    if has.entry {
        if remove(&dir)? {
            edit_file(&file, |t| listed(t, "plugins", "enabled", PLUGIN, false))?;
        }
        return Ok(("check", format!("kept the {SERVER} server you added in {}", fwd(&file))));
    }
    if has.off {
        return Ok(("check", format!("its Xenolith plugin is turned off in {}", fwd(&file))));
    }
    if managed(p) {
        return Ok(("ok", "kept the plugin you installed with grok plugin install".into()));
    }
    let new = write_tree(&dir, &plugin(p)?)?;
    if !file.is_file() && !created.contains(&fwd(&file)) {
        created.push(fwd(&file));
    }
    edit_file(&file, |t| listed(t, "plugins", "enabled", PLUGIN, true))?;
    Ok(("ok", format!("{} ({})", fwd(&dir), if new { "written" } else { "unchanged" })))
}

/// Connects the app and the command, whichever is here. Runs after the Claude Code step, whose result
/// decides where the app's plugin comes from.
pub fn connect(p: &Places, created: &mut Vec<String>, res: &mut Results, problems: &mut Vec<String>) {
    for name in found(p) {
        match if name == APP { connect_app(p) } else { connect_command(p, created) } {
            Ok((status, detail)) => {
                info(&format!("{name}: {detail}"));
                res.note(name, status, detail);
            }
            Err(InstallError(e)) => {
                warn(&e);
                res.note(name, "FAILED", e.clone());
                problems.push(format!("{name}: {e}"));
            }
        }
    }
}

/// Lets `grok` call the tools without asking, or ends that. The app keeps its approvals itself.
pub fn approve(p: &Places, on: bool) {
    let file = settings_file(p);
    if !file.is_file() || (on && folder(&command_copy(p)) != Folder::Xenolith) {
        return;
    }
    match edit_file(&file, |t| listed(t, "permission", "allow", RULE, on)) {
        Ok(changed) if on => info(&format!("{}: permission.allow has {RULE} ({})", fwd(&file), if changed { "written" } else { "already set" })),
        Ok(true) => info(&format!("removed {RULE} from {}", fwd(&file))),
        Ok(false) => {}
        Err(InstallError(e)) => warn(&e),
    }
}

/// Takes Xenolith's copies and settings out of both.
pub fn disconnect(p: &Places, created: &[String]) {
    for dir in [app_copy(p), command_copy(p)] {
        if let Err(InstallError(e)) = remove(&dir) {
            warn(&e);
        }
    }
    let file = settings_file(p);
    if !file.is_file() {
        return;
    }
    approve(p, false);
    match edit_file(&file, |t| listed(t, "plugins", "enabled", PLUGIN, false)) {
        Ok(true) => info(&format!("removed {PLUGIN} from {}", fwd(&file))),
        Ok(false) => {}
        Err(InstallError(e)) => warn(&e),
    }
    if created.contains(&fwd(&file)) && read_text(&file).ok().flatten().is_some_and(|t| t.trim().is_empty()) {
        let _ = std::fs::remove_file(&file);
        info(&format!("deleted {} (the installer created it)", fwd(&file)));
    }
}

const OUTDATED: &str = "its Xenolith plugin is not this install's. Run `xenolith install` again";

fn current(p: &Places, dir: &Path) -> bool {
    plugin(p).is_ok_and(|files| same_tree(dir, &files))
}

fn check_app(p: &Places) -> Option<String> {
    let (own, borrowed, entry) = (folder(&app_copy(p)), borrows(p), app_entry(p));
    if usize::from(own != Folder::Empty) + usize::from(borrowed) + usize::from(entry) > 1 {
        return Some("it loads Xenolith more than once. Keep one of the Claude Code plugin, plugins/local/xenolith and the mcp.json entry in ~/.cursor".into());
    }
    match own {
        Folder::Empty if borrowed || entry => None,
        Folder::Empty => Some("it has no xenolith plugin".into()),
        Folder::Xenolith if !current(p, &app_copy(p)) => Some(OUTDATED.into()),
        _ => None,
    }
}

fn check_command(p: &Places) -> Option<String> {
    let has = match settings(p) {
        Ok(s) => s,
        Err(InstallError(e)) => return Some(e),
    };
    let own = folder(&command_copy(p));
    if has.off {
        return Some("its Xenolith plugin is turned off".into());
    }
    if has.entry {
        return (own != Folder::Empty).then(|| "it has the Xenolith plugin and a direct xenolith entry in config.toml. Keep one".into());
    }
    match own {
        Folder::Empty if managed(p) => None,
        Folder::Empty => Some("it has no xenolith plugin".into()),
        _ if !has.on => Some("its Xenolith plugin is not enabled in config.toml".into()),
        Folder::Xenolith if !current(p, &command_copy(p)) => Some(OUTDATED.into()),
        _ => None,
    }
}

/// Each one here, and what is wrong with its Xenolith.
pub fn check(p: &Places) -> Vec<(&'static str, Option<String>)> {
    found(p).into_iter().map(|name| (name, if name == APP { check_app(p) } else { check_command(p) })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_changes_by_one_word_and_goes_back() {
        let mine = "# my settings\n[cli]\nauto_update = true # keep\n\n[plugins]\n# the team's\nenabled = [\n  \"gdrive\", # files\n]\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let on = listed(Some(mine), "plugins", "enabled", "xenolith", true).unwrap().unwrap();
        for kept in ["# my settings", "auto_update = true # keep", "# the team's", "# files", "[mcp_servers.other]"] {
            assert!(on.contains(kept), "{kept}: {on}");
        }
        let words = |text: &str| text.parse::<toml::Table>().unwrap()["plugins"]["enabled"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(words(&on), ["gdrive", "xenolith"]);
        assert_eq!(listed(Some(&on), "plugins", "enabled", "xenolith", true).unwrap(), None, "idempotent");
        let back = listed(Some(&on), "plugins", "enabled", "xenolith", false).unwrap().unwrap();
        assert_eq!(words(&back), ["gdrive"]);
        assert!(back.contains("# files") && back.contains("# the team's"), "{back}");
    }

    #[test]
    fn what_was_added_to_a_file_without_it_leaves_no_trace() {
        for mine in ["", "[ui]\nyolo = false\n", "# a note\n\n[ui]\nyolo = false # no\n\n[mcp_servers.other]\ncommand = \"x\"\n"] {
            let on = listed(Some(mine), "plugins", "enabled", "xenolith", true).unwrap().unwrap();
            let both = listed(Some(&on), "permission", "allow", RULE, true).unwrap().unwrap();
            let less = listed(Some(&both), "permission", "allow", RULE, false).unwrap().unwrap();
            assert_eq!(listed(Some(&less), "plugins", "enabled", "xenolith", false).unwrap().unwrap(), mine);
        }
    }

    #[test]
    fn a_setting_of_another_kind_is_left_alone() {
        for odd in ["plugins = 1\n", "[plugins]\nenabled = true\n", "not = = toml\n"] {
            assert!(listed(Some(odd), "plugins", "enabled", "xenolith", true).is_err(), "{odd}");
        }
        assert_eq!(listed(Some("[plugins]\nenabled = true\n"), "plugins", "enabled", "xenolith", false).unwrap(), None);
        let inline = listed(Some("plugins = { enabled = [\"gdrive\"] }\n"), "plugins", "enabled", "xenolith", true).unwrap().unwrap();
        assert_eq!(inline, "plugins = { enabled = [\"gdrive\", \"xenolith\"] }\n");
    }
}
