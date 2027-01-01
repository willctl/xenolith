//! Changes awaiting a decision, reversals and removal requests.
use super::{held_dir, json_reply, param};
use crate::http::{App, Entry, Reply};
use serde_json::{Value, json};
use std::path::Path;
use xenolith_core::{audit, held, inbox, paths::AppPaths, text::take_chars, wiki};

pub(super) fn forget(app: &App, wiki_dir: &Path, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    let text = body["text"].as_str().unwrap_or("");
    let ignore_case = body["ignoreCase"].as_bool().unwrap_or(false);
    let logs = xenolith_core::paths::AppPaths::current().log_dir;
    entry.quiet = false;
    let r = if let Some(batch) = body["batch"].as_str() {
        // A request the curator recorded from a user's note.
        let approve = body["action"].as_str() == Some("approve");
        entry.result = Some(if approve { "forget request approved" } else { "forget request dismissed" }.into());
        let index = body["index"].as_u64().unwrap_or(u64::MAX) as usize;
        let r = xenolith_core::forget::decide_request(wiki_dir, Some(&logs), batch, index, approve);
        audit::best_effort(
            &AppPaths::current(),
            "forget",
            by,
            vec![("batch", json!(take_chars(batch, 40))), ("index", json!(index)), ("action", json!(if approve { "approve" } else { "dismiss" })), ("ok", json!(r.is_ok()))],
        );
        r
    } else if body["apply"].as_bool() == Some(true) {
        entry.result = Some("forget applied".into());
        let r = xenolith_core::forget::redact(wiki_dir, Some(&logs), text, ignore_case, if by == "cli" { "cli" } else { "window" });
        // What was forgotten stays out of the audit chain too: only its hash.
        audit::best_effort(
            &AppPaths::current(),
            "forget",
            by,
            vec![("action", json!("apply")), ("text", json!(audit::content_hash(text))), ("matches", r.as_ref().ok().map(|v| v["matches"].clone()).unwrap_or(Value::Null))],
        );
        // What sync keeps of it goes too, here and, for the spaces this Xenolith curates, on
        // every member (ctx.forget).
        if let (true, Some(s)) = (r.is_ok(), app.sync.get()) {
            s.forget(text, ignore_case);
        }
        r
    } else {
        entry.result = Some("forget preview".into());
        xenolith_core::forget::find(wiki_dir, Some(&logs), text, ignore_case).map(|found| {
            let total: usize = found.iter().map(|f| f.count).sum();
            json!({ "matches": total, "found": found.iter().map(|f| json!({ "rel": f.rel, "count": f.count, "sample": f.sample })).collect::<Vec<_>>() })
        })
    };
    match r {
        Ok(v) => json_reply(200, &v),
        Err(wiki::Error::Wiki(m)) => json_reply(400, &json!({ "error": m })),
        Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
    }
}

pub(super) fn decide(app: &App, wiki_dir: &Path, path: &str, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    let batch = body["batch"].as_str().unwrap_or("");
    let action = body["action"].as_str().unwrap_or("");
    let dir = match held_dir(wiki_dir, body["space"].as_str()) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let wiki_dir = &dir;
    let r = if path == "/api/held" {
        let Some(index) = body["index"].as_u64() else {
            return json_reply(400, &json!({ "error": "Send JSON: {\"batch\": \"<id>\", \"index\": n, \"action\": \"approve\"|\"reject\"|\"refile\"|\"undo\"}" }));
        };
        if action == "undo" { held::undo(wiki_dir, batch, index as usize) } else { held::decide(wiki_dir, batch, index as usize, action, by) }
    } else {
        let slug = body["slug"].as_str().unwrap_or("");
        if action == "ask" { held::undo_request(wiki_dir, batch, slug, by) } else { held::revert(wiki_dir, batch, slug) }
    };
    if r.is_ok() {
        let decision = if path == "/api/revert" { "revert" } else { action };
        if matches!(decision, "undo" | "reject" | "approve" | "refile" | "revert") {
            app.reqlog.write(vec![("kind", json!("review")), ("action", json!(decision))]);
        }
    }
    // Each decision goes in the audit chain with who made it, whatever came of it.
    let outcome = match &r {
        Ok(v) => v["status"].as_str().unwrap_or("done").to_string(),
        Err(held::Error::NotFound(_)) => "not found".into(),
        Err(held::Error::Conflict(_)) => "refused".into(),
        Err(held::Error::Wiki(_)) => "failed".into(),
    };
    audit::best_effort(
        &AppPaths::current(),
        "decision",
        by,
        vec![
            ("space", body["space"].as_str().filter(|s| !s.trim().is_empty()).map(|s| json!(take_chars(s, 80))).unwrap_or(Value::Null)),
            ("batch", json!(take_chars(batch, 40))),
            ("index", body.get("index").cloned().unwrap_or(Value::Null)),
            ("slug", body["slug"].as_str().map(|s| json!(take_chars(s, 80))).unwrap_or(Value::Null)),
            ("action", json!(if path == "/api/revert" { (if action == "ask" { "ask-undo" } else { "revert" }).to_string() } else { take_chars(action, 20) })),
            ("outcome", json!(outcome)),
        ],
    );
    match r {
        Ok(v) => {
            entry.result = Some(format!("{} {}", path.trim_start_matches("/api/"), v["status"].as_str().unwrap_or("done")));
            json_reply(200, &v)
        }
        Err(held::Error::NotFound(m)) => json_reply(404, &json!({ "error": m })),
        Err(held::Error::Conflict(m)) => json_reply(409, &json!({ "error": m, "conflict": true })),
        Err(held::Error::Wiki(wiki::Error::Wiki(m))) => json_reply(409, &json!({ "error": m })),
        Err(held::Error::Wiki(e)) => json_reply(500, &json!({ "error": e.to_string() })),
    }
}

pub(super) fn list(wiki_dir: &Path, query: &str) -> Reply {
    let dir = match held_dir(wiki_dir, param(query, "space").as_deref()) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let wiki_dir = &dir;
    let (approvals, problem) = xenolith_core::settings::approvals_and_problem(wiki_dir);
    json_reply(
        200,
        &json!({
            "changes": held::list(wiki_dir),
            "forget": xenolith_core::forget::requests(wiki_dir, Some(&AppPaths::current().log_dir)),
            "approvals": approvals.as_str(),
            "approvalsProblem": problem,
            "auto": held::recent_auto(wiki_dir, 7, param(query,"compact").as_deref()==Some("1")),
        }),
    )
}

pub(super) fn inbox(wiki_dir: &Path, query: &str) -> Reply {
    let wiki_dir = &match held_dir(wiki_dir, param(query, "space").as_deref()) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let notes: Vec<Value> = inbox::list_notes(wiki_dir)
        .unwrap_or_default()
        .iter()
        .map(|n| {
            json!({
                "id": n.id, "app": n.app, "kind": n.kind, "title": n.title, "body": n.body, "submitted": n.submitted,
                "pages": n.pages, "tags": n.tags, "status": n.status, "attempts": n.attempts, "lastError": n.last_error,
            })
        })
        .collect();
    json_reply(200, &json!({ "notes": notes, "paused": inbox::is_paused(wiki_dir) }))
}
