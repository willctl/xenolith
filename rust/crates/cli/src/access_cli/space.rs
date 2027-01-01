//! Local space setup and operations on the space's chain.

use super::{Command, default_json, fail, opened_root, owner_post, root, usage};
use serde_json::{Value, json};
use xenolith_core::spaces::{self, SpaceId};
use xenolith_core::{access, audit, chains, wiki};

fn parse(space: &str) -> SpaceId {
    SpaceId::parse(space).unwrap_or_else(|e| fail(&e.to_string()))
}

pub(super) fn list(cmd: &Command<'_>) {
    let root = root();
    let policy = access::load(&cmd.paths);
    let default = spaces::default_here(&root);
    let list: Vec<Value> = spaces::list(&root)
        .into_iter()
        .map(|id| {
            let dir = spaces::space_dir(&root, &id);
            let pages = wiki::list_pages(&dir).map(|p| p.len()).unwrap_or(0);
            // A chain may be absent before setup or for a copy curated elsewhere.
            let chain = chains::of_address(&cmd.paths, &id).map(|(_, s)| chains::describe(&s)).unwrap_or(Value::Null);
            json!({ "space": id.to_string(), "pages": pages, "identities": policy.facts(&id).identities, "chain": chain, "default": default.space() == Some(&id) })
        })
        .collect();
    if cmd.json_out {
        println!("{}", json!({ "spaces": list, "defaultSpace": default_json(&default) }));
    } else {
        for s in &list {
            let ids = s["identities"].as_array().filter(|a| !a.is_empty()).map(|a| format!("  (identity {})", a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))).unwrap_or_default();
            let chain = match s["chain"]["id"].as_str() {
                Some(id) => format!("  {id}, about {}{}", s["chain"]["about"].as_str().unwrap_or("?"), if s["chain"]["weaker"] == true { ", owned by this Xenolith's owner key" } else { "" }),
                None if !xenolith_core::upgrade::stage(&cmd.paths).is_ok_and(|s| s.upgraded()) => "  (no chain yet: the upgrade from 1.x is waiting, see `xenolith upgrade`)".into(),
                None => "  (no chain yet)".into(),
            };
            let mark = if s["default"] == true { "  (this machine's default)" } else { "" };
            println!("{:<32} {:>4} page(s){ids}{chain}{mark}", s["space"].as_str().unwrap_or(""), s["pages"]);
        }
        if let Some(problem) = default.problem() {
            println!("! {problem}");
        }
    }
}

pub(super) fn default_space(cmd: &Command<'_>, space: Option<&str>) {
    let root = root();
    let env = crate::mcp::env();
    let clear = cmd.flag("--clear");
    if clear && space.is_some() {
        usage()
    }
    if clear || space.is_some() {
        let id = space.map(parse);
        let file = spaces::set_default(&env, &root, id.as_ref()).unwrap_or_else(|e| fail(&e.to_string()));
        audit::best_effort(&cmd.paths, "space", "you", vec![("event", json!("default")), ("space", id.as_ref().map(|i| json!(i.to_string())).unwrap_or(Value::Null))]);
        if !cmd.json_out {
            match &id {
                Some(id) => println!("{id} is now this machine's default space ({}). A running service uses it at once.", wiki::disp(&file)),
                None => println!("Cleared: calls that name no space go to machine:local again."),
            }
            return;
        }
    }
    let default = spaces::default_here(&root);
    if cmd.json_out {
        println!("{}", default_json(&default));
    } else if let Some(id) = default.space() {
        println!("{id}");
    } else if let Some(problem) = default.problem() {
        println!("{problem}");
    } else {
        println!("No default space is set: calls that name no space go to machine:local. `xenolith spaces default <space>` sets one.");
    }
}

pub(super) fn add(cmd: &Command<'_>, space: &str) {
    let id = parse(space);
    let identities: Vec<String> = cmd.values("--identity").map(|i| i.trim().to_lowercase()).filter(|i| !i.is_empty()).collect();
    if !identities.is_empty() && id.kind != "project" {
        fail("--identity is for project spaces: an identity's own space is identity:<name>");
    }
    let root = opened_root(&cmd.paths);
    let dir = spaces::create(&root, &id).unwrap_or_else(|e| fail(&e.to_string()));
    if !identities.is_empty() {
        access::update(&cmd.paths, |p| {
            p.spaces.entry(id.to_string()).or_default().identities = identities.clone();
            Ok(())
        })
        .unwrap_or_else(|e| fail(&e.to_string()));
    }
    audit::best_effort(
        &cmd.paths,
        "space",
        "you",
        vec![("space", json!(id.to_string())), ("event", json!("added")), ("identities", if identities.is_empty() { Value::Null } else { json!(identities) })],
    );
    if cmd.json_out {
        println!("{}", json!({ "space": id.to_string(), "identities": identities }));
    } else {
        println!("Space {id} is ready at {}.", wiki::disp(&dir));
    }
}

pub(super) fn bind(cmd: &Command<'_>, space: &str) {
    let id = parse(space);
    let to = cmd.option("--project").map(|p| chains::EntityRef::parse(p).ok().filter(|e| e.kind() == "project").unwrap_or_else(|| fail(&format!("\"{p}\" is not a project's id (prj_…)"))));
    let repo = cmd.option("--repo");
    let plan = chains::bind_plan(&cmd.paths, &id, to.as_ref(), repo).unwrap_or_else(|e| fail(&e));
    if !cmd.flag("--run") {
        if cmd.json_out {
            println!("{}", json!({ "dryRun": true, "plan": plan }));
        } else {
            println!("{} ({}) is about {}.", plan["space"].as_str().unwrap_or(""), plan["id"].as_str().unwrap_or(""), plan["about"].as_str().unwrap_or(""));
            if let Some(r) = plan["repo"].as_str() {
                println!("Its repo: {r}.");
            }
            match plan["why"].as_str() {
                None => println!("--run would tie it to {}.", plan["to"].as_str().unwrap_or("")),
                Some(why) => println!("It can't be bound now: {why}."),
            }
            println!("Nothing was changed: this was a dry run.");
        }
        return;
    }
    let Some(to) = to else { fail(plan["why"].as_str().unwrap_or("name the project with --project prj_…")) };
    let v = owner_post("/api/spaces/bind", &json!({ "space": id.to_string(), "to": to.to_string() }), "not bound");
    if cmd.json_out {
        println!("{}", json!({ "bound": true, "chain": v }));
    } else {
        println!("{id} is now about {}.", v["about"].as_str().unwrap_or(""));
    }
}

pub(super) fn draft(cmd: &Command<'_>, space: &str) {
    let id = parse(space);
    let mut body = json!({ "space": id.to_string() });
    if let Some(to) = cmd.option("--move-owner") {
        body["moveOwner"] = json!(to);
    }
    if let Some(n) = cmd.option("--share-network") {
        body["shareNetwork"] = json!(n);
        body["level"] = json!(cmd.option("--level").unwrap_or("read"));
    }
    if let Some(h) = cmd.option("--person-head") {
        body["personHead"] = json!(h);
    }
    println!("{}", owner_post("/api/spaces/draft", &body, "no draft"));
}

pub(super) fn sequence(space: &str) {
    use std::io::Read as _;
    let id = parse(space);
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let entry: Value = serde_json::from_str(text.trim()).unwrap_or_else(|_| fail("give the signed entry as JSON on stdin"));
    let entry = if entry["entry"].is_object() { entry["entry"].clone() } else { entry };
    let body = json!({ "space": id.to_string(), "entry": entry });
    println!("{}", owner_post("/api/spaces/sequence", &body, "not appended"));
}
