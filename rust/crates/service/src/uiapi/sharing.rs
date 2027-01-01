//! Token issuance, space membership and sync operations.
use super::json_reply;
use crate::http::{App, Entry, Reply};
use serde_json::{Value, json};
use std::path::Path;
use xenolith_core::{access, audit, paths::AppPaths};

pub(super) fn token(app: &App, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    // A grant for a subject, minted with this start's token root: the token goes back once,
    // and access.json keeps only its revocation id and its row.
    let subject = body["subject"].as_str().unwrap_or("").to_string();
    let scopes: Option<Vec<access::Scope>> = body["scopes"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(access::parse_scope).collect::<Option<Vec<_>>>()).unwrap_or(None);
    let Some(scopes) = scopes.filter(|s| !s.is_empty() && access::valid_subject(&subject)) else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"subject\": \"actor:<slug>|client:<id>\", \"scopes\": [\"ctx:read…\"], \"label\"?: \"…\", \"until\"?: <ms>}" }));
    };
    let now = xenolith_core::text::now_ms();
    let until = body["until"].as_i64().unwrap_or(now + xenolith_core::grants::ROOT_MS);
    let label = body["label"].as_str().unwrap_or("");
    let made = app.mint(&subject, &scopes, until).and_then(|(token, revocation, until)| {
        access::update(&AppPaths::current(), |p| p.record(&subject, scopes.clone(), label, &revocation, until, now)).map(|rec| (token, rec)).map_err(|e| e.to_string())
    });
    match made {
        Ok((token, rec)) => {
            // Its revocation id, never the token.
            audit::best_effort(
                &AppPaths::current(),
                "token",
                by,
                vec![
                    ("revocation", json!(rec.revocation)),
                    ("subject", json!(rec.subject)),
                    ("scopes", json!(rec.scopes.iter().map(access::format_scope).collect::<Vec<_>>())),
                    ("expiresAt", json!(rec.expires_at)),
                ],
            );
            entry.result = Some("token made".into());
            json_reply(200, &json!({ "token": token, "id": rec.id, "subject": rec.subject, "scopes": rec.scopes.iter().map(access::format_scope).collect::<Vec<_>>(), "expiresAt": rec.expires_at }))
        }
        Err(e) => json_reply(409, &json!({ "error": e })),
    }
}

pub(super) fn bind(app: &App, wiki_dir: &Path, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    // Ties a space made under a name to the entity it's about, signed as the owner and the
    // curator; the space's chain decides whether that owner may.
    let (Some(space), Some(to)) = (
        body["space"].as_str().and_then(|s| xenolith_core::spaces::SpaceId::parse(s).ok()),
        body["to"].as_str().and_then(|t| xenolith_core::chains::EntityRef::parse(t).ok()).filter(|t| t.is_bound()),
    ) else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"space\": \"project:<name>\", \"to\": \"prj_…\"}" }));
    };
    let done = app.signers().and_then(|(context, owner)| xenolith_core::chains::bind(&AppPaths::current(), wiki_dir, &space, to, owner, context, xenolith_core::text::now_ms()));
    audit::best_effort(&AppPaths::current(), "space", by, vec![("space", json!(space.to_string())), ("event", json!("bind")), ("to", body["to"].clone()), ("done", json!(done.is_ok()))]);
    match done {
        Ok(v) => {
            entry.result = Some("space bound".into());
            json_reply(200, &v)
        }
        Err(e) => json_reply(409, &json!({ "error": e })),
    }
}

pub(super) fn grant(app: &App, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    // The grant XenoNet gave this Xenolith (forward(xenolith/sync/2) and key(<its context
    // key>)): kept owner-only; shared mode attaches with it (xenolith_net::shared). Never in
    // the audit chain, which names only that one was kept.
    let Some(text) = body["grant"].as_str() else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"grant\": \"xenonet_actor_…\"}" }));
    };
    let Some(engine) = app.sync.get() else {
        return json_reply(409, &json!({ "error": "sync is off until the upgrade from 1.x has run (xenolith upgrade)" }));
    };
    let done = engine.set_grant(text);
    audit::best_effort(&AppPaths::current(), "space", by, vec![("event", json!("xenonet-grant")), ("done", json!(done.is_ok()))]);
    match done {
        Ok(v) => {
            entry.result = Some("grant kept".into());
            json_reply(200, &v)
        }
        Err(e) => json_reply(400, &json!({ "error": e })),
    }
}

pub(super) fn draft(app: &App, body: &Value, entry: &mut Entry) -> Reply {
    // The next entry of a space this Xenolith curates, for a device of the person to sign with
    // their presence (XenoNet's window): a move from the owner key to the person, signed with
    // the owner key here, or a share into a network. Nothing is appended until `sequence`.
    let space = body["space"].as_str().and_then(|s| xenolith_core::spaces::SpaceId::parse(s).ok());
    let level = body["level"].as_str().map_or(Some(xenolith_core::chains::Level::Read), xenolith_core::chains::Level::parse);
    let draft = match (body["moveOwner"].as_str(), body["shareNetwork"].as_str(), level) {
        (Some(to), None, _) => Some(xenolith_core::chains::Draft::MoveOwner { to: to.to_string() }),
        (None, Some(network), Some(level)) => Some(xenolith_core::chains::Draft::ShareNetwork { network: network.to_string(), level }),
        _ => None,
    };
    let (Some(space), Some(draft)) = (space, draft) else {
        return json_reply(
            400,
            &json!({ "error": "Send JSON: {\"space\": \"project:<name>\", \"moveOwner\": \"prs_…\"} or {\"space\": …, \"shareNetwork\": \"net_…\", \"level\": \"read|append|write\"}, with \"personHead\"" }),
        );
    };
    let head = body["personHead"].as_str().map(String::from);
    let done = app.signers().and_then(|(context, owner)| xenolith_core::chains::draft(&AppPaths::current(), &space, &draft, Some(owner), head, context, xenolith_core::text::now_ms()));
    match done {
        Ok(v) => {
            entry.result = Some("entry drafted".into());
            json_reply(200, &v)
        }
        Err(e) => json_reply(409, &json!({ "error": e })),
    }
}

pub(super) fn sequence(app: &App, wiki_dir: &Path, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    // A drafted entry the person's device signed: appended as this Xenolith, the curator, if
    // the space's chain takes it (the device by the person chain XenoNet sent, presence for
    // what widens), then sent to the members.
    let (Some(space), true) = (body["space"].as_str().and_then(|s| xenolith_core::spaces::SpaceId::parse(s).ok()), body["entry"].is_object()) else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"space\": \"project:<name>\", \"entry\": {…}}" }));
    };
    let done = app.signers().and_then(|(context, _)| xenolith_core::chains::sequence(&AppPaths::current(), wiki_dir, &space, &body["entry"], context));
    audit::best_effort(&AppPaths::current(), "space", by, vec![("space", json!(space.to_string())), ("event", json!("sequence")), ("op", body["entry"]["op"].clone()), ("done", json!(done.is_ok()))]);
    if let (true, Some(engine)) = (done.is_ok(), app.sync.get()) {
        engine.changed();
    }
    match done {
        Ok(v) => {
            entry.result = Some("entry appended".into());
            json_reply(200, &v)
        }
        Err(e) => json_reply(409, &json!({ "error": e })),
    }
}

pub(super) fn invite(app: &App, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    // An invite for one Xenolith to join spaces this one curates (xenolith_net::join): the
    // Shares are appended once its code checks, signed as the owner and the curator.
    let level = body["level"].as_str().map_or(Some(xenolith_core::chains::Level::Append), xenolith_core::chains::Level::parse);
    let spaces: Option<Vec<xenolith_core::spaces::SpaceId>> =
        body["spaces"].as_array().map(|a| a.iter().filter_map(Value::as_str).filter_map(|s| xenolith_core::spaces::SpaceId::parse(s).ok()).collect());
    let (Some(spaces), Some(level)) = (spaces.filter(|s| !s.is_empty() && s.len() == body["spaces"].as_array().map_or(0, Vec::len)), level) else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"spaces\": [\"project:<name>\"], \"level\": \"read|append|write\"}" }));
    };
    let ttl = body["seconds"].as_i64().map_or(xenolith_net::join::TICKET_MS, |s| s.saturating_mul(1000));
    let Some(engine) = app.sync.get() else {
        return json_reply(409, &json!({ "error": "sync is off until the upgrade from 1.x has run (xenolith upgrade)" }));
    };
    let done = app.owner_key().and_then(|k| engine.invite(&spaces, level, k, ttl));
    audit::best_effort(
        &AppPaths::current(),
        "space",
        by,
        vec![("spaces", json!(spaces.iter().map(ToString::to_string).collect::<Vec<_>>())), ("event", json!("invite")), ("level", json!(level.as_str())), ("done", json!(done.is_ok()))],
    );
    match done {
        Ok(v) => {
            entry.result = Some("invite made".into());
            json_reply(200, &v)
        }
        Err(e) => json_reply(409, &json!({ "error": e })),
    }
}

pub(super) fn join(app: &App, body: &Value, by: &'static str, entry: &mut Entry) -> Reply {
    // Joins with an invite and its code (xenolith_net::join): follows what the invite offers,
    // once the inviter proved the code and its answer checked.
    let at: Option<Vec<std::net::SocketAddr>> = body["at"].as_array().map_or(Some(vec![]), |a| a.iter().map(|x| x.as_str().and_then(|x| x.parse().ok())).collect());
    let (Some(invite), Some(code), Some(at)) = (body["invite"].as_str(), body["code"].as_str(), at) else {
        return json_reply(400, &json!({ "error": "Send JSON: {\"invite\": \"xlj1_…\", \"code\": \"…\", \"at\": [\"ip:port\"], \"only\": [\"project:<name>\"], \"all\": false}" }));
    };
    let only: Vec<String> = body["only"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    let choice = xenolith_net::join::Choice { at, only, all: body["all"].as_bool().unwrap_or(false) };
    let Some(engine) = app.sync.get() else {
        return json_reply(409, &json!({ "error": "sync is off until the upgrade from 1.x has run (xenolith upgrade)" }));
    };
    let done = engine.join(invite, code, &choice);
    let followed: Vec<Value> = done.as_ref().map(|v| v["followed"].as_array().cloned().unwrap_or_default()).unwrap_or_default();
    audit::best_effort(
        &AppPaths::current(),
        "space",
        by,
        vec![("event", json!("join")), ("spaces", json!(followed.iter().map(|f| f["space"].clone()).collect::<Vec<_>>())), ("done", json!(done.is_ok()))],
    );
    match done {
        Ok(v) => {
            entry.result = Some("joined".into());
            json_reply(200, &v)
        }
        Err(e) => json_reply(409, &json!({ "error": e })),
    }
}

pub(super) fn upgrade(app: &App, wiki_dir: &Path, by: &'static str, entry: &mut Entry) -> Reply {
    // The upgrade from 1.x (xenolith_core::upgrade): founds and marks the spaces this Xenolith
    // curates and moves 1.x's copies of followed ones aside, each change recorded so
    // `xenolith upgrade --undo` can take it back. Signed as the owner and the curator.
    let paths = AppPaths::current();
    let done = app.signers().and_then(|(context, owner)| xenolith_core::upgrade::run(&paths, wiki_dir, context, owner, xenolith_core::text::now_ms()));
    let changed = done.as_ref().is_ok_and(|r| r.already.is_none());
    audit::best_effort(&paths, "upgrade", by, vec![("event", json!("run")), ("done", json!(done.is_ok())), ("changed", json!(changed))]);
    match done {
        Ok(r) => {
            entry.result = Some(if changed { "upgrade ran" } else { "upgrade had run" }.into());
            json_reply(200, &r.to_json())
        }
        Err(e) => json_reply(409, &json!({ "error": e })),
    }
}
