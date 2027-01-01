//! Owner notes and questions for the curator.
use super::{held_dir, int_param, json_reply, param};
use crate::http::{Entry, Reply, read_body};
use crate::httpd::Request;
use serde_json::{Value, json};
use std::path::Path;
use xenolith_core::{asks, audit, inbox, paths::AppPaths, wiki};

/// The space a note from you goes to, with its folder, and whether this machine's default chose it:
/// the space it names; else, for `xenolith note` (`use_default`: the window stays on machine:local),
/// this machine's default space (config.json's `defaultSpace`, when it is usable); else
/// machine:local.
fn note_dir(root: &Path, space: Option<&str>, use_default: bool) -> Result<(xenolith_core::spaces::SpaceId, std::path::PathBuf, bool), Reply> {
    use xenolith_core::spaces::{self, SpaceId};
    if space.is_some_and(|s| !s.trim().is_empty()) {
        let dir = held_dir(root, space)?;
        let id = space.and_then(|s| SpaceId::parse(s).ok()).unwrap_or_else(SpaceId::local);
        return Ok((id, dir, false));
    }
    let chosen = if use_default { spaces::default_here(root).space().filter(|id| spaces::exists(root, id)).cloned() } else { None };
    let by_default = chosen.is_some();
    let id = chosen.unwrap_or_else(SpaceId::local);
    let dir = spaces::space_dir(root, &id);
    Ok((id, dir, by_default))
}

pub(super) fn note(wiki_dir: &Path, req: &Request, by: &'static str, entry: &mut Entry) -> Reply {
    // A note from the person (the owner key): the only notes besides an undo request whose
    // source may be "user", which the curator's holds and forget requests trust.
    let Some(body) = read_body(req).ok().and_then(|b| serde_json::from_str::<Value>(&b).ok()) else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"title\": \"...\", \"body\": \"...\"?, \"pages\": [\"<slug>\"]?, \"space\": \"<id>\"?}" }));
    };
    let (mut space, mut dir, by_default) = match note_dir(wiki_dir, body["space"].as_str(), by == "cli") {
        Ok(d) => d,
        Err(r) => return r,
    };
    let note = inbox::NoteInput {
        kind: "log".into(),
        source: "user".into(),
        app: if by == "cli" { "cli" } else { "window" }.into(),
        title: body["title"].as_str().unwrap_or("").into(),
        body: body["body"].as_str().unwrap_or("").into(),
        pages: body.get("pages").cloned().unwrap_or(Value::Null),
        ..Default::default()
    };
    let transport = if by == "cli" { "cli" } else { "ui" };
    let mut submitted =
        if by_default { inbox::submit_note_in_held_space(&dir, &note, transport, "", &inbox::By::Owner(by)) } else { inbox::submit_note(&dir, &note, transport, "", &inbox::By::Owner(by)) };
    if by_default && matches!(&submitted, Err(wiki::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound) {
        // The default's folder went away since it was chosen: the note goes to machine:local,
        // and the default is never started.
        space = xenolith_core::spaces::SpaceId::local();
        dir = wiki_dir.to_path_buf();
        submitted = inbox::submit_note(&dir, &note, transport, "", &inbox::By::Owner(by));
    }
    match submitted {
        Ok(r) => {
            entry.result = Some("note queued".into());
            audit::best_effort(
                &AppPaths::current(),
                "write",
                by,
                vec![
                    ("space", json!(space.to_string())),
                    ("note", json!(r.id)),
                    ("duplicate", if r.duplicate { json!(true) } else { Value::Null }),
                    ("content", json!(audit::content_hash(&format!("{}\n{}", note.title, note.body)))),
                    ("transport", json!("window")),
                ],
            );
            json_reply(201, &json!({ "note": r.id, "duplicate": r.duplicate, "space": space.to_string() }))
        }
        Err(wiki::Error::Wiki(m)) => json_reply(400, &json!({ "error": m })),
        Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
    }
}

pub(super) fn ask(wiki_dir: &Path, path: &str, req: &Request, entry: &mut Entry) -> Reply {
    let Some(body) = read_body(req).ok().and_then(|b| serde_json::from_str::<Value>(&b).ok()) else {
        let msg = if path == "/api/ask" { "Send JSON: {\"question\": \"...\", \"parent\": \"<id>\"?}" } else { "Send JSON: {\"id\": \"<id>\"}" };
        return json_reply(400, &json!({ "error": msg }));
    };
    if path == "/api/ask/cancel" {
        let id = body.get("id").and_then(Value::as_str).unwrap_or("");
        if !asks::is_ask_id(id) {
            return json_reply(400, &json!({ "error": "id: the id of a question" }));
        }
        entry.result = Some("ask cancelled".into());
        return match asks::cancel_ask(wiki_dir, id) {
            Ok(Some(r)) => json_reply(200, &r),
            Ok(None) => json_reply(404, &json!({ "error": "No such question" })),
            Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
        };
    }
    let worker = asks::worker_status(wiki_dir);
    if worker.get("running") != Some(&Value::Bool(true)) {
        return json_reply(503, &json!({ "error": "Asking needs the curator, which runs in the Xenolith tray app. Start the tray (Start menu > Xenolith), then ask again.", "worker": worker }));
    }
    let question = body.get("question").and_then(Value::as_str).unwrap_or("");
    match asks::create_ask(wiki_dir, question, body.get("parent").unwrap_or(&Value::Null)) {
        Ok(id) => {
            entry.result = Some("ask queued".into());
            json_reply(201, &json!({ "id": id, "worker": worker }))
        }
        Err(wiki::Error::Wiki(m)) => json_reply(400, &json!({ "error": m })),
        Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
    }
}

pub(super) fn answer(wiki_dir: &Path, query: &str, entry: &mut Entry) -> Reply {
    entry.quiet = true;
    let id = param(query, "id").unwrap_or_default();
    if !asks::is_ask_id(&id) {
        return json_reply(400, &json!({ "error": "id: the id of a question" }));
    }
    let after = int_param(param(query, "after"), 0, 0, 100_000) as usize;
    match asks::read_ask(wiki_dir, &id, after, param(query, "thread").as_deref() == Some("1")) {
        Some(Value::Object(mut a)) => {
            a.insert("worker".into(), asks::worker_status(wiki_dir));
            json_reply(200, &Value::Object(a))
        }
        _ => json_reply(404, &json!({ "error": "No such question" })),
    }
}

pub(super) fn questions(wiki_dir: &Path, query: &str, entry: &mut Entry) -> Reply {
    entry.quiet = true;
    let max = int_param(param(query, "max"), 30, 1, 100) as usize;
    json_reply(200, &json!({ "asks": asks::list_asks(wiki_dir, max), "worker": asks::worker_status(wiki_dir) }))
}
