//! Queue proposals or apply direct writes in the caller's authorized space.

use super::{AuthorizedCall, Ctx, ToolOutput, opt_s, s};
use serde_json::{Value, json};
use xenolith_core::access::Principal;
use xenolith_core::inbox::{self, NoteInput, PageInput};
use xenolith_core::wiki::{self, UpsertInput};

impl AuthorizedCall<'_> {
    pub(super) fn log(&self) -> wiki::Result<ToolOutput> {
        let args = self.args;
        if self.st.curated {
            return self.submit(None);
        }
        let (rel, heading) = wiki::append_log(self.dir, &s(args, "app"), &s(args, "title"), &s(args, "body"), args.get("tags").unwrap_or(&Value::Null), args.get("pages").unwrap_or(&Value::Null))?;
        Ok(ToolOutput::text(format!("Logged to {rel}: {}", heading.trim_start_matches("## "))))
    }

    pub(super) fn upsert_page(&self) -> wiki::Result<ToolOutput> {
        let args = self.args;
        if self.st.curated {
            let slug = opt_s(args, "slug");
            // Sync uses the original version to detect a stale replacement.
            let mode = opt_s(args, "mode").filter(|m| m == "replace");
            let base = mode.as_ref().map(|_| {
                let slug = slug.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| wiki::slugify(&s(args, "title")));
                wiki::page_base(self.dir, &slug)
            });
            let page = PageInput { slug, title: opt_s(args, "title"), kind: opt_s(args, "type"), summary: opt_s(args, "summary"), mode, base };
            return self.submit(Some(page));
        }
        let r = wiki::upsert_page(
            self.dir,
            &UpsertInput {
                app: s(args, "app"),
                title: s(args, "title"),
                slug: opt_s(args, "slug"),
                kind: opt_s(args, "type"),
                summary: opt_s(args, "summary"),
                tags: args.get("tags").cloned().filter(|t| !t.is_null()),
                content: s(args, "content"),
                mode: opt_s(args, "mode"),
            },
        )?;
        let verb = match r.action {
            "created" => "Created",
            "updated" => "Appended to",
            _ => "Rewrote",
        };
        let hist = r.history_rel.map(|h| format!(" (previous version kept at {h})")).unwrap_or_default();
        Ok(ToolOutput::text(format!("{verb} {}{hist}. index.md regenerated.", r.rel)))
    }

    fn submit(&self, page: Option<PageInput>) -> wiki::Result<ToolOutput> {
        let args = self.args;
        let (kind, body_key, pages) = match &page {
            Some(page) => {
                let pages = match page.slug.as_deref().filter(|s| !s.is_empty()) {
                    Some(slug) => json!([slug]),
                    None => json!([]),
                };
                ("page", "content", pages)
            }
            None => ("log", "body", args.get("pages").cloned().unwrap_or(Value::Null)),
        };
        let note = NoteInput {
            kind: kind.into(),
            source: s(args, "source"),
            app: s(args, "app"),
            title: s(args, "title"),
            body: s(args, body_key),
            tags: args.get("tags").cloned().unwrap_or(Value::Null),
            pages,
            page,
            idempotency_key: opt_s(args, "idempotency_key"),
        };
        let saved = inbox::submit_note(self.dir, &note, self.ctx.transport, &self.ctx.client, &submitter(self.ctx))?;
        Ok(queued(saved))
    }
}

/// Who a tool call's note is from, as the server knows it (the caller's `source` can't say "user").
fn submitter<'a>(ctx: &'a Ctx) -> inbox::By<'a> {
    match &ctx.principal {
        Principal::Local => inbox::By::Local(&ctx.client),
        Principal::Token { subject, .. } => inbox::By::Token(subject),
    }
}

fn queued(r: inbox::Submitted) -> ToolOutput {
    let text = if r.duplicate {
        format!("Already saved as note {} ({}); nothing new was queued.", r.id, r.status)
    } else {
        format!(
            "Saved note {} ({}). The curator will file it into pages shortly; until then it is listed under \"Pending notes\" in context_start and found by context_search. No need to check on it.",
            r.id, r.rel
        )
    };
    ToolOutput { note: Some(r.id), duplicate: r.duplicate, ..ToolOutput::text(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_log_the_same_note_and_distinguish_duplicates() {
        for duplicate in [false, true] {
            let output = queued(inbox::Submitted { id: "example".into(), rel: "inbox/example.md".into(), duplicate, status: "filed" });
            assert_eq!(output.note.as_deref(), Some("example"));
            assert_eq!(output.duplicate, duplicate);
            assert_eq!(output.text.starts_with("Already saved"), duplicate);
        }
    }
}
