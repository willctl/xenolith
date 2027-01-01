//! The service checks the owner key or a paired owner session before
//! dispatching any private window request. Static UI assets contain no
//! user data. Pairing is handled separately in http.rs.
//!
//! Every POST also needs the X-Xenolith header ("ui", or "cli" from `xenolith`), which a page from
//! another site cannot send.

use crate::http::{App, Caller, Entry, Reply, read_body, status_for};
use crate::httpd::Request;
use crate::mcp::State;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use xenolith_core::access::Level;
use xenolith_core::activity::parse_log_day;
use xenolith_core::audit;
use xenolith_core::paths::AppPaths;
use xenolith_core::text::take_chars;
use xenolith_core::wiki::{self, DATE_RE};

mod library;
mod review;
mod settings;
mod sharing;
mod writing;

const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The built window: `ui` next to this program, or XENOLITH_UI_DIR.
pub fn ui_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("XENOLITH_UI_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ui"))).unwrap_or_else(|| PathBuf::from("ui"))
}

fn send(status: u16, body: Vec<u8>, kind: &str) -> Reply {
    Reply {
        status,
        body,
        headers: vec![
            ("Content-Type".into(), kind.into()),
            ("Cache-Control".into(), "no-store".into()),
            ("X-Content-Type-Options".into(), "nosniff".into()),
            ("Referrer-Policy".into(), "no-referrer".into()),
            ("Cross-Origin-Opener-Policy".into(), "same-origin".into()),
            ("Content-Security-Policy".into(), CSP.into()),
        ],
    }
}

fn json_reply(status: u16, v: &Value) -> Reply {
    send(status, format!("{v}\n").into_bytes(), "application/json")
}

/// The answer to a caller that lacks what an /api call needs. A refused decision goes in the
/// audit chain, like a refused tool call.
fn refuse(caller: Caller, need: Option<Level>, what: &str, hint: &str, entry: &mut Entry) -> Reply {
    entry.result = Some("forbidden-owner".into());
    let error = match need {
        // The owner key alone.
        None => format!("{what} needs the owner key: open the window from the Xenolith tray{hint}."),
        Some(l) => format!(
            "{what} needs {} access for this machine's processes (access.json says {}), or the owner key: open the window from the Xenolith tray.",
            l.as_str(),
            match caller {
                Caller::Local(Some(have)) => have.as_str(),
                _ => "none",
            }
        ),
    };
    audit::best_effort(
        &AppPaths::current(),
        "refused",
        "a local process",
        vec![("why", json!(if need.is_none() { "owner key" } else { "local access" })), ("call", json!(take_chars(&entry.path, 40))), ("transport", json!("window"))],
    );
    json_reply(403, &json!({ "error": error, "ownerKey": false }))
}

/// Who decided, for the audit chain and the held file: "owner" (the window) or "cli".
fn decider(caller: Caller) -> &'static str {
    match caller {
        Caller::Owner(by) => by,
        Caller::Local(_) => "a local process",
    }
}

/// A POST from the window or from `xenolith`: the header a page from another site can't send.
fn from_window(xh: Option<&str>) -> bool {
    matches!(xh, Some("ui" | "cli"))
}

fn content_type(name: &str) -> &'static str {
    match Path::new(name).extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("json") => "application/json",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// One query parameter, decoded as URLSearchParams does ('+' is a space).
pub fn param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if decode(k) == name {
            return Some(decode(v));
        }
    }
    None
}

fn decode(s: &str) -> String {
    let bytes = s.replace('+', " ").into_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("zz"), 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Math.max(lo, Math.min(hi, parseInt(v) || d)).
fn int_param(v: Option<String>, d: i64, lo: i64, hi: i64) -> i64 {
    let s = v.unwrap_or_default();
    let t = s.trim_start();
    let neg = t.starts_with('-');
    let digits: String = t.trim_start_matches(['-', '+']).chars().take_while(|c| c.is_ascii_digit()).collect();
    let n = digits.parse::<i64>().ok().map(|n| if neg { -n } else { n }).filter(|n| *n != 0).unwrap_or(d);
    n.clamp(lo, hi)
}

/// The folder a held-changes call works in: this machine's space, unless `space` names another
/// (a proposal from another machine waits in the space it is for).
fn held_dir(root: &Path, space: Option<&str>) -> Result<std::path::PathBuf, Reply> {
    use xenolith_core::spaces::{self, SpaceId};
    let Some(s) = space.filter(|s| !s.trim().is_empty()) else { return Ok(root.to_path_buf()) };
    match SpaceId::parse(s) {
        Ok(id) if spaces::exists(root, &id) => Ok(spaces::space_dir(root, &id)),
        _ => Err(json_reply(404, &json!({ "error": format!("No space \"{}\" here.", s.trim()) }))),
    }
}

fn log_days(wiki_dir: &Path, days: i64, max: usize) -> Vec<Value> {
    let mut out = vec![];
    let mut count = 0;
    for date in wiki::days_back(days) {
        if count >= max {
            break;
        }
        let Some(text) = wiki::read_log_day(wiki_dir, &date).filter(|t| !t.is_empty()) else { continue };
        let entries: Vec<_> = parse_log_day(&date, &text).into_iter().take(max - count).collect();
        count += entries.len();
        out.push(json!({ "date": date, "entries": entries }));
    }
    out
}

fn hit_json(h: &wiki::Hit) -> Value {
    json!({ "kind": h.kind, "rel": h.rel, "target": h.target, "section": h.section, "heading": h.heading, "label": h.label, "score": num(h.score), "snippets": h.snippets })
}

/// A number as JSON.stringify writes it (28, not 28.0).
fn num(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9e15 { json!(x as i64) } else { json!(x) }
}

fn asset(method: &str, path: &str, entry: &mut Entry) -> Reply {
    if path == "/ui" {
        let mut r = send(308, vec![], "text/plain");
        r.headers.push(("Location".into(), "/ui/".into()));
        return r;
    }
    let rest = path.strip_prefix("/ui/").unwrap_or_default();
    if method != "GET" && method != "HEAD" {
        let mut r = send(405, b"Use GET".to_vec(), "text/plain");
        r.headers.push(("Allow".into(), "GET".into()));
        return r;
    }
    let name = if rest.is_empty() { "index.html" } else { rest };
    static NAME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$").unwrap());
    if !NAME.is_match(name) {
        return send(404, b"Not found".to_vec(), "text/plain");
    }
    let dir = ui_dir();
    let file = match wiki::confined_path(&dir, &dir.join(name)) {
        Ok(file) => file,
        Err(_) => return send(404, b"Not found".to_vec(), "text/plain"),
    };
    let Ok(body) = std::fs::read(file) else {
        let msg = if dir.exists() { "Not found" } else { "The tray window is not built: run npm run install-local." };
        return send(404, msg.as_bytes().to_vec(), "text/plain");
    };
    entry.quiet = name != "index.html";
    send(200, body, content_type(name)) // the server leaves the body out of a HEAD answer
}

pub fn handle(app: &App, st: &State, req: &Request, method: &str, path: &str, query: &str, entry: &mut Entry) -> Reply {
    if path == "/ui" || path.starts_with("/ui/") {
        return asset(method, path, entry);
    }

    let caller = app.caller(req);
    if path == "/api/status" {
        entry.quiet = true;
        let mut status = status_for(app, st, caller);
        if let Some(expiry) = app.browser_expiry(req) {
            status["browserExpiresAt"] = json!(expiry);
        }
        return json_reply(200, &status);
    }
    let Some(wiki_dir) = st.wiki_dir.as_ref().filter(|_| st.setup_error.is_none()) else {
        return json_reply(503, &json!({ "error": st.setup_error.clone().unwrap_or_else(|| "wiki not available".into()) }));
    };
    if method == "POST" {
        if !from_window(req.header("x-xenolith").as_deref()) {
            return json_reply(403, &json!({ "error": "Forbidden: missing X-Xenolith header" }));
        }
        return post(app, st, req, wiki_dir, path, caller, entry);
    }
    if !caller.may(Level::Read) {
        return refuse(caller, Some(Level::Read), "Reading the context", "", entry);
    }
    if path == "/api/curator" {
        return json_reply(405, &json!({ "error": "Use POST" }));
    }
    if method != "GET" {
        return json_reply(405, &json!({ "error": "Use GET" }));
    }
    match path {
        "/api/ask" => writing::answer(wiki_dir, query, entry),
        "/api/asks" => writing::questions(wiki_dir, query, entry),
        "/api/pages" | "/api/page" | "/api/revision" | "/api/note" => library::get(wiki_dir, path, query, caller),
        "/api/search" => {
            let q = take_chars(&param(query, "q").unwrap_or_default(), 200);
            let scope = param(query, "scope").filter(|s| ["all", "pages", "log", "notes"].contains(&s.as_str())).unwrap_or_else(|| "all".into());
            let limit = int_param(param(query, "limit"), 20, 1, 50);
            let date = |k: &str| param(query, k).filter(|d| DATE_RE.is_match(d));
            let filters = xenolith_core::search::Filters { since: date("since"), until: date("until"), app: param(query, "app").filter(|a| !a.trim().is_empty()), cite_sections: false };
            let results: Vec<Value> =
                if q.trim().is_empty() { vec![] } else { xenolith_core::search::search(wiki_dir, &q, &scope, limit, &filters).unwrap_or_default().iter().map(hit_json).collect() };
            json_reply(200, &json!({ "query": q, "terms": wiki::tokenize(&q), "results": results }))
        }
        "/api/reflection" => json_reply(200, &xenolith_core::reflection::report(&AppPaths::current(), wiki_dir, param(query, "session"))),
        "/api/worker-projects" => json_reply(200, &json!({"projects":xenolith_core::spaces::list(wiki_dir).iter().filter(|s|s.kind=="project").map(ToString::to_string).collect::<Vec<_>>()})),
        "/api/activity" => {
            let days = int_param(param(query, "days"), 14, 1, 90);
            let max = int_param(param(query, "max"), 200, 1, 1000) as usize;
            json_reply(200, &json!({ "days": log_days(wiki_dir, days, max) }))
        }
        "/api/log" => {
            let date = param(query, "date").unwrap_or_default();
            if !DATE_RE.is_match(&date) {
                return json_reply(400, &json!({ "error": "date: YYYY-MM-DD" }));
            }
            match wiki::read_log_day(wiki_dir, &date) {
                Some(text) => json_reply(200, &json!({ "date": date, "entries": parse_log_day(&date, &text) })),
                None => json_reply(404, &json!({ "error": format!("No log for {date}") })),
            }
        }
        "/api/held" => review::list(wiki_dir, query),
        "/api/settings" => settings::get(st, wiki_dir),
        "/api/models" => json_reply(200, &xenolith_core::models::overview(wiki_dir, &st.config)),
        "/api/cleanup-preview" => settings::preview(query),
        "/api/inbox" => review::inbox(wiki_dir, query),
        _ => json_reply(404, &json!({ "error": "Not found" })),
    }
}

fn json_body(req: &Request) -> Value {
    read_body(req).ok().and_then(|b| serde_json::from_str(&b).ok()).unwrap_or(Value::Null)
}

fn post(app: &App, st: &State, req: &Request, wiki_dir: &Path, path: &str, caller: Caller, entry: &mut Entry) -> Reply {
    // Approval changes require the owner. Use the same parsed value for the check and the write.
    let settings_body = if path == "/api/settings" { json_body(req) } else { Value::Null };
    let owner_only = match path {
        "/api/held" | "/api/revert" => Some(("Deciding a change", ", or run `xenolith held` in a terminal")),
        "/api/forget" => Some(("Forgetting", ", or run `xenolith forget` in a terminal")),
        "/api/note" => Some(("A note from you", "")),
        "/api/spaces/bind" => Some(("Binding a space", ", or run `xenolith spaces bind` in a terminal")),
        "/api/upgrade/run" => Some(("Running the upgrade", ", or run `xenolith upgrade --run` in a terminal")),
        "/api/tokens" => Some(("Making a token", ", or run `xenolith token create` in a terminal")),
        "/api/sync/invite" => Some(("Inviting another Xenolith", ", or run `xenolith invite` in a terminal")),
        "/api/sync/join" => Some(("Joining another Xenolith's spaces", ", or run `xenolith join` in a terminal")),
        "/api/sync/grant" => Some(("Keeping XenoNet's grant", ", or run `xenolith sync grant` in a terminal")),
        "/api/spaces/draft" => Some(("Drafting a space's entry", ", or run `xenolith spaces draft` in a terminal")),
        "/api/spaces/sequence" => Some(("Appending a space's entry", ", or run `xenolith spaces sequence` in a terminal")),
        "/api/settings" if settings_body.get("approvals").is_some() => Some(("Changing approvals", "")),
        _ => None,
    };
    if let Some((what, hint)) = owner_only {
        if !matches!(caller, Caller::Owner(_)) {
            return refuse(caller, None, what, hint, entry);
        }
    } else {
        let need = if matches!(path, "/api/ask" | "/api/ask/cancel") { Level::Read } else { Level::Admin };
        if !caller.may(need) {
            return refuse(caller, Some(need), "This", "", entry);
        }
    }
    let by = decider(caller);
    match path {
        "/api/reflection" => settings::guidance(app, req, by),
        "/api/curator" => settings::curator(wiki_dir, req, entry),
        "/api/agents" => settings::agents(wiki_dir, entry),
        "/api/settings" => settings::save(st, wiki_dir, &settings_body, by, entry),
        "/api/models" => settings::models(st, wiki_dir, &json_body(req), entry),
        "/api/forget" => review::forget(app, wiki_dir, &json_body(req), by, entry),
        "/api/held" | "/api/revert" => review::decide(app, wiki_dir, path, &json_body(req), by, entry),
        "/api/tokens" => sharing::token(app, &json_body(req), by, entry),
        "/api/spaces/bind" => sharing::bind(app, wiki_dir, &json_body(req), by, entry),
        "/api/sync/grant" => sharing::grant(app, &json_body(req), by, entry),
        "/api/spaces/draft" => sharing::draft(app, &json_body(req), entry),
        "/api/spaces/sequence" => sharing::sequence(app, wiki_dir, &json_body(req), by, entry),
        "/api/sync/invite" => sharing::invite(app, &json_body(req), by, entry),
        "/api/sync/join" => sharing::join(app, &json_body(req), by, entry),
        "/api/upgrade/run" => sharing::upgrade(app, wiki_dir, by, entry),
        "/api/note" => writing::note(wiki_dir, req, by, entry),
        "/api/ask" | "/api/ask/cancel" => writing::ask(wiki_dir, path, req, entry),
        _ => json_reply(405, &json!({ "error": "Use GET" })),
    }
}
