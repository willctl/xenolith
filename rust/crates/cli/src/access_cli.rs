//! Commands for spaces, access policy and the audit chain.
//! The service handles operations that require the owner's key.

mod policy;
mod space;

use serde_json::{Value, json};
use std::path::PathBuf;
use xenolith_core::audit;
use xenolith_core::paths::AppPaths;
use xenolith_core::spaces;
use xenolith_core::text::now_ms;
use xenolith_core::wiki;

fn fail(msg: &str) -> ! {
    eprintln!("xenolith: {msg}");
    std::process::exit(1)
}

/// The default space as JSON: what is set, and what is wrong with it.
pub fn default_json(d: &spaces::DefaultSpace) -> Value {
    match d {
        spaces::DefaultSpace::Unset => json!({ "set": false }),
        spaces::DefaultSpace::Held(id) => json!({ "set": true, "space": id.to_string() }),
        spaces::DefaultSpace::Unusable { text, why } => json!({ "set": true, "space": text, "problem": why }),
    }
}

fn usage() -> ! {
    eprintln!(
        "usage: xenolith spaces [add <space> [--identity <name>]] [--json] | xenolith spaces default [<space> | --clear] | xenolith spaces bind <space> [--project prj_…] [--repo <remote>] [--run] | xenolith grant <subject> <scope> [--days N] | xenolith revoke <subject> [<scope>] | xenolith access [--json] | xenolith access local <read|append|write|admin|none> | xenolith token create <subject> [--scope \"<scopes>\"] [--label <text>] [--days N] | xenolith token revoke <tok_…|subject> | xenolith audit [verify | tail [N]] [--json]"
    );
    std::process::exit(2)
}

pub fn root() -> PathBuf {
    match wiki::resolve_wiki_dir(&crate::mcp::env()) {
        Ok((d, _)) => d,
        Err(e) => fail(&e.to_string()),
    }
}

/// The folder, set up before a space is made in it, as every program that may make it first does
/// (xenolith_core::upgrade::open_folder).
fn opened_root(paths: &AppPaths) -> PathBuf {
    let root = root();
    xenolith_core::upgrade::open_folder(paths, &root).unwrap_or_else(|e| fail(&e.to_string()));
    root
}

fn positional(args: &[String]) -> Vec<&str> {
    let mut out = vec![];
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
        } else if matches!(a.as_str(), "--days" | "--identity" | "--label" | "--scope" | "--hours" | "--project" | "--repo" | "--move-owner" | "--share-network" | "--level" | "--person-head") {
            skip = true;
        } else if !a.starts_with("--") {
            out.push(a.as_str());
        }
    }
    out
}

struct Command<'a> {
    args: &'a [String],
    paths: AppPaths,
    now: i64,
    json_out: bool,
}

impl<'a> Command<'a> {
    fn flag(&self, name: &str) -> bool {
        self.args.iter().any(|a| a == name)
    }

    fn values(&self, name: &str) -> impl Iterator<Item = &'a str> {
        self.args.windows(2).filter(move |w| w[0] == name).map(|w| w[1].as_str())
    }

    fn option(&self, name: &str) -> Option<&'a str> {
        self.values(name).next()
    }
}

fn owner_post(path: &str, body: &Value, action: &str) -> Value {
    match crate::owner_client::post(path, body) {
        Ok((200, v)) => v,
        Ok((_, v)) => fail(&format!("{action}: {}", v["error"].as_str().unwrap_or("the service refused"))),
        Err(e) => fail(&e),
    }
}

pub fn run(name: &str, args: &[String]) -> ! {
    let cmd = Command { args, paths: AppPaths::current(), now: now_ms(), json_out: args.iter().any(|a| a == "--json") };
    match (name, positional(args).as_slice()) {
        ("spaces", []) => space::list(&cmd),
        ("spaces", ["default", rest @ ..]) if rest.len() <= 1 => space::default_space(&cmd, rest.first().copied()),
        ("spaces", ["bind", id]) => space::bind(&cmd, id),
        ("spaces", ["draft", id]) => space::draft(&cmd, id),
        ("spaces", ["sequence", id]) => space::sequence(id),
        ("spaces", ["add", id]) => space::add(&cmd, id),
        ("grant", [subject, scope]) => policy::grant(&cmd, subject, scope),
        ("revoke", [subject, rest @ ..]) if rest.len() <= 1 => policy::revoke(&cmd, subject, rest.first().copied()),
        ("token", ["create", subject]) => policy::create_token(&cmd, subject),
        ("token", ["revoke", which]) => policy::revoke_token(&cmd, which),
        ("access", ["local", level]) => policy::set_local(&cmd, level),
        ("access", []) => policy::show(&cmd),
        ("audit", [] | ["verify"]) => verify(&cmd),
        ("audit", ["tail", rest @ ..]) if rest.len() <= 1 => tail(&cmd, rest.first().copied()),
        _ => usage(),
    }
    std::process::exit(0)
}

fn verify(cmd: &Command<'_>) {
    let file = audit::chain_file(&cmd.paths);
    let v = audit::verify(&file).unwrap_or_else(|e| fail(&e.to_string()));
    if cmd.json_out {
        println!("{}", json!({ "lines": v.lines, "head": v.head, "broken": v.broken.as_ref().map(|(n, why)| json!({ "line": n, "why": why })) }));
    } else if let Some((line, why)) = &v.broken {
        println!("The audit chain breaks at line {line} of {}: {why}.", wiki::disp(&file));
    } else {
        println!("The audit chain holds: {} entries, last hash {}.", v.lines, v.head);
    }
    if v.broken.is_some() {
        std::process::exit(1)
    }
}

fn tail(cmd: &Command<'_>, count: Option<&str>) {
    let n = count.map(|n| n.parse::<usize>().unwrap_or_else(|_| fail("tail takes a number"))).unwrap_or(20);
    let lines = audit::tail(&audit::chain_file(&cmd.paths), n);
    if cmd.json_out {
        println!("{}", json!({ "entries": lines }));
    } else {
        for l in &lines {
            let skip = ["seq", "at", "kind", "who", "prev", "hash"];
            let rest: Vec<String> = l
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(k, _)| !skip.contains(&k.as_str()))
                .map(|(k, v)| format!("{k}={}", v.as_str().map(String::from).unwrap_or_else(|| v.to_string())))
                .collect();
            println!("{:>5} {} {:<13} {:<28} {}", l["seq"].as_i64().unwrap_or(0), l["at"].as_str().unwrap_or(""), l["kind"].as_str().unwrap_or(""), l["who"].as_str().unwrap_or(""), rest.join(" "));
        }
    }
}
