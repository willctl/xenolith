use super::*;
use crate::edit_state::EditState;

fn decision(item: &V, action: &str) -> V {
    json!({"batch":item["batch"],"index":item["index"],"action":action})
}
pub fn inbox(boxed: &V, held: &V, status: &V, owner: bool, list: &[V]) -> String {
    let mut h = String::from("<div class=\"list\">");
    h += &heading("Inbox", "Review changes and track notes waiting to be filed.");
    let pause = boxed["paused"] == true;
    let stopped = status["curator"]["running"] == false;
    let failed = arr(&boxed["notes"]).iter().any(|n| n["status"] == "dead") || status["queue"]["dead"].as_u64().unwrap_or(0) > 0;
    if pause || stopped || failed {
        let (symbol, message) = if pause {
            ("pause", "Filing paused")
        } else if stopped {
            ("stop", "Filing stopped")
        } else {
            ("retry", "Some notes could not be filed")
        };
        write!(h, r#"<div class="card filing">{}<div class="grow"><strong>{message}</strong>"#, icon(symbol)).unwrap();
        if stopped {
            h += "<small>Waiting notes stay here until the curator restarts.</small>";
        }
        h += "</div>";
        if stopped || !owner {
            h += &btn("Open settings", "status", V::Null);
        }
        if pause && owner {
            h += &btn("Resume", "curator", json!({"paused":false}));
        }
        if failed && owner {
            h += &btn("Retry failed", "curator", json!({"retry":true}));
        }
        h += "</div>";
    }
    if !owner {
        h += "<p class=\"muted\">Open Xenolith from the tray to decide changes and edit settings.</p>";
    }
    let mut settings = String::from(r#"<details class="card filing-settings"><summary>Filing settings</summary>"#);
    if owner && !pause && !stopped {
        settings += &btn("Pause filing", "curator", json!({"paused":true}));
    }

    let cleanup = &status["cleanup"];
    settings += &format!("<fieldset class=\"card\" {}><strong>Change approval · {}</strong><p>{}</p>", controls(owner), e(&held["approvals"]), e(&held["approvalsProblem"]));
    for (id, name) in [("manual", "Ask me first"), ("auto", "Automatic")] {
        if held["approvals"] != id {
            settings += &btn(name, "settings", json!({"approvals":id}));
        }
    }
    settings += &format!(
        r#"</fieldset><fieldset class="card"><details id="schedule-editor"><summary>Cleanup · {}</summary><p>{} {}</p>
 <label>Frequency<select id="preset"><option value="custom">Custom schedule</option><option value="daily">Daily</option><option value="weekly">Weekly</option><option value="off">Off</option></select></label>
 <label>Time<input id="clock" type="time" value="03:00"></label><label>Day<select id="weekday">"#,
        e(&cleanup["description"]),
        e(&cleanup["problem"]),
        date(&cleanup["next"])
    );
    for (i, day) in ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].iter().enumerate() {
        settings += &format!("<option value=\"{}\">{day}</option>", (i + 1) % 7);
    }
    settings += &format!(
        r#"</select></label><label>Custom cron<input id="cron" value="{}"></label><p id="preview"></p><button class="btn" data-action="preview">Preview</button><button class="btn" data-action="schedule">Save</button></details></fieldset>"#,
        e(&cleanup["schedule"])
    );
    settings += "</details>";
    if !s(&held["approvalsProblem"]).is_empty() || !s(&cleanup["problem"]).is_empty() {
        h += "<p class=\"bad\">Check filing settings for approval or cleanup issues.</p>";
    }
    h += &settings;
    h += &queue(held, owner);
    h += "<h3 class=\"section-label\">Notes</h3>";
    if arr(&boxed["notes"]).is_empty() {
        h += "<p>No notes waiting.</p>";
    }
    for n in arr(&boxed["notes"]) {
        let state = match s(&n["status"]) {
            "pending" => "Waiting to file",
            "dead" => "Filing failed",
            "filed" => "Filed",
            other => other,
        };
        let retries = n["attempts"].as_u64().filter(|a| *a > 0).map(|a| format!("<span>Attempts {a}</span>")).unwrap_or_default();
        write!(h,r##"<article class="card note-card"><div class="card-head"><a class="card-title" href="#/note/{}">{}</a><span class="chip">{}</span></div><div class="md small-md clamp">{}</div><div class="card-meta"><span>Saved by {}<span class="app-kind"> (app)</span></span><span>Saved {}</span>{retries}</div><p class="bad">{}</p></article>"##,e(&n["id"]),e(&n["title"]),esc(state),render(s(&n["body"]),list),e(&n["app"]),date(&n["submitted"]),e(&n["lastError"])).unwrap();
    }
    h + "</div>"
}

fn proposal(c: &V, auto: bool) -> String {
    let mut h = String::new();
    for why in arr(&c["reasons"]) {
        h += &format!("<p>{}</p>", e(why));
    }
    for n in arr(&c["notes"]) {
        let title = if s(&n["title"]).is_empty() { "Source note" } else { s(&n["title"]) };
        write!(h, r##"<a class="tag" href="#/note/{}">{} · {} · {}</a>"##, e(&n["id"]), esc(title), e(&n["app"]), e(&n["source"])).unwrap();
    }
    if !auto && c["stale"] == true {
        h += r#"<p class="review-warning">The page changed after this proposal. Check the current page before approving.</p>"#;
    }
    if !s(&c["autoFailed"]).is_empty() {
        write!(h, r#"<p class="review-warning">{}</p>"#, e(&c["autoFailed"])).unwrap();
    }
    if auto && c["version"].is_string() {
        write!(h, r##"<a class="change-link" href="#/changes/{}/{}">{} Compare saved versions</a>"##, e(&c["slug"]), e(&c["version"]), icon("revisions")).unwrap();
    } else if !arr(&c["header"]).is_empty() || !arr(&c["diff"]).is_empty() {
        h += r#"<div class="diff" tabindex="0" role="region" aria-label="Page changes">"#;
        for v in arr(&c["header"]) {
            h += &format!("<div class=\"diff-line d-add\">+ {}</div>", e(v));
        }
        for d in arr(&c["diff"]) {
            h += &format!(
                "<div class=\"diff-line d-{}\">{} {}</div>",
                match s(&d[0]) {
                    "+" => "add",
                    "-" => "del",
                    _ => "ctx",
                },
                e(&d[0]),
                e(&d[1])
            );
        }
        h += "</div>";
    }

    h
}

fn review(c: &V, kind: &str, owner: bool) -> String {
    let auto = kind == "auto";
    let (symbol, label) = match kind {
        "forget" => ("close", "Removal request"),
        _ if c["kind"] == "lint" => ("spark", "Cleanup"),
        _ if c["kind"] == "ripple" => ("fork", "Related correction"),
        _ if c["kind"] == "sync" => ("link", "Sync"),
        _ => ("edit", "Page edit"),
    };
    let (state, category) = match kind {
        "forget" => ("Needs approval", "removal pending"),
        "auto" if c["undoneAt"].is_string() || c["status"] == EditState::Undone.as_str() => ("Undone", "auto"),
        "auto" if c["undoable"] == true => ("Applied automatically", "auto undoable"),
        "auto" => ("Applied automatically", "auto"),
        _ if c["stale"] == true => ("Page changed", "pending stale"),
        _ if !s(&c["autoFailed"]).is_empty() => ("Automatic edit failed", "pending"),
        _ => ("Needs approval", "pending"),
    };
    let title = if kind == "forget" { format!("{} {}", e(&c["matches"]), if c["matches"] == 1 { "match" } else { "matches" }) } else { e(&c["title"]) };
    let mut h = format!(
        r#"<details class="card review" data-category="{category}"><summary><span class="review-symbol">{}</span><div><small>{label} · {}</small><strong>{title}</strong></div><span class="review-state">{state}</span></summary>"#,
        icon(symbol),
        date(&c["at"])
    );
    if kind == "forget" {
        write!(h, "<p>Remove “{}”</p>", e(&c["text"])).unwrap();
        let files = arr(&c["files"]);
        if owner && !files.is_empty() {
            h += r#"<ul class="review-files" tabindex="0" aria-label="Files with matching text">"#;
            for path in files {
                write!(h, "<li>{}</li>", e(path)).unwrap();
            }
            h += "</ul>";
        }
    } else {
        if !s(&c["reason"]).is_empty() {
            write!(h, "<p>{}</p>", e(&c["reason"])).unwrap();
        }
        if c["action"] != "create" && !s(&c["slug"]).is_empty() {
            write!(h, r##"<a class="change-link" href="#/page/{}">{} Open page</a>"##, e(&c["slug"]), icon("page")).unwrap();
        }
        h += &proposal(c, auto);
    }
    if owner {
        if kind == "auto" {
            if c["undoable"] == true {
                h += &btn("Undo", "held", decision(c, "undo"));
            }
        } else {
            let endpoint = if kind == "forget" { "forget" } else { "held" };
            h += &btn(if kind == "forget" { "Redact" } else { "Approve" }, endpoint, decision(c, "approve"));
            h += &btn("Reject", endpoint, decision(c, "reject"));
            if kind == "changes" && !arr(&c["notes"]).is_empty() {
                h += &btn("Send back", "held", decision(c, "refile"));
            }
        }
    }
    h + "</details>"
}

fn queue(held: &V, owner: bool) -> String {
    let (changes, removals, auto) = (arr(&held["changes"]), arr(&held["forget"]), arr(&held["auto"]));
    let pending = changes.len() + removals.len();
    let total = pending + auto.len();
    if total == 0 {
        return String::new();
    }
    let stale = changes.iter().filter(|c| c["stale"] == true).count();
    let undo = auto.iter().filter(|c| c["undoable"] == true).count();
    let mut h = String::from(r#"<section data-list class="review-queue"><h3>Review changes</h3>"#);
    h += &slices(
        "Filter changes",
        total,
        &[
            ("pending", "Waiting", pending),
            ("stale", "Page changed", stale),
            ("removal", "Removals", removals.len()),
            ("auto", "Automatic", auto.len()),
            ("undoable", "Can undo", undo),
        ],
    );
    let clean: Vec<_> = changes.iter().filter(|c| c["kind"] == "lint" && c["stale"] != true && s(&c["autoFailed"]).is_empty()).map(|c| decision(c, "approve")).collect();
    if owner && clean.len() > 1 {
        h += r#"<div data-category="pending">"#;
        h += &btn(&format!("Approve {} cleanups", clean.len()), "bulk", V::Array(clean));
        h += "</div>";
    }
    for kind in ["forget", "changes", "auto"] {
        for c in arr(&held[kind]) {
            h += &review(c, kind, owner);
        }
    }
    h + "</section>"
}
