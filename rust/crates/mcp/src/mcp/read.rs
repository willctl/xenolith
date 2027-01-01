//! Read from the space selected and authorized by call_tool.

use super::{AuthorizedCall, ToolOutput, opt_s, s, worker};
use serde_json::Value;
use std::path::Path;
use xenolith_core::access::{self, Level, Principal};
use xenolith_core::paths::AppPaths;
use xenolith_core::reqlog::clip_str;
use xenolith_core::spaces::{self, SpaceId};
use xenolith_core::text::{defang_remote_images, now_ms};
use xenolith_core::wiki::{self, Error};
use xenolith_core::{distill, project_history, search};

impl AuthorizedCall<'_> {
    fn topics(&self) -> Option<String> {
        self.automatic.then(|| project_history::topics(&AppPaths::current(), self.root, &self.space.to_string())).flatten()
    }

    fn brief(&self, queries: &[String]) -> Option<String> {
        if !self.automatic || !distill::enabled(&self.st.config, self.root) {
            return None;
        }
        distill::lookup(&AppPaths::current(), self.root, &self.space.to_string(), queries)
    }

    pub(super) fn start(&self, by_default: bool) -> wiki::Result<ToolOutput> {
        if worker(&self.ctx.principal) {
            let summary = [self.topics(), self.brief(&[])].into_iter().flatten().map(|s| format!("\n{s}")).collect::<String>();
            return Ok(ToolOutput::text(format!(
                "Read-only project {}. Search with context_search, then use context_read for relevant sources. Return findings to the parent session to decide what to save.{summary}",
                self.space
            )));
        }
        // Default spaces use the rules kept current by the local install.
        let rules = if by_default && self.ctx.principal == Principal::Local { self.root } else { self.dir };
        let spaces = start_spaces_line(self.root, &self.ctx.principal, self.space);
        let text = xenolith_core::start::session(self.dir, rules, &s(self.args, "app"), &s(self.args, "topic"), spaces.as_deref())?;
        Ok(ToolOutput::text(defang_remote_images(&text).into_owned()))
    }

    pub(super) fn read(&self) -> wiki::Result<ToolOutput> {
        let (rel, text) = wiki::read_section(self.dir, &s(self.args, "target"), opt_s(self.args, "section").as_deref())?;
        Ok(ToolOutput::text(format!("File: {rel}\n\n{}", defang_remote_images(&text))))
    }

    pub(super) fn search(&self, history: Option<&str>) -> wiki::Result<ToolOutput> {
        let args = self.args;
        let queries = wordings(args);
        let scope = args.get("scope").and_then(Value::as_str).unwrap_or("all");
        let limit = args.get("limit").and_then(Value::as_i64).unwrap_or(8);
        let filters = search::Filters { since: opt_s(args, "since"), until: opt_s(args, "until"), app: opt_s(args, "app").filter(|a| !a.trim().is_empty()), cite_sections: true };
        if let Some(repository) = history {
            if !self.space.is_local() || !matches!(scope, "all" | "pages") {
                return Err(Error::Wiki("Project history searches private pages only.".into()));
            }
            let keys = project_history::members(&AppPaths::current(), self.root, repository);
            let hits = search::history(self.root, &keys, &queries, limit, &filters)?;
            let list = if hits.is_empty() { "No matching private pages.".into() } else { wiki::format_search_results(&hits) };
            let text = format!("Private project history. Keep these results in the parent conversation. Read sources in machine:local.\n{list}");
            return Ok(ToolOutput::search(defang_remote_images(&text).into_owned(), hits.len()));
        }

        let hits = search::search_many(self.dir, &queries, scope, limit, &filters)?;
        let query = &queries[0];
        let what = if queries.len() > 1 { format!("\"{query}\" and {} other wording(s)", queries.len() - 1) } else { format!("\"{query}\"") };
        let summary = if (hits.is_empty() || (hits.len() as i64) < limit) && scope == "all" && filters.since.is_none() && filters.until.is_none() && filters.app.is_none() {
            self.brief(&queries).or_else(|| {
                if hits.is_empty()
                    && queries.iter().any(|q| matches!(q.trim().to_ascii_lowercase().as_str(), "overview" | "project overview" | "stack" | "architecture" | "technical topics" | "project history"))
                {
                    self.topics()
                } else {
                    None
                }
            })
        } else {
            None
        };
        if hits.is_empty() {
            if let Some(text) = summary {
                return Ok(ToolOutput::search(text, 1));
            }
            let text = format!("No results for {what}. The shared context has nothing on this yet, or it uses other words: try names, the broader topic, or what the answer would say.");
            return Ok(ToolOutput::search(text, 0));
        }
        let list = wiki::format_search_results(&hits);
        let text = match summary {
            Some(brief) => format!("{} result(s) for {what}:\n\n{list}\n\n{brief}", hits.len()),
            None => format!("{} result(s) for {what}:\n\n{list}", hits.len()),
        };
        Ok(ToolOutput::search(defang_remote_images(&text).into_owned(), hits.len()))
    }
}

impl ToolOutput {
    fn search(text: String, count: usize) -> Self {
        Self { hits: Some(count), ..Self::text(text) }
    }
}

fn wordings(args: &Value) -> Vec<String> {
    let mut queries = vec![s(args, "query")];
    for q in args.get("queries").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|q| clip_str(q.trim(), 300)) {
        if !q.is_empty() && !queries.contains(&q) {
            queries.push(q);
            if queries.len() == 6 {
                break;
            }
        }
    }
    queries
}

/// context_start's lines about spaces: `spaces_line`, saying when this is the machine's default
/// space, and, to you (a token's holder isn't told how this machine is set up), what is wrong
/// with a default that isn't usable.
fn start_spaces_line(root: &Path, who: &Principal, current: &SpaceId) -> Option<String> {
    let line = spaces_line(root, who, current);
    let default = spaces::default_here(root);
    let line = if default.space() == Some(current) && *who == Principal::Local {
        let here = format!("Space: {current}");
        let tag = format!("{here} (this machine's default space)");
        Some(match line {
            Some(l) if l.starts_with(&here) => l.replacen(&here, &tag, 1),
            Some(l) => format!("{tag}.\n{l}"),
            None => format!("{tag}."),
        })
    } else {
        line
    };
    let problem = default.problem().filter(|_| *who == Principal::Local).map(|p| format!("Problem: {p}."));
    match (line, problem) {
        (Some(l), Some(p)) => Some(format!("{l}\n{p}")),
        (l, p) => l.or(p),
    }
}

/// context_start's line about spaces, when there is more than one or the caller holds a token:
/// which space this is, and the others the caller can use, with its level in each.
fn spaces_line(root: &Path, who: &Principal, current: &SpaceId) -> Option<String> {
    let policy = access::load(&AppPaths::current());
    let now = now_ms();
    let who = &policy.current(who, now)?;
    let mine: Vec<(SpaceId, Level)> = spaces::list(root).into_iter().filter_map(|s| policy.level(who, &s, now).map(|l| (s, l))).collect();
    if mine.len() <= 1 && *who == Principal::Local {
        return None;
    }
    let others: Vec<String> = mine.iter().filter(|(s, _)| s != current).map(|(s, l)| format!("{s} ({})", l.as_str())).collect();
    Some(if others.is_empty() {
        format!("Space: {current}. No other space is open to you.")
    } else {
        format!("Space: {current}. Other spaces you can use: {}. Pass `space` to any tool to work in one.", others.join(", "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn search_keeps_the_primary_query_and_five_distinct_alternatives() {
        let args = json!({"query":"alpha","queries":[" alpha ", "", " bravo ", "bravo", "charlie", "delta", "echo", "foxtrot", "golf"]});
        assert_eq!(wordings(&args), ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot"]);
    }
}
