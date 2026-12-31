use super::*;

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
        write!(h,r#"<div class="rev-diff"><div><strong>What changed</strong><span class="ins" aria-label="Lines added">+{}</span><span class="del" aria-label="Lines removed">−{}</span></div>"#,count("+"),count("-")).unwrap();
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
