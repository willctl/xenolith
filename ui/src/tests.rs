use crate::{mesh, views::*};
use serde_json::{Value as V, json};

#[test]
fn page_and_search_never_make_controls_from_user_text() {
    let p = json!({"title":"<button data-action='forget'>","slug":"example","type":"project","body":"<script>bad()</script>"});
    let html = detail(&p, &[], false);
    assert!(!html.contains("<script>"));
    assert!(!html.contains("<button data-action='forget'"));
    let result = json!({"terms":["bridge"],"results":[{"kind":"page","target":"example#history","snippets":["<img> bridge"],"label":"<test>"}]});
    let html = search(&result, "bridge", "all");
    assert!(html.contains("#/page/example\"") && html.contains("<mark>bridge</mark>"));
    assert!(!html.contains("<img>") && !html.contains("<test>"));
    assert!(question("Why did we switch?") && !question("bridge"));
}

#[test]
fn revision_text_is_inert_and_earlier_sources_stay_separate() {
    let data = json!({"slug":"harbor","title":"<script>","index":0,"versions":[{"id":"a"},{"id":"first"}],
        "record":{"kind":"lint","decision":"auto","reason":"<button>"},
        "diff":[["-","<img>"],["+","<a>"],null,[" ","kept"]],"earlier":{"steps":1,"id":"first","count":2}});
    let html = revision(&data);
    assert!(html.contains("Approved automatically") && html.contains("#/changes/harbor/first"));
    assert!(html.contains("&lt;img&gt;") && html.contains("&lt;a&gt;") && html.contains("<hr>"));
    assert!(!html.contains("<script>") && !html.contains("<button>") && !html.contains("source-note"));
    let first = revision(&json!({"slug":"harbor","index":0,"versions":[{"id":"first"}],"original":"<img>",
        "record":{"kind":"notes","decision":"filed","sources":[{"id":"n","title":"<button>"}]}}));
    assert!(first.contains("#/note/n") && first.contains("&lt;button&gt;") && first.contains("&lt;img&gt;"));
    assert!(!first.contains("What changed"));
}

#[test]
fn read_only_inbox_can_review_but_not_approve() {
    let held = json!({"changes":[{"batch":"a","index":0,"title":"Update","diff":[["+","<img>"]],"notes":[{"id":"n","title":"<source>","app":"Desk","source":"agent"}]}],
        "forget":[{"batch":"b","index":1,"text":"old text","matches":1,"files":["pages/<draft>.md"]}]});
    for owner in [true, false] {
        let h = inbox(&V::Null, &held, &V::Null, owner, &[]);
        assert!(h.contains("+ &lt;img&gt;") && h.contains("old text"));
        assert!(h.contains("1 match</strong>") && h.contains("&lt;source&gt;") && !h.contains("<draft>"));
        assert_eq!(h.contains("pages/&lt;draft&gt;.md"), owner);
        assert_eq!(h.contains("Send back"), owner);
        assert_eq!(h.contains("data-action=\"held\""), owner);
        assert_eq!(h.contains("data-action=\"forget\""), owner);
    }
}
#[test]
fn threads_show_earlier_questions_citations_and_live_controls() {
    let mut a = json!({"id":"q","question":"Next?","status":"running","thread":[{"question":"Why?","result":{"status":"done","answer":"Weekly","sources":[{"kind":"note","target":"note:xyz","title":"Record"}]}}]});
    let live = ask(&a, &[], &V::Null, "q");
    assert!(live.contains("Why?") && live.contains("#/note/xyz") && live.contains("data-action=\"cancel\""));
    a["status"] = json!("done");
    let done = ask(&a, &[], &V::Null, "q");
    assert!(done.contains("Ask a follow-up") && !done.contains("data-action=\"cancel\""));
}
#[test]
fn shader_vertex_layout_includes_crystal_and_detached_cap() {
    let vertices = mesh::stone();
    assert_eq!(vertices.len() % 30, 0);
    let mut seen = [false; 3];
    for v in vertices.as_chunks::<10>().0 {
        assert!(v.iter().all(|a| a.is_finite()));
        assert!(v[3..6].iter().map(|a| a * a).sum::<f32>() > 0.);
        seen[v[9] as usize] = true;
    }
    assert_eq!(seen, [true; 3]);
}

#[test]
fn one_page_preview_is_short_and_inert() {
    let page = json!({"title":"Plan","body":format!("# Plan\n## Decisions\n<script>test</script>\n{}", "é".repeat(600))});
    let h = preview(&page);
    assert!(h.contains("Decisions") && h.contains("&lt;script&gt;") && h.contains("…"));
    assert!(!h.contains("<script>") && !h.contains("# Plan") && h.matches('é').count() < 420);
    assert!(preview(&V::Null).is_empty());
}

#[test]
fn inbox_explains_filing_state_and_only_offers_relevant_actions() {
    let mut notes = json!({"notes":[{"id":"n","title":"Pickup","app":"Desk","status":"pending","attempts":0}]});
    let status = json!({"curator":{"running":false}});
    let h = inbox(&notes, &V::Null, &status, true, &[]);
    assert!(h.contains("Waiting to file") && h.contains("Saved by Desk") && h.contains("Open settings"));
    assert!(!h.contains("Attempts 0") && !h.contains("Retry failed") && !h.contains("Pause filing"));
    notes["notes"][0]["status"] = json!("dead");
    notes["notes"][0]["attempts"] = json!(3);
    let h = inbox(&notes, &V::Null, &status, true, &[]);
    assert!(h.contains("Retry failed") && h.contains("Attempts 3") && h.contains("Filing failed"));
    assert!(!inbox(&notes, &V::Null, &status, false, &[]).contains("Retry failed"));
}

#[test]
fn settings_explains_waiting_notes_before_diagnostics() {
    let nav = tabs("status", &V::Null);
    assert!(nav.contains("Settings") && nav.contains("Library") && nav.contains("History"));
    let st = json!({"queue":{"pending":2},"attention":[{"id":"curator-stopped","command":"restart"}]});
    let html = status(&st, &V::Null, true);
    assert!(html.contains("2 notes are waiting") && html.contains("Filing resumes"));
    assert!(html.find("2 notes").unwrap() < html.find("Diagnostics").unwrap());
}

#[test]
fn library_counts_and_owner_controls_are_distinct() {
    let library = pages(&vec![json!({"type":"project"}); 1148], "all");
    assert!(library.contains(r#"aria-pressed="true"><span>All</span> <b>1148</b>"#));
    assert!(library.contains(r#"aria-pressed="false"><span>project</span> <b>1148</b>"#));
    let header = chrome();
    assert!(header.contains("icon.svg") && !header.contains("<dialog"));
    let html = status(&json!({}), &json!({"agents":[{"account":"Example","ready":false,"trouble":"off"}]}), true);
    assert!(html.contains("Disabled") && !html.contains("unavailable off"));
    assert!(html.contains("effort-ask") && html.contains("effort-curator") && !html.contains("Pause motion"));
}

#[test]
fn page_links_can_only_open_a_local_page() {
    use crate::markdown::{page_slug, render};
    for uri in ["xenolith://page/weekend-studio", "xenolith::/page/weekend-studio", "xenolith:/page/weekend-studio", "xenolith://machine/local/pages/weekend-studio"] {
        assert_eq!(page_slug(uri), Some("weekend-studio"));
        assert!(render(&format!("[read]({uri})"), &[]).contains("href=\"#/page/weekend-studio\""));
    }
    for uri in [
        "xenolith://project/sample/pages/other",
        "xenolith://page/",
        "xenolith://page/..",
        "xenolith://page/%2e%2e",
        "xenolith://page/abc#owner=0",
        "xenolith://page/a?x",
        "xenolith://page/Abc",
        "xenolith://page/a/b",
    ] {
        assert_eq!(page_slug(uri), None);
    }
    let h = detail(&json!({"title":"Test","slug":"sample","path":"private-path"}), &[], false);
    assert!(h.contains("xenolith://page/sample") && !h.contains("private-path") && !h.contains("data-action=\"copy\""));
}

#[test]
fn sessions_escape_titles_and_worker_choices() {
    let html = reflect(&json!({"workerCalls":3,"sessions":[{"topic":"<script>","saved":["<img>"],"app":"x","reads":3,"writes":1}]}), "sessions");
    assert!(html.contains("3 subagent calls") && html.contains("&lt;script&gt;") && !html.contains("<img>"));
    assert!(workers(&json!({"projects":[]})).contains("spaces add"));
    assert!(!workers(&json!({"projects":["<input>"]})).contains("<input>"));
}

#[test]
fn pairing_displays_the_running_endpoint() {
    let mut st = json!({"mcpUrl":"http://127.0.0.1:49111/mcp"});
    assert!(pairing_address(&st, true).contains("http://127.0.0.1:49111/ui/"));
    st["httpsUrl"] = json!("https://memory.example:8443");
    assert!(pairing_address(&st, true).contains("https://memory.example:8443/ui/"));
    let command = pairing_address(&st, false);
    assert!(command.contains("xenolith remote connect https://memory.example:8443/mcp"));
    assert!(!command.contains("127.0.0.1"))
}

#[test]
fn sign_in_separates_the_command_from_the_credential() {
    let screen = sign_in("14 days", true);
    for text in ["14 days", "xenolith pair", "Copy command", "id=\"remember\"", "type=\"password\"", "<svg"] {
        assert!(screen.contains(text));
    }
    assert!(!sign_in("12 hours", false).contains("id=\"remember\""));
    assert!(!screen.contains("<strong>"));
    assert!(chrome().contains(SIGNAL));
    assert!(SIGNAL.contains("role=\"status\""));
}

#[test]
fn filed_note_links_recheck_the_source_and_label_proposals() {
    let p = json!({"filed":true,"id":"abc","filing":{"reason":"<unsafe>","pages":[
        {"slug":"atlas","version":"first","state":"filed"},{"slug":"holding","state":"pending"},{"slug":"missing","state":"rejected"}]}});
    let h = detail(&p, &[json!({"slug":"atlas","title":"<map>"})], true);
    assert!(h.contains("#/changes/atlas/first/abc") && h.contains("Awaiting review") && h.contains("Rejected"));
    assert!(!h.contains("#/changes/holding") && !h.contains("<map>") && !h.contains("<unsafe>"));
}

#[test]
fn note_edit_states_only_link_to_applied_versions() {
    let pages = [json!({"slug":"harbor","title":"Harbor"})];
    for (state, label, link) in [
        ("approved", "Approved edit", true),
        ("filed", "Filed edit", true),
        ("undone", "Later undone", true),
        ("refiled", "Sent back for filing", false),
        ("rejected", "Rejected", false),
        ("unexpected", "Version unavailable", false),
    ] {
        let note = json!({"id":"abc","filing":{"pages":[{"slug":"harbor","state":state,"version":"first"}]}});
        let h = detail(&note, &pages, true);
        assert!(h.contains(label));
        assert_eq!(h.contains("#/changes/harbor/first/abc"), link);
        assert!(!detail(&note, &[], true).contains("#/changes/"));
    }
    let note = json!({"id":"abc","filing":{"pages":[{"slug":"harbor","state":"approved","version":null}]}});
    assert!(detail(&note, &pages, true).contains("Approved without an edit"));
}

#[test]
fn queue_filters_do_not_bulk_approve_stale_or_failed_cleanups() {
    let held = json!({"changes":[{"kind":"lint","stale":true},{"kind":"lint","autoFailed":"missing edit"},{"kind":"lint"}],
        "auto":[{"title":"Map","slug":"atlas","version":"abc","undoable":true}]});
    let h = inbox(&V::Null, &held, &V::Null, true, &[]);
    assert!(!h.contains("data-action=\"bulk\""));
    assert!(h.contains("Page changed") && h.contains("Can undo") && h.contains("#/changes/atlas/abc"));
}

#[test]
fn sessions_distinguish_named_projects_and_local_sources() {
    let row = json!({"id":"1234567890abcdef","space":"project:repo-deadbeef","app":"Codex","saved":["<draft>"],"writes":1,"last":"2026-02-01T03:04:05Z"});
    let list = reflect(&json!({"sessions":[row],"projects":{"project:repo-deadbeef":"atlas"}}), "sessions");
    assert!(list.contains("atlas") && list.contains("&lt;draft&gt;") && list.contains("#/history/sessions/1234567890abcdef"));
    assert!(!list.contains("deadbeef"));
    let detail = session_detail(&json!({"session":row,"events":[
        {"space":"machine:local","tool":"context_read","subject":"pages/atlas.md"},
        {"space":"project:atlas","tool":"context_read","subject":"pages/private.md"},
        {"space":"machine:local","tool":"context_search","subject":"<img>","hits":0,"repeated":true},
        {"space":"machine:local","tool":"context_log","note":"first-save"}
    ]}));
    assert!(detail.contains("#/page/atlas") && detail.contains("#/note/first-save") && !detail.contains("#/page/private"));
    assert!(detail.contains("No matches") && detail.contains("Repeat") && !detail.contains("<img>"));
    assert!(detail.contains("Recent saves and reads") && detail.contains("data-slice=\"miss\""));
    assert!(session_detail(&V::Null).contains("outside the available history"));
}

#[test]
fn timeline_groups_filterable_calls_by_day_and_keeps_worker_queries_private() {
    let h = session_detail(&json!({"session":{"calls":3},"events":[
        {"at":"2026-01-01T23:59:54Z","tool":"context_search","hits":0,"worker":true,"subject":"private text","extra":"private query"},
        {"at":"2026-01-01T23:59:59Z","tool":"context_read","subject":"harbor"},
        {"at":"2026-01-02T00:00:03Z","tool":"context_log","subject":"Release"}
    ]}));
    assert_eq!(h.matches("class=\"sx-day\"").count(), 2);
    assert!(h.contains("2026-01-01</h4>") && h.contains("2026-01-02</h4>"));
    assert!(h.contains("data-slice=\"lookup\"") && h.contains("Lookups</span> <b>2</b>"));
    assert!(h.contains("data-category=\"lookup miss worker\"") && !h.contains("private text") && !h.contains("private query"));
}

#[test]
fn only_confirmed_remembered_browsers_promise_restart_access() {
    let status = json!({"persistentBrowsers":true,"browserExpiresAt":"2027-01-09T19:10:00Z"});
    assert!(browser_access(&status, false, "14 days").contains("2027-01-09 19:10"));
    assert!(browser_access(&status, false, "14 days").contains("Remembered browser"));
    assert!(!browser_access(&status, true, "14 days").contains("Remembered browser"));
    assert!(!browser_access(&V::Null, false, "14 days").contains("Remembered browser"));
}
