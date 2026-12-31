//! Claude Code sends native hook calls and ordinary tool calls on one
//! stdio connection. Keep the former local, even while HTTPS is busy.
use super::{Remote, Role, Router};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use xenolith_core::text::hash_text;

pub(in crate::remote) const HOOK: &str = "xenolith_pre_tool_use";
const PREFIX: &str = "mcp__plugin_xenolith_xenolith__";
pub(in crate::remote) const TTL: Duration = Duration::from_secs(30);
pub(in crate::remote) const MAX_PENDING: usize = 128;

#[derive(Default)]
struct Pending(HashMap<String, (Instant, String, Role)>);

fn field<'a>(obj: &'a Value, name: &str) -> Option<&'a str> {
    obj[name].as_str().filter(|s| s.len() <= 256 && !s.contains("${"))
}

impl Pending {
    // The native hook passes only event metadata. A model invocation has
    // claudecode/toolUseId in _meta and cannot register its own role.
    fn register(&mut self, p: &Value) -> Option<()> {
        if p.get("_meta").is_some() {
            return None;
        }
        let a = &p["arguments"];
        let id = field(a, "tool_use_id")?;
        let session = field(a, "session_id")?;
        let tool = field(a, "tool_name")?.strip_prefix(PREFIX)?;
        if a["hook_event_name"] != "PreToolUse" || id.is_empty() || session.is_empty() || !matches!(tool, "context_start" | "context_search" | "context_read" | "context_log" | "context_upsert_page") {
            return None;
        }
        let agent = field(a, "agent_id")?;
        let kind = field(a, "agent_type")?;
        if agent.is_empty() && !kind.is_empty() {
            return None;
        }
        let worker = !agent.is_empty();
        let key = if worker { agent } else { session };
        let role = Role { worker, key: hash_text(key, 24), tree: hash_text(session, 24) };
        self.0.retain(|_, (t, _, _)| t.elapsed() < TTL);
        if self.0.len() >= MAX_PENDING || self.0.contains_key(id) {
            return None;
        }
        self.0.insert(id.to_owned(), (Instant::now(), tool.to_owned(), role));
        Some(())
    }

    fn take(&mut self, p: &Value) -> Option<Role> {
        let (time, tool, role) = self.0.remove(p["_meta"]["claudecode/toolUseId"].as_str()?)?;
        (time.elapsed() < TTL && p["name"] == tool).then_some(role)
    }
}

fn send(out: &Value) -> Option<()> {
    writeln!(std::io::stdout().lock(), "{out}").ok()
}

fn hook_result(ok: bool) -> Value {
    let out = if ok { json!({}) } else { json!({"decision":"block","reason":"Xenolith could not verify the caller."}) };
    json!({"content":[{"type":"text","text":out.to_string()}]})
}

/// `command_hooks`: also take the roles that the plugin's command hook (`xenolith hook role`) records,
/// for a plugin that doesn't call this connection from its hook.
pub(in crate::remote) fn serve(remote: Remote, lines: crate::remote::Messages, command_hooks: bool) -> Option<()> {
    let mut pending = Pending::default();
    let mut ready = false;
    let mut router = Router::new(remote);
    // The network worker owns the credentials and lease cache. Never queue
    // the hook behind a slow request or send its arguments to the service.
    let (tx, rx) = sync_channel::<(Value, Option<Role>)>(32);
    let worker = std::thread::spawn(move || {
        for (request, caller) in rx {
            send(&router.answer(&request, caller))?;
        }
        Some(())
    });
    for d in lines {
        let Some(id) = d.get("id") else { continue };
        let p = &d["params"];
        let mut caller = None;
        match d["method"].as_str()? {
            "initialize" if !ready && p["clientInfo"]["name"] == "claude-code" => ready = true,
            "initialize" => return None,
            _ if !ready => return None,
            "tools/call" if p["name"] == HOOK => {
                let result = hook_result(pending.register(p).is_some());
                send(&json!({"jsonrpc":"2.0","id":id,"result":result}))?;
                continue;
            }
            "tools/call" => {
                caller = pending.take(p);
                if caller.is_none() && !command_hooks {
                    send(&super::refused(&d))?;
                    continue;
                }
            }
            _ => {}
        }
        let request_id = id.clone();
        if tx.try_send((d, caller)).is_err() {
            send(&json!({"jsonrpc":"2.0","id":request_id,"error":{"code":-32603,"message":"Xenolith client busy"}}))?;
        }
    }
    drop(tx);
    worker.join().ok()?
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event() -> Value {
        json!({"arguments":{"tool_use_id":"id","session_id":"session","hook_event_name":"PreToolUse","agent_id":"","agent_type":"","tool_name":format!("{PREFIX}context_search")}})
    }

    #[test]
    fn binds_one_call_to_a_tool_and_connection() {
        let mut pending = Pending::default();
        let mut hook = event();
        let call = json!({"name":"context_search","_meta":{"claudecode/toolUseId":"id"}});
        assert!(pending.register(&hook).is_some());
        assert!(pending.register(&hook).is_none());
        assert!(Pending::default().take(&call).is_none());
        assert!(!pending.take(&call).unwrap().worker);
        assert!(pending.take(&call).is_none());
        hook["arguments"]["agent_id"] = json!("child");
        pending.register(&hook).unwrap();
        assert!(pending.take(&call).unwrap().worker);
        pending.register(&hook).unwrap();
        let mut wrong = call.clone();
        wrong["name"] = json!("context_log");
        assert!(pending.take(&wrong).is_none());
        assert!(pending.take(&call).is_none());
        pending.register(&hook).unwrap();
        pending.0.get_mut("id").unwrap().0 -= TTL;
        assert!(pending.take(&call).is_none());
    }
    #[test]
    fn ordinary_tools_and_ambiguous_workers_cannot_register() {
        let mut pending = Pending::default();
        let mut v = event();
        v["_meta"] = json!({"claudecode/toolUseId":"forged"});
        assert!(pending.register(&v).is_none());
        v = event();
        v["arguments"]["agent_type"] = json!("worker");
        assert!(pending.register(&v).is_none());
        v = event();
        v["arguments"].as_object_mut().unwrap().remove("agent_id");
        assert!(pending.register(&v).is_none());
        assert!(pending.0.is_empty());
    }
}
