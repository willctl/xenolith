//! Curator preferences and controls.
use super::{json_reply, param};
use crate::http::{App, Entry, Reply, read_body};
use crate::httpd::Request;
use crate::mcp::State;
use serde_json::{Value, json};
use std::path::Path;
use xenolith_core::{audit, held, inbox, paths::AppPaths, text::local_iso, wiki};

/// The cleanup schedule for the window, with config.json's per-computer off switch.
fn cleanup_status(st: &State, wiki_dir: &Path) -> Value {
    xenolith_core::lint::schedule_status(wiki_dir, xenolith_core::curator::cleanups_off(&st.config))
}

pub(super) fn guidance(app: &App, req: &Request, by: &'static str) -> Reply {
    let body = req.body().ok().and_then(|b| serde_json::from_slice::<Value>(b).ok()).unwrap_or_default();
    let (Some(id), Some(enable)) = (body["id"].as_str(), body["enable"].as_bool()) else { return json_reply(400, &json!({"error":"Choose a rule and setting."})) };
    let paths = AppPaths::current();
    match xenolith_core::reflection::choose(&paths, id, enable, &app.owner_readers) {
        Ok(()) => {
            audit::best_effort(&paths, "guidance", by, vec![("rule", json!(id)), ("enabled", json!(enable))]);
            json_reply(200, &json!({"ok":true}))
        }
        Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => json_reply(400, &json!({"error":"Unknown guidance."})),
        Err(_) => json_reply(500, &json!({"error":"Could not save curator guidance."})),
    }
}

pub(super) fn curator(wiki_dir: &Path, req: &Request, entry: &mut Entry) -> Reply {
    let body: Option<Value> = read_body(req).ok().and_then(|b| serde_json::from_str(&b).ok());
    if body.as_ref().is_some_and(|b| b["retry"] == true) {
        return match inbox::retry_notes(wiki_dir, true) {
            Ok(n) => {
                entry.result = Some(format!("{n} failed note(s) queued again"));
                json_reply(200, &json!({ "retried": n }))
            }
            Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
        };
    }
    let Some(paused) = body.as_ref().and_then(|b| b.get("paused")).and_then(Value::as_bool) else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"paused\": true|false} or {\"retry\": true}" }));
    };
    if let Err(e) = inbox::set_paused(wiki_dir, paused) {
        return json_reply(500, &json!({ "error": e.to_string() }));
    }
    entry.result = Some(if paused { "curator paused" } else { "curator resumed" }.into());
    json_reply(200, &json!({ "paused": inbox::is_paused(wiki_dir) }))
}

pub(super) fn agents(wiki_dir: &Path, entry: &mut Entry) -> Reply {
    // The curator runs as the person, so it is the one that can look.
    match xenolith_core::agents::ask_to_look(wiki_dir) {
        Ok(()) => {
            entry.result = Some("asked the curator to look at its agents".into());
            json_reply(200, &json!({ "asked": true }))
        }
        Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
    }
}

pub(super) fn save(st: &State, wiki_dir: &Path, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    if let Some(schedule) = body["cleanupSchedule"].as_str() {
        return match xenolith_core::settings::set_cleanup_schedule(wiki_dir, schedule) {
            Ok(c) => {
                entry.result = Some(format!("cleanup schedule {}", c.as_str()));
                json_reply(200, &json!({ "cleanup": cleanup_status(st, wiki_dir) }))
            }
            Err(wiki::Error::Wiki(m)) => json_reply(400, &json!({ "error": m })),
            Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
        };
    }
    let Some(mode) = body["approvals"].as_str() else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"approvals\": \"auto\"|\"manual\"} or {\"cleanupSchedule\": \"<cron>\"|\"off\"}" }));
    };
    if xenolith_core::settings::Approvals::parse(mode).is_none() {
        return json_reply(400, &json!({ "error": "approvals: \"auto\" or \"manual\"" }));
    }
    let set = match xenolith_core::settings::set_approvals(wiki_dir, mode) {
        Ok(m) => m,
        Err(e) => return json_reply(500, &json!({ "error": e.to_string() })),
    };
    // Switching to automatic applies what was waiting, as the curator would have.
    let applied = match set {
        xenolith_core::settings::Approvals::Auto => match held::auto_apply_all(wiki_dir) {
            Ok(n) => n,
            Err(e) => return json_reply(500, &json!({ "error": e.to_string(), "approvals": set.as_str() })),
        },
        xenolith_core::settings::Approvals::Manual => 0,
    };
    entry.result = Some(format!("approvals {}", set.as_str()));
    audit::best_effort(&AppPaths::current(), "approvals", by, vec![("mode", json!(set.as_str())), ("applied", json!(applied))]);
    json_reply(200, &json!({ "approvals": set.as_str(), "applied": applied }))
}

pub(super) fn models(st: &State, wiki_dir: &Path, body: &Value, entry: &mut Entry) -> Reply {
    let role = body["role"].as_str().unwrap_or_default();
    if !xenolith_core::settings::MODEL_ROLES.contains(&role) {
        return json_reply(400, &json!({ "error": "Send JSON: {\"role\": \"curator\"|\"ask\", \"model\": <slug or null>, \"reasoningEffort\": <level or null>}" }));
    }
    let (model, effort) = (body["model"].as_str().filter(|s| !s.is_empty()), body["reasoningEffort"].as_str().filter(|s| !s.is_empty()));
    let before = xenolith_core::models::overview(wiki_dir, &st.config);
    if body["force"] != true
        && let Some(why) = xenolith_core::models::refusal(model, effort, before[role]["model"].as_str().unwrap_or_default(), Some(&before["available"]).filter(|a| a.is_object()))
    {
        return json_reply(400, &json!({ "error": why }));
    }
    match xenolith_core::settings::set_model(wiki_dir, role, model, effort, "window") {
        Ok(_) => {
            entry.result = Some(format!("{role} model {} {}", model.unwrap_or("default"), effort.unwrap_or("default")));
            json_reply(200, &xenolith_core::models::overview(wiki_dir, &st.config))
        }
        Err(wiki::Error::Wiki(m)) => json_reply(400, &json!({ "error": m })),
        Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
    }
}

pub(super) fn get(st: &State, wiki_dir: &Path) -> Reply {
    let (approvals, problem) = xenolith_core::settings::approvals_and_problem(wiki_dir);
    json_reply(200, &json!({ "approvals": approvals.as_str(), "problem": problem, "cleanup": cleanup_status(st, wiki_dir) }))
}

pub(super) fn preview(query: &str) -> Reply {
    // What a schedule means before it is saved: in words, and its next three times.
    match xenolith_core::settings::CleanupSchedule::parse(&param(query, "schedule").unwrap_or_default()) {
        Ok(c) => {
            let mut at = chrono::Local::now();
            let mut next = vec![];
            while let Some(t) = c.cron().and_then(|cron| cron.next(&at)).filter(|_| next.len() < 3) {
                next.push(local_iso(&t));
                at = t;
            }
            json_reply(200, &json!({ "schedule": c.as_str(), "description": c.describe(), "next": next }))
        }
        Err(why) => json_reply(400, &json!({ "error": why })),
    }
}
