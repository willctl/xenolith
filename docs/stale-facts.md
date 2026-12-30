# Stale and conflicting facts

The curator updates the active text when reliable evidence changes a fact.
The page keeps the previous value in a dated history entry.

## The protocol

| Situation | What happens | Who |
| --- | --- | --- |
| A fact changed | It is changed in place, with a dated line under `## History` that has the old value. A plan whose old value would be nowhere is sent back once | curator, code |
| It is said on other pages too | The curator names what was replaced (`superseded`: old, new, what). Code finds every current page that still says the old text, and the curator goes through them, eight at a time (a *ripple*). It may correct the lines that say it and the summary, and nothing else | code finds, curator decides |
| Another page rests on it without saying it | With the replaced text the curator gives words that such a page would have (`also`: for a sold printer, "toner", "print queue"). Code searches for them, and the curator reads up to eight more pages, once, told that most need nothing. It may correct two lines a page, each in its place, and no summary, heading or History. Preference pages, pages with outside content and pages that are over are left out | code finds, curator decides |
| Something is only a hint, a guess or a trial | The fact stays. If the doubt is worth knowing, "(may have changed: why, date)" goes after it | curator |
| Sources disagree | Preferences, plans and decisions: what the person said. Code, machines and versions: the newest direct observation. An app's conclusion replaces neither. Between outside sources, both stay under "Contested", dated | curator |
| An old value turns up again | It comes back only if the note says the change was undone. An old notebook copied in changes nothing | curator |
| True for a while | Written with its dates. "until 2026-11-15" is shown as "(passed)" from the next day on, tidied or not | curator writes, code marks |
| A project ends, a system is retired | The page gets `ended` and `replaced_by`. It leaves the page list of a session's start, counts for a fifth in search unless the query names it or asks about the past, and says "nothing on it is current" when read | curator decides, code applies |
| Nobody has touched a page for 60 days | It says so when it is found or read. Quiet is not over: nothing is hidden for its age | code |
| A page stops changing | The daily cleanup looks at pages with a date that passed, then at the ones left alone the longest, ten a day in all, with what other pages and the log say about them | code picks, curator reviews |
| A page is read | Its History is folded to a line that says how to open it: `context_read("slug#history")` | code |

An app on the same machine that passes on what the person told it (`source: user`) changes preferences. Any other note may add to a preference page, not rewrite it. A safeguard such as "Ask before deleting" goes only by the person's own hand, in the window or the terminal: code sets aside any other change that drops, weakens or contradicts one (`safeguard.rs`). It goes by wording, so a safeguard put unusually rests on the curator's instructions.

Content from outside changes no preference, starts no ripple, ends no page, and doesn't count as evidence when a review asks whether something is over. It keeps that label when it comes from another machine.

## Limits

- A page that says the old fact in other words, or rests on it, is found only by the words the curator thinks of, among the best eight. One it doesn't think of waits for its review, which may not see it either. In a large folder of similar pages eight may be too few: ours had 28 neighbours.
- Such a page's summary isn't corrected, and neither is a preference page or one with outside content.
- A term on more than 60 pages is taken for a common word, and none of them is corrected.
- Reviews by age take ten pages a day, so a folder of 300 quiet pages takes a month to go through once.
- With "Ask me first", ripples wait for an OK like other changes.
