//! Read-only library routes in the owner window.
use super::{held_dir, json_reply, param};
use crate::http::{Caller, Reply};
use serde_json::{Value, json};
use std::path::Path;
use xenolith_core::{
    activity::links_in,
    held, inbox,
    text::{strip_markers, take_chars},
    wiki::{self, Page, SLUG_RE},
};

fn page_summary(p: &Page) -> Value {
    json!({
        "slug": p.slug, "title": p.title, "type": p.kind, "summary": p.summary, "tags": p.tags, "updated": p.updated,
        "updatedBy": p.meta.str("updated_by"), "created": p.meta.str("created"), "time": p.time,
        "words": p.body.split_whitespace().count(),
    })
}

fn page_history(wiki_dir: &Path, slug: &str) -> Vec<Value> {
    let Ok(dir) = wiki::confined_path(wiki_dir, &wiki_dir.join(".history").join("pages").join(slug)) else { return vec![] };
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| wiki::confined_path(wiki_dir, &e.path()).is_ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".md")).collect())
        .unwrap_or_default();
    names.sort();
    names.reverse();
    static AT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"_([0-9][0-9])-([0-9][0-9])-([0-9][0-9])$").unwrap());
    names.into_iter().map(|n| json!({ "file": format!(".history/pages/{slug}/{n}"), "at": AT.replace(&take_chars(&n, 19), "T$1:$2:$3").to_string() })).collect()
}

#[cfg(all(test, unix))]
#[test]
fn history_listing_does_not_follow_planted_links() {
    use std::os::unix::fs::symlink;
    let base = std::env::temp_dir().join(format!("xenolith-ui-history-{}", xenolith_core::text::random_hex(8)));
    let root = base.join("wiki");
    let outside = base.join("outside");
    std::fs::create_dir_all(root.join(".history/pages/page")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("private.md"), "private").unwrap();
    symlink(&outside, root.join(".history/pages/linked")).unwrap();
    symlink(outside.join("private.md"), root.join(".history/pages/page/private.md")).unwrap();
    assert!(page_history(&root, "linked").is_empty());
    assert!(page_history(&root, "page").is_empty());
    std::fs::write(root.join(".history/pages/page/2026-10-07_10-00-00.md"), "history").unwrap();
    assert_eq!(page_history(&root, "page").len(), 1);
    std::fs::remove_dir_all(base).unwrap();
}

fn page_detail(wiki_dir: &Path, slug: &str) -> Option<Value> {
    let pages = wiki::list_pages(wiki_dir).ok()?;
    let p = pages.iter().find(|x| x.slug == slug)?;
    let backlinks: Vec<Value> = pages.iter().filter(|x| x.slug != slug && links_in(&x.body).contains(&slug.to_string())).map(|x| json!({ "slug": x.slug, "title": x.title, "type": x.kind })).collect();
    let links: Vec<Value> = links_in(&p.body)
        .into_iter()
        .map(|s| {
            let found = pages.iter().find(|x| x.slug == s);
            json!({ "slug": s, "exists": found.is_some(), "title": found.map(|x| x.title.clone()).unwrap_or_else(|| s.clone()) })
        })
        .collect();
    let mut out = page_summary(p);
    let o = out.as_object_mut()?;
    o.insert("body".into(), json!(strip_markers(&p.body).trim()));
    o.insert("rel".into(), json!(p.rel));
    o.insert("path".into(), json!(wiki::disp(&wiki_dir.join(&p.rel))));
    o.insert("links".into(), Value::Array(links));
    o.insert("backlinks".into(), Value::Array(backlinks));
    o.insert("history".into(), Value::Array(page_history(wiki_dir, slug)));
    if !p.ended.is_empty() {
        o.insert("ended".into(), json!(p.ended));
        o.insert("replacedBy".into(), json!(p.replaced_by));
    }
    let replaces: Vec<_> = pages.iter().filter(|x| x.slug != slug && !x.ended.is_empty() && x.replaced_by.iter().any(|s| s == slug)).map(|x| &x.slug).collect();
    if !replaces.is_empty() {
        o.insert("replaces".into(), json!(replaces));
    }
    Some(out)
}

pub(super) fn get(wiki_dir: &Path, path: &str, query: &str, caller: Caller) -> Reply {
    match path {
        "/api/pages" => {
            let mut pages = wiki::list_pages(wiki_dir).unwrap_or_default();
            pages.sort_by_key(|p| std::cmp::Reverse(p.time));
            json_reply(200, &json!({ "pages": pages.iter().map(page_summary).collect::<Vec<_>>() }))
        }
        "/api/revision" => {
            // The window reads the same local space as /api/page. Never accept a directory or file.
            if !matches!(caller, Caller::Owner(_)) {
                return json_reply(403, &json!({"error":"Only the owner can view page changes."}));
            }
            let slug = param(query, "slug").unwrap_or_default();
            if !SLUG_RE.is_match(&slug) || param(query, "space").is_some() {
                return json_reply(400, &json!({"error":"Choose a page in this library."}));
            }
            let id = param(query, "id").unwrap_or_default();
            match held::revisions::detail(wiki_dir, &slug, &page_history(wiki_dir, &slug), &id) {
                Some(data) if param(query, "source").is_some_and(|id| !data["record"]["sources"].as_array().into_iter().flatten().any(|source| source["id"] == id)) => {
                    json_reply(404, &json!({"error":"This note can no longer be matched to that version."}))
                }
                Some(data) => json_reply(200, &data),
                None => json_reply(404, &json!({"error":"This version is no longer available."})),
            }
        }
        "/api/page" => {
            let slug = param(query, "slug").unwrap_or_default();
            if !SLUG_RE.is_match(&slug) {
                return json_reply(400, &json!({ "error": "slug: lowercase letters, digits and hyphens" }));
            }
            match page_detail(wiki_dir, &slug) {
                Some(p) => json_reply(200, &p),
                None => json_reply(404, &json!({ "error": format!("No page \"{slug}\"") })),
            }
        }
        "/api/note" => {
            let id = param(query, "id").unwrap_or_default();
            if !inbox::is_note_id(&id) {
                return json_reply(400, &json!({ "error": "id: a note id" }));
            }
            let wiki_dir = &match held_dir(wiki_dir, param(query, "space").as_deref()) {
                Ok(d) => d,
                Err(r) => return r,
            };
            match inbox::read_note_parts(wiki_dir, &id) {
                Ok(n) => {
                    let (meta, body) = xenolith_core::frontmatter::parse(&n.text);
                    let filed = n.rel.starts_with(".curator/done/");
                    let filing = if filed && param(query, "space").is_none() { held::revisions::filing(wiki_dir, &id, &n) } else { None };
                    let status = if !filed {
                        n.status.as_str()
                    } else if filing.is_none() {
                        "Filing details unavailable."
                    } else {
                        ""
                    };
                    json_reply(
                        200,
                        &json!({
                            "id": id, "rel": n.rel, "status": status, "filed": filed, "filing":filing,
                            "app": meta.str("app"), "title": meta.str("title"), "submitted": meta.str("submitted"), "kind": meta.str("kind"),
                            "source": inbox::trusted_source(&meta.str("source"), &meta.str("by")), "by": meta.str("by"), "body": body.trim(),
                        }),
                    )
                }
                Err(wiki::Error::Wiki(m)) => json_reply(404, &json!({ "error": m })),
                Err(e) => json_reply(500, &json!({ "error": e.to_string() })),
            }
        }
        _ => json_reply(404, &json!({"error":"Unknown library request."})),
    }
}
