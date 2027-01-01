use super::*;
use crate::edit_state::EditState;

/// Only the note view gets the filing report. Replacement links refer to this
/// library's page index and never fall back to a title search.
pub(super) fn connections(item: &V, list: &[V]) -> String {
    let mut h = String::new();
    let find = |slug: &str| list.iter().find(|p| p["slug"] == slug);
    let ended = s(&item["ended"]);
    let filing = &item["filing"];
    if filing.is_object() {
        write!(h, r#"<section class="connections"><h3>{} Filed {}</h3>"#, icon("filing"), date(&filing["at"])).unwrap();
        if !s(&filing["reason"]).is_empty() {
            write!(h, "<p>{}</p>", e(&filing["reason"])).unwrap();
        }
        for change in arr(&filing["pages"]) {
            let slug = s(&change["slug"]);
            let page = find(slug);
            let title = page.map_or(slug, |p| s(&p["title"]));
            let state = EditState::parse(s(&change["state"]));
            let link = match state {
                EditState::Pending => Some("#/inbox".to_owned()),
                EditState::Approved | EditState::Filed | EditState::Undone if page.is_some() => {
                    change["version"].as_str().filter(|v| !v.is_empty()).map(|v| format!("#/changes/{slug}/{v}/{}", s(&item["id"])))
                }
                _ => None,
            };
            let (symbol, caption) = match state {
                EditState::Pending => ("inbox", "Awaiting review"),
                EditState::Rejected => ("close", "Rejected"),
                EditState::Refiled => ("retry", "Sent back for filing"),
                EditState::Undone => ("retry", "Later undone"),
                EditState::Approved if change["version"].is_null() => ("check", "Approved without an edit"),
                EditState::Approved if link.is_some() => ("check", "Approved edit"),
                EditState::Filed if link.is_some() => ("revisions", "Filed edit"),
                EditState::Filed | EditState::Approved | EditState::Unknown => ("revisions", "Version unavailable"),
            };
            h += &related(symbol, title, caption, link.as_deref());
        }
        h += "</section>";
    }
    if !ended.is_empty() || !arr(&item["replaces"]).is_empty() {
        h += r#"<section class="connections">"#;
        if !ended.is_empty() {
            write!(h, r#"<h3 class="ended">{} Ended {}</h3>"#, icon("timer"), esc(ended)).unwrap();
        }
        for (key, label) in [("replacedBy", "Replaced by"), ("replaces", "Replaces")] {
            for slug in arr(&item[key]).iter().filter(|v| **v != item["slug"]) {
                if let Some(page) = find(s(slug)) {
                    h += &related("fork", s(&page["title"]), label, Some(&format!("#/page/{}", s(slug))));
                } else {
                    h += &related("fork", s(slug), "Page unavailable", None);
                }
            }
        }
        h += "</section>";
    }
    h
}

pub fn revision(data: &V) -> String {
    let slug = e(&data["slug"]);
    let versions = arr(&data["versions"]);
    let i = data["index"].as_u64().unwrap_or(0) as usize;
    let Some(selected) = versions.get(i) else {
        return "<p>This version is no longer available.</p>".into();
    };
    let total = versions.len();
    let record = &data["record"];
    let first = data["original"].is_string();
    let (symbol, title) = match s(&record["kind"]) {
        "lint" => ("spark", "Page cleanup"),
        "ripple" => ("fork", "Related correction"),
        "notes" if first => ("note", "Page created"),
        "notes" => ("note", "Edit from notes"),
        "sync" => ("link", "Synced edit"),
        _ => ("revisions", if first { "Earliest copy" } else { "Version comparison" }),
    };
    let decision = match s(&record["decision"]) {
        "auto" => "Approved automatically",
        "window" => "Approved in the window",
        "cli" => "Approved in the CLI",
        "approved" => "Approved",
        "filed" => "Filed by the curator",
        _ => "Source unavailable",
    };
    let mut h = format!(
        r##"<section class="revision"><div class="rev-bar"><a href="#/page/{slug}">{} {}</a>
        <details><summary>{} Version {} of {total} {}</summary><nav aria-label="Page changes"><small>Saved on the server</small>"##,
        icon("back"),
        e(&data["title"]),
        icon("revisions"),
        total - i,
        icon("chevron")
    );
    for (j, version) in versions.iter().enumerate() {
        let current = if j == i { r#" aria-current="step""# } else { "" };
        write!(
            h,
            r##"<a href="#/changes/{slug}/{}"{current}><b>{}</b>{}</a>"##,
            e(&version["id"]),
            total - j,
            if version["id"] == "first" { "Earliest copy".into() } else { date(&version["at"]) }
        )
        .unwrap();
    }
    let at = if !s(&record["at"]).is_empty() {
        format!(" · {}", date(&record["at"]))
    } else if first {
        String::new()
    } else {
        format!(" · {} · server time", date(&selected["at"]))
    };
    let label = if total == 1 {
        "Page source"
    } else if i == 0 {
        "Latest change"
    } else {
        "Earlier version"
    };
    write!(
        h,
        r#"</nav></details></div><header><div class="rev-symbol">{}</div><div><small>{label}{at}</small><h1>{title}</h1></div><span>{decision}{}</span></header>"#,
        icon(symbol),
        if record["undone"] == true { " · Later undone" } else { "" }
    )
    .unwrap();
    if !first {
        let lines = arr(&data["diff"]);
        let count = |k: &str| lines.iter().filter(|l| l[0] == k).count();
        let added = count("+");
        let removed = count("-");
        write!(h,r#"<div class="rev-diff"><div><strong>What changed</strong><span class="ins" role="img" aria-label="Lines added, {added}">+{added}</span><span class="del" role="img" aria-label="Lines removed, {removed}">−{removed}</span></div>"#).unwrap();
        if lines.is_empty() {
            h += "<p>No visible changes to the page text or details.</p>";
        }
        for line in lines {
            if line.is_null() {
                h += "<hr>";
                continue;
            }
            let (class, sign) = match s(&line[0]) {
                "+" => ("ins", "+"),
                "-" => ("del", "−"),
                _ => ("", ""),
            };
            write!(h, r#"<div class="{class}"><b>{sign}</b><code>{}</code></div>"#, e(&line[1])).unwrap();
        }
        h += "</div>";
    }
    if record.is_null() && !first {
        h += "<p>These copies can be compared, but the records don’t establish what caused the change.</p>";
    } else if !s(&record["reason"]).is_empty() {
        write!(h, r#"<section class="rev-reason"><small>Recorded reason</small><p>{}</p></section>"#, e(&record["reason"])).unwrap();
    }
    let sources = arr(&record["sources"]);
    if !sources.is_empty() {
        h += "<small>Notes behind this edit</small>";
        for n in sources {
            write!(
                h,
                r##"<a class="source-note" href="#/note/{}">{}<strong>{}</strong><span>{}</span>{}</a>"##,
                e(&n["id"]),
                icon("note"),
                e(&n["title"]),
                e(&n["app"]),
                icon("open")
            )
            .unwrap();
        }
    }
    let prev = &data["earlier"];
    if let Some(count) = prev["count"].as_u64() {
        let steps = if prev["steps"] == 1 { "One change earlier" } else { "Two changes earlier" };
        write!(
            h,
            r##"<a class="earlier" href="#/changes/{slug}/{}">{}<span><small>{steps}</small>View edit from {count} {}</span>{}</a>"##,
            e(&prev["id"]),
            icon("fork"),
            if count == 1 { "note" } else { "notes" },
            icon("open")
        )
        .unwrap();
    }
    if first {
        let open = if record.is_null() { " open" } else { "" };
        write!(h, r#"<details class="rev-original"{open}><summary>Page text</summary><article class="md">{}</article></details>"#, render(s(&data["original"]), &[])).unwrap();
    }
    h + "</section>"
}
