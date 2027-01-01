//! Owner window only. A history file is the version *before* the write.
//! Compare adjacent copies, then independently require a matching record for attribution.
use super::*;
use crate::edit_state::EditState;
use std::collections::BTreeMap;

pub(super) fn version(history: Option<&str>) -> String {
    history.map(|rel| hash_text(rel, 16)).unwrap_or_else(|| "first".into())
}

/// Follow one note's own audit. Read at most its decision file. The revision
/// endpoint checks the selected edit and its sources again when opened.
pub fn filing(root: &Path, id: &str, note: &inbox::NoteParts) -> Option<Value> {
    let a = &note.audit;
    let batch = a["batch"].as_str().filter(|b| is_note_id(b))?;
    if a["id"] != id || a["note"]["hash"] != hash_text(&note.text, 16) {
        return None;
    }
    let changes = a["changes"].as_array()?;
    let held = changes.iter().any(|c| c["held"] == true).then(|| load_any(root, batch)).flatten();
    let mut pages = vec![];
    for change in changes {
        let slug = change["slug"].as_str().filter(|s| SLUG_RE.is_match(s))?;
        let (state, revision) = if change["held"] == true {
            let mut matches = held.iter().flat_map(|(_, f)| &f.changes).filter(|c| c.held.write.slug == slug && c.held.write.note_ids.iter().any(|n| n == id));
            match (matches.next(), matches.next()) {
                (Some(c), None) => {
                    let state = EditState::parse(&c.status);
                    let applied = matches!(state, EditState::Approved | EditState::Undone) && c.applied_hash.is_some();
                    (state, applied.then(|| version(c.replaced.as_deref())))
                }
                _ => (EditState::Unknown, None),
            }
        } else if change["newHash"].is_string() && change.get("history").is_some() {
            (EditState::Filed, Some(version(change["history"].as_str())))
        } else {
            (EditState::Unknown, None)
        };
        pages.push(json!({"slug":slug,"state":state.as_str(),"version":revision}));
    }
    Some(json!({"at":a["at"].as_str(),"reason":take_chars(&one_line(a["reason"].as_str().unwrap_or_default()),360),"pages":pages}))
}

struct Edit {
    batch: String,
    kind: String,
    decision: &'static str,
    at: String,
    reason: String,
    notes: Vec<String>,
    undone: bool,
}

// Audits are keyed by note. Reuse one buffer for the archive and charge only
// candidate records to the JSON budget. Never attribute from a partial scan.
fn audits(root: &Path, slug: &str) -> Option<BTreeMap<String, Value>> {
    use std::io::Read;
    let needle = format!(r#""{slug}""#);
    let mut found = BTreeMap::new();
    const MAX_CANDIDATES: u64 = 64 << 20;
    let mut scan = 2 * MAX_CANDIDATES;
    let mut parse = MAX_CANDIDATES;
    let mut buffer = Vec::new();
    for (year, dir) in wiki::dirs_in(root, &curator_paths(root).audit) {
        for (month, dir) in wiki::dirs_in(root, &dir) {
            if year.len() != 4 || month.len() != 2 {
                continue;
            }
            let prefix = format!("{year}-{month}-");
            for f in wiki::files_in(root, &dir).ok()? {
                let Some(id) = f.name.strip_suffix(".json").filter(|id| is_note_id(id)) else { continue };
                if !id.starts_with(&prefix) {
                    continue;
                }
                scan = scan.checked_sub(f.len)?;
                if f.len > MAX_CANDIDATES {
                    return None;
                }
                // One extra byte detects a growing file. A short read also
                // leaves attribution unavailable until the next request.
                let len = f.len as usize;
                if buffer.len() <= len {
                    buffer.resize(len + 1, 0);
                }
                let size = fs::File::open(f.path).ok()?.read(&mut buffer[..=len]).ok()?;
                if size != len {
                    return None;
                }
                let text = std::str::from_utf8(&buffer[..size]).ok()?;
                if !text.contains(&needle) {
                    continue;
                }
                parse = parse.checked_sub(f.len)?;
                let a = serde_json::from_str::<Value>(text).ok()?;
                if a["id"] == id && a["batch"].as_str().is_some_and(is_note_id) && a["changes"].as_array().into_iter().flatten().any(|c| c["slug"] == slug) {
                    found.insert(id.to_owned(), a);
                }
            }
        }
    }
    Some(found)
}

type EntryRecord = (String, Entry);

// A history name contains the last six characters of the batch id. Use them
// only to narrow the files to open. A new page has no before-copy, so follow
// its held note references instead. Check the actual applied hashes below.
fn decisions(root: &Path, slug: &str, history: &[Value], records: &BTreeMap<String, Value>) -> Option<Vec<EntryRecord>> {
    let mut batches = std::collections::HashSet::new();
    for a in records.values() {
        if a["changes"].as_array()?.iter().any(|c| c["slug"] == slug && c["held"] == true) {
            batches.insert(a["batch"].as_str()?);
        }
    }
    let dir = held_dir(root);
    let mut out = vec![];
    for folder in [&dir, &dir.join("done")] {
        for file in wiki::files_in(root, folder).ok()? {
            let Some(batch) = file.name.strip_suffix(".json").filter(|id| is_note_id(id)) else { continue };
            let suffix = format!("-{}.md", &batch[batch.len() - 6..]);
            if !batches.contains(batch) && !history.iter().any(|h| h["file"].as_str().is_some_and(|f| f.ends_with(&suffix))) {
                continue;
            }
            let Some(f) = parse_file(&file.path, batch) else { continue };
            for c in f.changes {
                if c.held.write.slug == slug && matches!(c.status.as_str(), "approved" | "undone") && c.applied_hash.is_some() {
                    out.push((batch.to_owned(), c));
                }
            }
        }
    }
    Some(out)
}

fn evidence(root: &Path, slug: &str, history: Option<&str>, before: Option<&str>, after: &str, held: &[EntryRecord], records: &BTreeMap<String, Value>) -> Option<Value> {
    let mut edit: Option<Edit> = None;
    for (id, a) in records {
        for c in a["changes"].as_array()? {
            if c["slug"] != slug || c["held"] == true || c.get("history")? != &json!(history) {
                continue;
            }
            if c.get("baseHash")? != &json!(before) || c["newHash"] != after {
                if history.is_some() {
                    return None;
                }
                continue;
            }
            let batch = a["batch"].as_str()?;
            let e = edit.get_or_insert_with(|| Edit {
                batch: batch.into(),
                kind: "notes".into(),
                decision: "filed",
                at: a["at"].as_str().unwrap_or_default().into(),
                reason: c["reason"].as_str().unwrap_or_default().into(),
                notes: vec![],
                undone: false,
            });
            if e.batch != batch || e.notes.last().is_some_and(|i| i == id) {
                return None;
            }
            e.notes.push(id.clone());
        }
    }

    for (batch, c) in held {
        if c.replaced.as_deref() != history {
            continue;
        }
        if c.replaced_hash.as_deref() != before || c.applied_hash.as_deref() != Some(after) {
            if history.is_some() {
                return None;
            }
            continue;
        }
        if edit.is_some() {
            return None;
        }
        let decision = match (c.auto, c.decided_by.as_deref()) {
            (true, _) => "auto",
            (_, Some("owner")) => "window",
            (_, Some("cli")) => "cli",
            _ => "approved",
        };
        let w = &c.held.write;
        edit = Some(Edit {
            batch: batch.clone(),
            kind: c.held.kind.clone(),
            decision,
            at: c.decided_at.clone().unwrap_or_default(),
            reason: w.reason.clone(),
            notes: w.note_ids.clone(),
            undone: c.status == "undone",
        });
    }
    let e = edit?;
    let mut sources = vec![];
    for id in &e.notes {
        let a = records.get(id)?;
        if a["batch"] != e.batch || !a["changes"].as_array()?.iter().any(|c| c["slug"] == slug && (c["held"] == true) == (e.decision != "filed")) {
            return None;
        }
        let path = curator_paths(root).done.join(month_dir(id)).join(format!("{id}.md"));
        let text = read_if_exists(&wiki::confined_path(root, &path).ok()?).ok()??;
        if a["note"]["hash"] != hash_text(&text, 16) {
            return None;
        }
        let note = inbox::filed_note(id, "", &text, 0);
        sources.push(json!({"id":id,"title":take_chars(&note.title,160),"app":take_chars(&note.app,48)}));
    }
    let kind = match e.kind.as_str() {
        "lint" | "sync" | "ripple" => e.kind.as_str(),
        _ if !sources.is_empty() => "notes",
        _ => return None,
    };
    Some(json!({"kind":kind,"decision":e.decision,"undone":e.undone,"at":e.at,"reason":take_chars(&one_line(&e.reason),360),"sources":sources}))
}

// Include changed header fields and a line of context on each side. Omit bookkeeping
// timestamps, internal markers and long stretches of unchanged prose.
fn changes(before: &str, after: &str) -> Value {
    let visible = |text: &str| format!("{}\n\n{}", header_lines(text).join("\n"), strip_markers(&body_of(text)));
    let (old, new) = (visible(before), visible(after));
    let lines = line_diff(&old, &new);
    let mut rows = vec![];
    let mut gap = false;
    for (i, (sign, line)) in lines.iter().enumerate() {
        if *sign == ' ' && lines[i.saturating_sub(1)..(i + 2).min(lines.len())].iter().all(|l| l.0 == ' ') {
            gap = !rows.is_empty();
            continue;
        }
        if gap {
            rows.push(Value::Null);
            gap = false;
        }
        rows.push(json!([sign, line]));
    }
    Value::Array(rows)
}

pub fn detail(root: &Path, slug: &str, history: &[Value], id: &str) -> Option<Value> {
    if !SLUG_RE.is_match(slug) {
        return None;
    }
    let current = read_if_exists(&page_file(root, slug).ok()?).ok()??;
    let title = wiki::page_from_text(slug, &current, 0).title;
    let mut list: Vec<_> = history.iter().map(|h| json!({"id":version(h["file"].as_str()),"at":h["at"]})).collect();
    list.push(json!({"id":version(None)}));
    let index = list.iter().position(|v| id.is_empty() || v["id"] == id)?;
    let snapshot = |i: usize| read_history(root, slug, history.get(i)?["file"].as_str()?).ok().flatten();
    let after = if index == 0 { current } else { snapshot(index - 1)? };
    let first = index == history.len();
    let mut before = if first { String::new() } else { snapshot(index)? };
    let diff = if first { Value::Null } else { changes(&before, &after) };
    let original = first.then(|| strip_markers(&body_of(&after)));
    let mut hash = hash_text(&after, 16);
    let mut record = Value::Null;
    let mut earlier = Value::Null;
    let end = (index + 3).min(history.len());
    if let Some(records) = audits(root, slug)
        && let Some(held) = decisions(root, slug, &history[index..end], &records)
    {
        for (i, version) in list.iter().enumerate().skip(index).take(3) {
            let path = history.get(i).and_then(|h| h["file"].as_str());
            if i > index && path.is_some() {
                let Some(text) = snapshot(i) else { break };
                before = text;
            }
            let base = path.map(|_| hash_text(&before, 16));
            let Some(e) = evidence(root, slug, path, base.as_deref(), &hash, &held, &records) else { break };
            let maintenance = matches!(e["kind"].as_str(), Some("lint" | "ripple"));
            if i == index {
                record = e
            } else if e["kind"] == "notes" {
                earlier = json!({"id":version["id"],"steps":i-index,"count":e["sources"].as_array()?.len()});
                break;
            }
            if !maintenance {
                break;
            }
            let Some(base) = base else { break };
            hash = base;
        }
    }
    Some(json!({"title":title,"slug":slug,"versions":list,"index":index,"diff":diff,"original":original,"record":record,"earlier":earlier}))
}
