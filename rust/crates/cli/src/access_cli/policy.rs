//! Grants, tokens and the policy for enrolled local clients.

use super::{Command, fail, opened_root, owner_post};
use serde_json::{Value, json};
use xenolith_core::access::{self, GRANT_MS, Policy, format_scope, format_selector, parse_scope};
use xenolith_core::audit;
use xenolith_core::spaces::{self, SpaceId};
use xenolith_core::text::{from_ms, local_iso};

fn when(ms: i64) -> String {
    local_iso(&from_ms(ms))
}

/// A grant naming exactly one space also creates it so append-only subjects can use it.
fn named_space(scope: &access::Scope) -> Option<SpaceId> {
    let [(k, v)] = scope.selector.terms.as_slice() else { return None };
    if v.ends_with('*') {
        return None;
    }
    let kind = if k == "by" { "actor" } else { k.as_str() };
    SpaceId::parse(&format!("{kind}:{v}")).ok()
}

fn duration_ms(cmd: &Command<'_>) -> Option<i64> {
    let days = cmd.option("--days")?.parse::<f64>().unwrap_or_else(|_| fail("--days takes a number"));
    Some(((days * 86_400_000.0) as i64).clamp(60_000, 3650 * 86_400_000))
}

pub(super) fn grant(cmd: &Command<'_>, subject: &str, scope: &str) {
    let scope = parse_scope(scope).unwrap_or_else(|| fail(&format!("\"{scope}\" is not a scope: use ctx:<read|append|write|admin>[:<selector>], e.g. ctx:read:project:atlas")));
    let ms = duration_ms(cmd).unwrap_or(GRANT_MS);
    let g = access::update(&cmd.paths, |p| p.grant(subject, scope, ms, "you", cmd.now)).unwrap_or_else(|e| fail(&e.to_string()));
    audit::best_effort(&cmd.paths, "grant", "you", vec![("subject", json!(g.subject)), ("scope", json!(format_scope(&g.scope))), ("expiresAt", json!(g.expires_at))]);
    if let Some(id) = named_space(&g.scope).filter(|id| !id.is_local()) {
        spaces::create(&opened_root(&cmd.paths), &id).unwrap_or_else(|e| fail(&e.to_string()));
    }
    if cmd.json_out {
        println!("{}", json!({ "subject": g.subject, "scope": format_scope(&g.scope), "expiresAt": g.expires_at }));
    } else {
        println!("{} may now {} in {} until {}.", g.subject, g.scope.level.as_str(), format_selector(&g.scope.selector), when(g.expires_at));
    }
}

pub(super) fn revoke(cmd: &Command<'_>, subject: &str, scope: Option<&str>) {
    let scope = scope.map(|s| parse_scope(s).unwrap_or_else(|| fail(&format!("\"{s}\" is not a scope"))));
    let n = access::update(&cmd.paths, |p| Ok(p.revoke(subject, scope.as_ref()))).unwrap_or_else(|e| fail(&e.to_string()));
    audit::best_effort(&cmd.paths, "revoke", "you", vec![("subject", json!(subject)), ("scope", scope.as_ref().map(|s| json!(format_scope(s))).unwrap_or(Value::Null)), ("revoked", json!(n))]);
    if cmd.json_out {
        println!("{}", json!({ "revoked": n }));
    } else {
        println!("Revoked {n} grant(s) of {subject}.");
    }
}

pub(super) fn create_token(cmd: &Command<'_>, subject: &str) {
    let scopes = match cmd.option("--scope") {
        Some(text) => access::parse_scope_list(text).unwrap_or_else(|e| fail(&e.to_string())),
        // What the subject is granted now: the token asks for no more, and no less.
        None => {
            let p = access::load(&cmd.paths);
            let granted: Vec<access::Scope> = p.grants.into_iter().filter(|g| g.subject == subject && g.expires_at > cmd.now).map(|g| g.scope).collect();
            if granted.is_empty() {
                fail(&format!("{subject} has no grants, so a token would reach nothing. Grant it a scope first (xenolith grant), or pass --scope."));
            }
            granted
        }
    };
    let until = duration_ms(cmd).map(|ms| cmd.now + ms);
    let label = cmd.option("--label").unwrap_or("");
    // Only the running service mints: its token root lives in its memory alone.
    let body = json!({ "subject": subject, "scopes": scopes.iter().map(format_scope).collect::<Vec<_>>(), "label": label, "until": until });
    let made = owner_post("/api/tokens", &body, "no token");
    if cmd.json_out {
        println!("{made}");
    } else {
        println!("{}", made["token"].as_str().unwrap_or(""));
        eprintln!(
            "Token {} for {} ({}), until {}. It is shown once: give it to the agent as Authorization: Bearer, or as XENOLITH_TOKEN for a stdio server.",
            made["id"].as_str().unwrap_or(""),
            made["subject"].as_str().unwrap_or(""),
            made["scopes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
            when(made["expiresAt"].as_i64().unwrap_or(0))
        );
    }
}

pub(super) fn revoke_token(cmd: &Command<'_>, which: &str) {
    let gone = access::update(&cmd.paths, |p| Ok(p.revoke_token(which))).unwrap_or_else(|e| fail(&e.to_string()));
    // Their revocation ids, never a token.
    audit::best_effort(&cmd.paths, "token-revoked", "you", vec![("which", json!(which)), ("revocations", json!(gone))]);
    let n = gone.len();
    if cmd.json_out {
        println!("{}", json!({ "revoked": n }));
    } else {
        println!("Revoked {n} token(s).");
    }
    if n == 0 {
        std::process::exit(1)
    }
}

pub(super) fn set_local(cmd: &Command<'_>, level: &str) {
    // Permissions for an enrolled local client. HTTP always checks credentials.
    let want = match level.to_ascii_lowercase().as_str() {
        "none" => None,
        l => Some(access::Level::parse(l).unwrap_or_else(|| fail(&format!("\"{level}\" is not a level: use read, append, write, admin or none")))),
    };
    access::update(&cmd.paths, |p| {
        p.local = want;
        Ok(())
    })
    .unwrap_or_else(|e| fail(&e.to_string()));
    let shown = want.map_or("none", access::Level::as_str);
    audit::best_effort(&cmd.paths, "local", "you", vec![("level", json!(shown))]);
    if cmd.json_out {
        println!("{}", json!({ "local": shown }));
    } else if want.is_none() {
        println!("Local client access disabled. Use a scoped token.");
    } else {
        println!("Authenticated local clients now have {shown} access.");
    }
}

pub(super) fn show(cmd: &Command<'_>) {
    let p = access::load(&cmd.paths);
    if cmd.json_out {
        let mut v = p.to_json();
        for t in v["tokens"].as_array_mut().into_iter().flatten() {
            t["id"] = json!(access::handle_of(t["revocation"].as_str().unwrap_or("")));
        }
        if let Some(problem) = &p.problem {
            v["problem"] = json!(problem);
        }
        println!("{v}");
        return;
    }
    print_policy(&p, cmd.now);
}

fn print_policy(p: &Policy, now: i64) {
    if let Some(problem) = &p.problem {
        println!("! {problem}");
    }
    println!("Authenticated local clients: {}.", p.local.map_or("nothing (\"local\": \"none\")", |l| l.as_str()));
    if p.grants.is_empty() {
        println!("No grants: no token can reach any space.");
    }
    for g in &p.grants {
        let state = if g.expires_at <= now { "expired" } else { "until" };
        println!("grant  {:<24} {:<40} {state} {}", g.subject, format_scope(&g.scope), when(g.expires_at));
    }
    for t in &p.tokens {
        let scopes: Vec<String> = t.scopes.iter().map(format_scope).collect();
        let exp = format!("{} {}", if t.expires_at <= now { "expired" } else { "until" }, when(t.expires_at));
        println!("token  {} {:<24} {} {exp}{}", t.id, t.subject, scopes.join(" "), if t.label.is_empty() { String::new() } else { format!(" ({})", t.label) });
    }
}
