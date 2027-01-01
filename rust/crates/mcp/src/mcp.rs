//! The MCP side of the server: state, the five tools, JSON-RPC message handling.
//! The tools are defined once, in mcp/tools.json (curated writes, the default). With writes "direct"
//! two of them do something else, so they read differently: mcp/tools-direct-text.json replaces
//! only their title and description.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use xenolith_core::access::{self, Level, Policy, Principal};
use xenolith_core::audit;
use xenolith_core::lock::cleanup_locks;
use xenolith_core::paths::{AppPaths, Env};
use xenolith_core::reqlog::{RequestLog, clip, clip_str, new_request_id, summarize_args};
use xenolith_core::spaces::{self, SpaceId};
use xenolith_core::text::{local_iso, now, now_ms};
use xenolith_core::wiki::{self, Error};

mod read;
mod write;

pub const SUPPORTED_VERSIONS: [&str; 5] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05", "2024-10-07"];
const ASK_TOOLS: [&str; 2] = ["context_search", "context_read"];
const TOOLS: &str = include_str!("mcp/tools.json");
const TOOLS_DIRECT_TEXT: &str = include_str!("mcp/tools-direct-text.json");

pub fn log(msg: &str) {
    eprintln!("[xenolith {}] {msg}", chrono_utc_iso());
}

fn chrono_utc_iso() -> String {
    let n = now();
    n.with_timezone(&chrono::Utc).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

#[derive(Clone)]
pub struct State {
    pub wiki_dir: Option<PathBuf>,
    pub setup_error: Option<String>,
    pub config: Value,
    pub curated: bool,
    pub read_only: bool,
}

pub fn env() -> Env {
    xenolith_core::paths::process_env()
}

pub fn setup() -> State {
    let env = env();
    let mut st = State { wiki_dir: None, setup_error: None, config: json!({}), curated: true, read_only: false };
    st.config = wiki::read_config(&env).unwrap_or_else(|_| json!({}));
    xenolith_core::embed::configure(&st.config);
    let mode = env.get("XENOLITH_WRITE_MODE").cloned().or_else(|| st.config.get("writeMode").and_then(Value::as_str).map(String::from));
    st.curated = mode.as_deref() != Some("direct");
    let r = (|| -> wiki::Result<PathBuf> {
        let (dir, _) = wiki::resolve_wiki_dir(&env)?;
        // Set up as 2.0 opens it: a folder it makes itself counts as upgraded (upgrade.rs).
        xenolith_core::upgrade::open_folder(&AppPaths::from_env(&env), &dir)?;
        cleanup_locks(&dir);
        wiki::with_lock(&dir, || wiki::refresh_index(&dir, None).map(|_| ()))?;
        Ok(dir)
    })();
    match r {
        Ok(d) => st.wiki_dir = Some(d),
        Err(e) => {
            log(&format!("setup failed: {e}"));
            st.setup_error = Some(e.to_string());
            st.wiki_dir = wiki::resolve_wiki_dir(&env).ok().map(|(d, _)| d);
        }
    }
    st
}

/// setup() for --read-only: resolves the wiki and writes nothing.
pub fn setup_read_only() -> State {
    let env = env();
    let mut st = State { wiki_dir: None, setup_error: None, config: json!({}), curated: true, read_only: true };
    st.config = wiki::read_config(&env).unwrap_or_else(|_| json!({}));
    xenolith_core::embed::configure(&st.config);
    match wiki::resolve_wiki_dir(&env) {
        Ok((d, _)) if d.exists() => st.wiki_dir = Some(d),
        Ok((d, _)) => {
            let m = format!("There is no shared context folder at {}.", wiki::disp(&d));
            log(&format!("setup failed: {m}"));
            st.setup_error = Some(m);
        }
        Err(e) => {
            log(&format!("setup failed: {e}"));
            st.setup_error = Some(e.to_string());
        }
    }
    st
}

pub fn open_request_log(proc_name: &str, config: &Value) -> RequestLog {
    let days = config.get("logs").and_then(|l| l.get("retentionDays")).and_then(Value::as_i64).filter(|d| *d > 0).unwrap_or(30);
    RequestLog::new(&AppPaths::current().log_dir, proc_name, days)
}

fn lead_in(wiki_dir: &str, curated: bool) -> String {
    let writes = if curated {
        "Tell it what happened with context_log (and context_upsert_page for page content): a curator agent organizes notes into pages, so hand over the facts and skip the formatting."
    } else {
        "Record decisions, outcomes, preferences, facts and follow-ups worth keeping with context_log, and keep topic pages current with context_upsert_page."
    };
    format!(
        "Xenolith shares the user's decisions, preferences and project history across connected apps and machines (folder: {wiki_dir}). Call context_start once at the beginning of a conversation, before your first substantive reply: it returns the rules to follow and what there is. Before asking the user for context they may have given before, call context_search. {writes} Never store secrets."
    )
}

/// The instructions a client gets at initialize: what this is and the calls to make, in few words. The
/// protocol comes with context_start. (It used to be here too: 5,900 characters, of which Claude Code
/// keeps the first 4,096, so its last rules never arrived and the others arrived twice.) A token's
/// holder may be elsewhere: it sees no folder of this machine's, only that the wiki is Xenolith's.
pub fn instructions_for(st: &State, who: &Principal) -> String {
    let dir = match who {
        Principal::Local => st.wiki_dir.as_ref().map(|d| wiki::disp(d)).unwrap_or_else(|| "~/Xenolith".into()),
        Principal::Token { .. } => "shared through Xenolith".into(),
    };
    if st.read_only {
        return format!("Read-only access to this user's shared context ({dir}): context_search finds pages, log entries and notes not yet filed; context_read opens one.");
    }
    lead_in(&dir, st.curated)
}

pub fn tool_list(curated: bool) -> Vec<Value> {
    let mut all: Vec<Value> = serde_json::from_str(TOOLS).unwrap_or_default();
    if !curated {
        let text: Value = serde_json::from_str(TOOLS_DIRECT_TEXT).unwrap_or_default();
        for t in &mut all {
            if let Some(o) = text[t["name"].as_str().unwrap_or("")].as_object() {
                for (k, v) in o {
                    t[k] = v.clone();
                }
            }
        }
    }
    all
}

fn worker(p: &Principal) -> bool {
    matches!(p,Principal::Token{subject,..} if subject.starts_with("client:worker-"))
}
fn available(st: &State, p: &Principal) -> Vec<Value> {
    let mut list = tools(st);
    if worker(p) {
        list.retain(|tool| matches!(tool["name"].as_str(), Some("context_start" | "context_search" | "context_read")));
    }
    list
}
pub fn tools(st: &State) -> Vec<Value> {
    tool_list(st.curated).into_iter().filter(|t| !st.read_only || ASK_TOOLS.contains(&t["name"].as_str().unwrap_or(""))).collect()
}

/// Per-connection (stdio) or per-request (HTTP) context.
pub struct Ctx<'a> {
    pub session: Option<String>,
    pub tree: Option<String>,
    pub setup_ms: u64,
    pub transport: &'a str,
    pub rid: Option<String>,
    pub client: String,
    pub reqlog: &'a RequestLog,
    pub on_error: Option<&'a (dyn Fn(&str) + Sync)>,
    /// Who is asking: an enrolled client, the owner or a grant holder.
    pub principal: Principal,
    /// Set when a call needed a level the token's scopes never reach: over HTTP that is a 403
    /// with insufficient_scope, so the client can ask for more (MCP's scope step-up).
    pub scope_needed: Mutex<Option<String>>,
}

impl<'a> Ctx<'a> {
    pub fn new(transport: &'a str, rid: Option<String>, client: String, reqlog: &'a RequestLog, on_error: Option<&'a (dyn Fn(&str) + Sync)>, principal: Principal) -> Self {
        Ctx { tree: None, setup_ms: 0, session: None, transport, rid, client, reqlog, on_error, principal, scope_needed: Mutex::new(None) }
    }
}

// ---------------------------------------------------------------- spaces and access

/// The level a call needs: reads read, a note or an appended page appends, a replaced page writes.
pub fn needed_level(name: &str, args: &Value) -> Level {
    match name {
        "context_log" => Level::Append,
        "context_upsert_page" if args.get("mode").and_then(Value::as_str) == Some("replace") => Level::Write,
        "context_upsert_page" => Level::Append,
        _ => Level::Read,
    }
}

/// The same answer for a space that doesn't exist and one the caller may not use, so a token
/// can't learn which spaces exist.
fn no_space(id: &SpaceId, need: Level) -> Error {
    Error::Wiki(format!("Refused: no space \"{id}\" that you can {}.", need.as_str()))
}

/// A call's space when it names none: this machine's default space (config.json's `defaultSpace`,
/// read now, so a change needs no restart) when the caller may use it; see
/// `Policy::space_for_unnamed` for the rest.
fn default_space(root: &Path, policy: &Policy, who: &Principal, need: Level, now: i64) -> Option<SpaceId> {
    policy.space_for_unnamed(who, need, now, root, &spaces::default_here(root))
}

/// The space a call works in, after the access check (deny by default): its id and folder. You
/// start a space by writing to it; a token needs admin there to do the same.
/// The third value is whether the call named no space, so this machine's default (or machine:local)
/// chose it.
pub fn open_space(st: &State, ctx: &Ctx, root: &Path, args: &Value, need: Level) -> Result<(SpaceId, PathBuf, bool), Error> {
    let paths = AppPaths::current();
    let policy = access::load(&paths);
    let now = now_ms();
    // Every refusal goes in the audit chain: who, where, what for and why (never the call's text).
    let refuse = |space: Option<&SpaceId>, why: &str, e: Error| {
        audit::best_effort(
            &paths,
            "refused",
            &ctx.principal.name(),
            vec![("space", space.map(|s| json!(s.to_string())).unwrap_or(Value::Null)), ("need", json!(need.as_str())), ("why", json!(why)), ("transport", json!(ctx.transport))],
        );
        e
    };
    let Some(who) = policy.current(&ctx.principal, now) else {
        return Err(refuse(None, "revoked", Error::Wiki("Refused: this token has been revoked or has expired. Ask the user for a new one.".into())));
    };
    let who = &who;
    if Policy::scope_ceiling(who).is_none_or(|c| c < need) {
        *ctx.scope_needed.lock().unwrap() = Some(format!("ctx:{}", need.as_str()));
        return Err(refuse(None, "scope", Error::Wiki(format!("Refused: this token's scopes don't include ctx:{}. Ask the user for a token that does.", need.as_str()))));
    }
    let named = opt_s(args, "space").filter(|s| !s.trim().is_empty());
    let unnamed = named.is_none();
    let id = match named {
        Some(s) => SpaceId::parse(&s)?,
        None => default_space(root, &policy, who, need, now).ok_or_else(|| {
            refuse(
                None,
                "no space",
                match who {
                    Principal::Local => Error::Wiki(format!("Refused: you may not {} in any space (access.json says \"local\": \"none\").", need.as_str())),
                    Principal::Token { .. } => Error::Wiki(format!("Refused: no space that this token can {}. Ask the user to grant it one.", need.as_str())),
                },
            )
        })?,
    };
    if !policy.allows(who, &id, need, now) {
        return Err(refuse(Some(&id), "not granted", no_space(&id, need)));
    }
    if spaces::exists(root, &id) {
        return Ok((id.clone(), spaces::space_dir(root, &id), unnamed));
    }
    if unnamed {
        // The folder of a space chosen by default went away since it was chosen: never start it
        // from the default. The call goes to machine:local, which is always there.
        let local = SpaceId::local();
        if policy.allows(who, &local, need, now) {
            return Ok((local, root.to_path_buf(), true));
        }
        return Err(refuse(Some(&id), "no space", no_space(&id, need)));
    }
    if need >= Level::Append && !st.read_only && policy.allows(who, &id, Level::Admin, now) {
        let dir = spaces::create(root, &id)?;
        audit::best_effort(&paths, "space", &who.name(), vec![("space", json!(id.to_string())), ("event", json!("created"))]);
        return Ok((id, dir, false));
    }
    Err(match who {
        Principal::Local => Error::Wiki(format!("No space \"{id}\" yet. Logging a note to it starts it.")),
        Principal::Token { .. } => no_space(&id, need),
    })
}

// ---------------------------------------------------------------- argument validation (the zod schemas)

fn type_name(v: Option<&Value>) -> &'static str {
    match v {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

/// Checks `args` against a tool's inputSchema; returns zod-like messages.
fn validate(schema: &Value, args: &Value) -> Vec<String> {
    let mut problems = vec![];
    let empty = Map::new();
    let obj = match args {
        Value::Object(o) => o,
        Value::Null => &empty,
        other => return vec![format!("Invalid input: expected object, received {}", type_name(Some(other)))],
    };
    let props = schema.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
    let required: Vec<&str> = schema.get("required").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    for (name, spec) in &props {
        let v = obj.get(name);
        if v.is_none() || v == Some(&Value::Null) && !required.contains(&name.as_str()) {
            if required.contains(&name.as_str()) {
                problems.push(format!("Invalid input: expected {}, received undefined at {name}", spec["type"].as_str().unwrap_or("value")));
            }
            continue;
        }
        let v = v.unwrap();
        let want = spec["type"].as_str().unwrap_or("");
        let ok = match want {
            "string" => v.is_string(),
            "integer" => v.as_f64().is_some_and(|f| f.fract() == 0.0),
            "number" => v.is_number(),
            "array" => v.as_array().is_some_and(|a| {
                let item = spec["items"]["type"].as_str().unwrap_or("");
                item != "string" || a.iter().all(Value::is_string)
            }),
            "boolean" => v.is_boolean(),
            _ => true,
        };
        if !ok {
            let want_label = if want == "integer" && v.is_number() { "int".to_string() } else { want.to_string() };
            problems.push(format!("Invalid input: expected {want_label}, received {} at {name}", type_name(Some(v))));
            continue;
        }
        if let Some(options) = spec.get("enum").and_then(Value::as_array).filter(|o| !o.contains(v)) {
            let list = options.iter().map(|o| o.to_string()).collect::<Vec<_>>().join("|");
            problems.push(format!("Invalid option: expected one of {list} at {name}"));
        }
        if let Some(p) = spec.get("pattern").and_then(Value::as_str).filter(|p| v.as_str().is_some_and(|s| !regex::Regex::new(p).is_ok_and(|re| re.is_match(s)))) {
            problems.push(format!("Invalid string: must match pattern /{p}/ at {name}"));
        }
        if let Some(n) = v.as_f64() {
            if let Some(min) = spec.get("minimum").and_then(Value::as_f64).filter(|m| n < *m) {
                problems.push(format!("Too small: expected number to be >={} at {name}", wiki::js_number(min)));
            }
            if let Some(max) = spec.get("maximum").and_then(Value::as_f64).filter(|m| n > *m) {
                problems.push(format!("Too big: expected number to be <={} at {name}", wiki::js_number(max)));
            }
        }
    }
    problems
}

fn text_result(text: String, is_error: bool) -> Value {
    let mut r = json!({ "content": [{ "type": "text", "text": text }] });
    if is_error {
        r["isError"] = Value::Bool(true);
    }
    r
}

fn s(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn opt_s(args: &Value, k: &str) -> Option<String> {
    args.get(k).and_then(Value::as_str).map(String::from)
}

/// Operations borrow the directory selected by open_space for this call.
struct AuthorizedCall<'a> {
    st: &'a State,
    ctx: &'a Ctx<'a>,
    args: &'a Value,
    root: &'a Path,
    dir: &'a Path,
    space: &'a SpaceId,
    automatic: bool,
}

/// Carry audit and session data separately from the text sent to the client.
struct ToolOutput {
    text: String,
    hits: Option<usize>,
    note: Option<String>,
    duplicate: bool,
}

impl ToolOutput {
    fn text(text: String) -> Self {
        Self { text, hits: None, note: None, duplicate: false }
    }
}

/// Runs a listed tool and returns failures as isError results.
pub fn call_tool(st: &State, ctx: &Ctx, name: &str, args: &Value) -> Value {
    // Only broker searches can select private history. Authorize them as local-space reads.
    let history = if name == "context_search" {
        args["space"]
            .as_str()
            .and_then(|s| s.strip_prefix("history:"))
            .filter(|s| s.len() == 48 && s.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(&ctx.principal, Principal::Token { subject, .. } if subject.starts_with("client:broker-")))
    } else {
        None
    };
    let mut private;
    let args = if history.is_some() {
        private = args.clone();
        private["space"] = json!("machine:local");
        &private
    } else {
        args
    };
    let list = available(st, &ctx.principal);
    let Some(def) = list.iter().find(|t| t["name"] == name) else {
        return text_result(format!("MCP error -32602: Tool {name} not found"), true);
    };
    let problems = validate(&def["inputSchema"], args);
    if !problems.is_empty() {
        return text_result(format!("MCP error -32602: Input validation error: Invalid arguments for tool {name}: {}", problems.join("; ")), true);
    }
    let t0 = std::time::Instant::now();
    let mut used_space: Option<String> = None;
    let outcome: wiki::Result<ToolOutput> = (|| {
        let Some(root) = st.wiki_dir.as_ref().filter(|_| st.setup_error.is_none()) else {
            return Err(Error::Wiki(st.setup_error.clone().unwrap_or_else(|| "The shared context folder could not be found.".into())));
        };
        let (space, dir, by_default) = open_space(st, ctx, root, args, needed_level(name, args))?;
        used_space = Some(space.to_string());
        let automatic = matches!(&ctx.principal, Principal::Token { subject, .. } if subject.starts_with("client:worker-auto-") || subject.starts_with("client:filing-auto-"));
        let call = AuthorizedCall { st, ctx, args, root, dir: &dir, space: &space, automatic };
        match name {
            "context_start" => call.start(by_default),
            "context_search" => call.search(history),
            "context_read" => call.read(),
            "context_log" => call.log(),
            "context_upsert_page" => call.upsert_page(),
            _ => Err(Error::Wiki(format!("Tool {name} not found"))),
        }
    })();
    finish(ctx, name, args, t0, used_space, outcome)
}

fn finish(ctx: &Ctx, name: &str, args: &Value, t0: std::time::Instant, used_space: Option<String>, outcome: wiki::Result<ToolOutput>) -> Value {
    // Every write goes in the audit chain: who, which space, which note, and a hash of the text.
    if let (Ok(output), Some(space)) = (&outcome, &used_space)
        && needed_level(name, args) >= Level::Append
    {
        let content = format!("{}\n{}", s(args, "title"), if name == "context_log" { s(args, "body") } else { s(args, "content") });
        audit::best_effort(
            &AppPaths::current(),
            "write",
            &ctx.principal.name(),
            vec![
                ("space", json!(space)),
                ("tool", json!(name)),
                ("note", json!(output.note)),
                ("duplicate", if output.duplicate { json!(true) } else { Value::Null }),
                ("content", json!(audit::content_hash(&content))),
                ("transport", json!(ctx.transport)),
            ],
        );
    }
    let (output, is_error, result) = match outcome {
        Ok(t) => (t, false, "ok"),
        Err(Error::Wiki(m)) => {
            let r = if m.starts_with("Refused") { "refused" } else { "rejected" };
            (ToolOutput::text(m), true, r)
        }
        Err(e) => {
            let m = format!("xenolith error: {e}");
            log(&m);
            if let Some(f) = ctx.on_error {
                f(&m);
            }
            (ToolOutput::text(m), true, "error")
        }
    };
    let ToolOutput { text, note, hits, duplicate } = output;
    ctx.reqlog.write(vec![
        ("kind", json!("tool")),
        ("session", ctx.session.as_ref().map(|id| json!(xenolith_core::text::hash_text(&format!("{}:{id}", ctx.principal.name()), 24))).unwrap_or_default()),
        ("tree", json!(ctx.tree)),
        ("setupMs", json!(ctx.setup_ms)),
        (
            "lookup",
            if name == "context_search" { ctx.tree.as_ref().map(|tree| json!(xenolith_core::text::hash_text(&format!("{tree}:{used_space:?}:{args}"), 24))).unwrap_or_default() } else { Value::Null },
        ),
        ("worker", if worker(&ctx.principal) { json!(true) } else { Value::Null }),
        ("duplicate", if duplicate { json!(true) } else { Value::Null }),
        ("rid", json!(ctx.rid.clone().unwrap_or_else(new_request_id))),
        ("transport", json!(ctx.transport)),
        ("client", json!(clip_str(&ctx.client, 80))),
        ("app", clip(args.get("app").unwrap_or(&Value::Null), 40).map(Value::String).unwrap_or(Value::Null)),
        ("ask", std::env::var("XENOLITH_ASK").ok().filter(|s| !s.is_empty()).map(Value::String).unwrap_or(Value::Null)),
        ("tool", json!(name)),
        ("space", used_space.map(Value::String).unwrap_or(Value::Null)),
        ("who", if ctx.principal == Principal::Local { Value::Null } else { json!(ctx.principal.name()) }),
        ("args", if worker(&ctx.principal) { Value::Null } else { summarize_args(args).unwrap_or(Value::Null) }),
        ("ms", json!(t0.elapsed().as_millis() as i64)),
        // How many results a search had, and how much text went back: what the context costs a session.
        ("note", json!(note)),
        ("hits", json!(hits)),
        ("chars", json!(text.chars().count())),
        ("result", json!(result)),
        ("error", if is_error { Value::String(clip_str(&text, 300)) } else { Value::Null }),
    ]);
    text_result(text, is_error)
}

// ---------------------------------------------------------------- JSON-RPC

pub fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

pub fn is_request(m: &Value) -> bool {
    m.get("method").is_some() && m.get("id").is_some_and(|i| !i.is_null())
}

/// A JSON-RPC message the SDK accepts: request, notification or response.
pub fn valid_message(m: &Value) -> bool {
    let Some(o) = m.as_object() else { return false };
    if o.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return false;
    }
    if let Some(method) = o.get("method") {
        return method.is_string() && o.get("id").is_none_or(|i| i.is_string() || i.is_number());
    }
    o.get("id").is_some() && (o.contains_key("result") || o.contains_key("error"))
}

/// Handles one message; returns the response for requests. `initialized`: called on notifications/initialized.
pub fn handle(st: &State, ctx: &Ctx, msg: &Value, client_info: &Mutex<Option<String>>) -> Option<Value> {
    let method = msg.get("method").and_then(Value::as_str)?;
    let id = msg.get("id").cloned();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let id = id?; // notifications get no response
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = if SUPPORTED_VERSIONS.contains(&asked) { asked } else { SUPPORTED_VERSIONS[0] };
            if let Some(ci) = params.get("clientInfo") {
                let name = ci.get("name").and_then(Value::as_str).unwrap_or("");
                let v = ci.get("version").and_then(Value::as_str).unwrap_or("");
                *client_info.lock().unwrap() = Some(format!("{name} {v}").trim().to_string());
            }
            // Pages as resources and the start prompt (resources.rs); subscribing needs a connection
            // that lasts, which stateless HTTP doesn't have. The read-only server (Ask) offers tools only.
            let mut capabilities = json!({ "tools": { "listChanged": true } });
            if !st.read_only {
                let live = ctx.transport == "stdio";
                capabilities["resources"] = json!({ "subscribe": live, "listChanged": live });
                capabilities["prompts"] = json!({ "listChanged": false });
            }
            json!({
                "protocolVersion": version,
                "capabilities": capabilities,
                "serverInfo": { "name": "xenolith", "title": "Xenolith", "version": xenolith_core::VERSION },
                "instructions": if worker(&ctx.principal){"Read only the assigned project. Return findings to the parent session. Only the parent should save durable outcomes.".to_string()}else{instructions_for(st, &ctx.principal)},
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": available(st,&ctx.principal) }),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            call_tool(st, ctx, name, params.get("arguments").unwrap_or(&Value::Null))
        }
        m @ ("resources/list" | "resources/templates/list" | "resources/read" | "prompts/list" | "prompts/get") if !st.read_only => {
            let r = match m {
                "resources/list" => crate::resources::list(st, ctx, &params),
                "resources/templates/list" => Ok(crate::resources::templates()),
                "resources/read" => crate::resources::read(st, ctx, &params),
                "prompts/list" => Ok(crate::resources::prompts_list()),
                _ => crate::resources::prompt_get(st, ctx, &params),
            };
            match r {
                Ok(v) => v,
                Err((code, message)) => return Some(rpc_error(id, code, &message)),
            }
        }
        _ => return Some(rpc_error(id, -32601, "Method not found")),
    };
    Some(json!({ "result": result, "jsonrpc": "2.0", "id": id }))
}

pub fn now_iso() -> String {
    local_iso(&now())
}

#[cfg(test)]
mod tool_tests {
    use super::*;

    #[test]
    fn one_tool_list_with_the_direct_texts_and_the_core_sources() {
        let (curated, direct) = (tool_list(true), tool_list(false));
        assert_eq!(curated.len(), 5);
        let text: Value = serde_json::from_str(TOOLS_DIRECT_TEXT).unwrap();
        for (name, o) in text.as_object().unwrap() {
            assert!(curated.iter().any(|t| t["name"] == *name), "tools-direct-text.json names {name}, which tools.json does not have");
            assert!(o.as_object().unwrap().keys().all(|k| k == "title" || k == "description"), "only titles and descriptions differ: {name}");
        }
        for (c, d) in curated.iter().zip(&direct) {
            assert_eq!(c["inputSchema"], d["inputSchema"], "{}", c["name"]);
        }
        // The `source` enum the tools offer is the list the inbox accepts.
        for t in curated.iter().filter(|t| !t["inputSchema"]["properties"]["source"].is_null()) {
            let offered: Vec<&str> = t["inputSchema"]["properties"]["source"]["enum"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
            assert_eq!(offered, xenolith_core::inbox::SOURCES, "{}: keep the source enum equal to xenolith_core::inbox::SOURCES", t["name"]);
        }
    }
}
