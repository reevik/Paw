//! Compaction: a tab's conversation is sent with every model call, so a long
//! one costs more with every prompt. When the last call's context passed the
//! threshold, the older part is summarized by the tab's own model and the
//! conversation becomes the summary plus the last few turns, which later
//! calls send (and cache) as their stable start.
//!
//! The summary is written from a plain-text transcript of the older part, so
//! it works the same for every provider. The turns kept verbatim lose their
//! thinking blocks and provider items: Claude binds a thinking block to the
//! exact conversation before it, and that changed under them (text and tool
//! calls stay). What was summarized is kept apart for reading the
//! conversation back (`conversation_lines`), never sent again.

use rig_core::message::{AssistantContent, Message, UserContent};

use super::{clip, tool_result_text};

/// The summary's user message starts with this (how it's told apart).
pub const SUMMARY_HEAD: &str = "[Summary of the earlier part of this conversation, written when it got long.]";
/// The reply that follows the summary, so the turns still alternate.
pub const SUMMARY_ACK: &str = "(I have the summary of our earlier conversation and go on from there.)";
/// Turns kept verbatim after the summary, at most.
pub const KEEP_TURNS: usize = 2;

/// What the summarizer is asked (after the transcript).
pub const SUMMARIZE: &str = "Above is the earlier part of a conversation between a user and you, a coding agent working in their project \
(tool calls and their output are shortened). It is being compacted: your summary replaces it, and the conversation goes on from the summary \
plus its most recent turns.\n\n\
Summarize the transcript inside <summary></summary> tags. Include relevant information in the summary such that this conversation will be \
continued by a new context window without needing to redo work or be reprovided with relevant constraints or context. Be sure to preserve: \
(1) any difficulties or problems that came up, and how they were handled or resolved; (2) any possibilities, options, or approaches that were \
raised, tried, or set aside, and why; (3) anything that was asked for, decided, agreed, ruled out, or established as a preference, constraint, \
or boundary - stated exactly; (4) exactly where things stand now - what has been covered, settled, or completed so far, including the files \
read, changed or created and the commands that mattered; (5) anything still open, unresolved, promised, or expected to happen next; \
(6) specific details that would be hard to reconstruct - names, paths, numbers, dates, exact wording, links or references - kept exactly. \
Be complete on these even at the cost of length; keep everything else concise. Weight the two voices differently: keep what the user said, \
asked for, shared, or established carefully and close to their own words; your own explanations and reasoning can be condensed much further, \
to what they concluded or produced - as long as nothing in the six items above is dropped. Do not call any tools while writing this summary; \
respond with text only.";

/// The summarizer's system prompt.
pub const SUMMARIZER: &str = "You write the summary that replaces the earlier part of a long conversation between a user and a coding agent, \
so the agent can go on without it. Write it in the language the conversation is in.";

/// Tool output and call arguments are shortened to this in the transcript.
const TOOL_CLIP: usize = 2_000;

/// Is this the summary's user message?
pub fn is_summary(m: &Message) -> bool {
    matches!(m, Message::User { content } if matches!(content.first(), Some(UserContent::Text(t)) if t.text.starts_with(SUMMARY_HEAD)))
}

/// Is this the reply that follows the summary?
pub fn is_ack(m: &Message) -> bool {
    matches!(m, Message::Assistant(a) if a.content.len() == 1 && matches!(&a.content[0], AssistantContent::Text(t) if t.text == SUMMARY_ACK))
}

/// A prompt the user sent (not tool results): where a turn starts.
fn starts_turn(m: &Message) -> bool {
    match m {
        Message::User { content } => {
            content.iter().any(|c| matches!(c, UserContent::Text(_))) && !content.iter().any(|c| matches!(c, UserContent::ToolResult(_)))
        }
        _ => false,
    }
}

/// About how many tokens these messages take (four characters a token).
pub fn estimate(messages: &[Message]) -> u64 {
    let mut chars = 0usize;
    let mut extra = 0u64;
    for m in messages {
        match m {
            Message::System { content } => chars += content.len(),
            Message::User { content } => {
                for c in content {
                    match c {
                        UserContent::Text(t) => chars += t.text.len(),
                        UserContent::ToolResult(r) => chars += tool_result_text(&r.content).len(),
                        _ => extra += 1_500,
                    }
                }
            }
            Message::Assistant(a) => {
                for c in &a.content {
                    match c {
                        AssistantContent::Text(t) => chars += t.text.len(),
                        AssistantContent::ToolCall(call) => {
                            chars += call.function.name.len() + serde_json::to_string(&call.function.arguments).map_or(0, |s| s.len())
                        }
                        AssistantContent::Reasoning(r) => chars += r.text.len(),
                        AssistantContent::Image(_) => extra += 1_500,
                        _ => {}
                    }
                }
            }
        }
    }
    chars as u64 / 4 + extra
}

/// Where the kept part starts: at most `KEEP_TURNS` whole turns from the
/// end, together no bigger than `budget` tokens. `history.len()` when no
/// turn fits (everything is summarized), and `None` when there is nothing
/// new to summarize.
pub fn split(history: &[Message], budget: u64) -> Option<usize> {
    let starts: Vec<usize> = (0..history.len()).filter(|&i| starts_turn(&history[i]) && !is_summary(&history[i])).collect();
    // Something before `end` that no summary covers yet.
    let fresh = |end: usize| history[..end].iter().any(|m| !is_summary(m) && !is_ack(m));
    let mut at = history.len();
    for &s in starts.iter().rev().take(KEEP_TURNS) {
        if estimate(&history[s..]) > budget || !fresh(s) {
            break;
        }
        at = s;
    }
    fresh(at).then_some(at)
}

/// A kept turn as it goes on after the summary: no thinking, no provider
/// items (they belonged to the conversation before it).
pub fn keep(messages: &[Message]) -> Vec<Message> {
    messages
        .iter()
        .filter_map(|m| match m {
            Message::Assistant(a) => {
                let content: Vec<AssistantContent> = a
                    .content
                    .iter()
                    .filter(|c| !matches!(c, AssistantContent::Reasoning(_) | AssistantContent::Opaque(_)))
                    .cloned()
                    .map(AssistantContent::into_canonical)
                    .collect();
                (!content.is_empty()).then(|| Message::Assistant(a.clone().with_content(content).with_origin(None)))
            }
            m => Some(m.clone()),
        })
        .collect()
}

/// The older part as a plain transcript for the summarizer.
/// The most characters a tab's title has; longer ones end in "...".
pub const TITLE_MAX: usize = 50;

/// What a session is about, for its tab: asked once its conversation shows it.
pub const TITLE: &str = "You name the sessions of a coding agent for its tab bar. Read the conversation and reply with only a \
title saying what the session is about: a few words, at most 50 characters, in the language the user writes in, no quotes, \
no period at the end. If the conversation doesn't show yet what it's about (only a greeting, a test message, a question \
with no subject), reply with exactly: UNCLEAR";

/// A title cut to `TITLE_MAX` characters, with "..." when it was longer.
pub fn clip_title(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= TITLE_MAX {
        return s.to_string();
    }
    let cut: String = s.chars().take(TITLE_MAX - 3).collect();
    format!("{}...", cut.trim_end())
}

/// The title in the model's reply; None when it said the subject isn't clear yet.
pub fn title_of(reply: &str) -> Option<String> {
    let line = reply.lines().map(str::trim).find(|l| !l.is_empty())?;
    let line = line.strip_prefix("Title:").or_else(|| line.strip_prefix("title:")).unwrap_or(line).trim();
    let line = line.trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '*' | '“' | '”' | '„' | '«' | '»')).trim();
    let line = line.trim_end_matches('.').trim();
    if line.is_empty() || line.eq_ignore_ascii_case("unclear") {
        return None;
    }
    Some(clip_title(line))
}

/// A conversation to name: its start and its latest part, when it's long.
pub fn title_transcript(messages: &[Message]) -> String {
    const HALF: usize = 6_000;
    let t = transcript(messages);
    if t.chars().count() <= 2 * HALF {
        return t;
    }
    let head: String = t.chars().take(HALF).collect();
    let n = t.chars().count();
    let tail: String = t.chars().skip(n - HALF).collect();
    format!("{head}\n\n[…]\n\n{tail}")
}

pub fn transcript(messages: &[Message]) -> String {
    let mut out = String::new();
    for m in messages {
        if is_ack(m) {
            continue;
        }
        match m {
            Message::System { content } => out.push_str(&format!("[System]\n{content}\n\n")),
            Message::User { content } => {
                for c in content {
                    match c {
                        UserContent::Text(t) if t.text.starts_with(SUMMARY_HEAD) => out.push_str(&format!("{}\n\n", t.text)),
                        UserContent::Text(t) => out.push_str(&format!("[User]\n{}\n\n", t.text)),
                        UserContent::ToolResult(r) => {
                            let label = if r.is_error { "Tool error" } else { "Tool result" };
                            out.push_str(&format!("[{label}]\n{}\n\n", clip(&tool_result_text(&r.content), TOOL_CLIP)));
                        }
                        UserContent::Image(_) => out.push_str("[User shared an image]\n\n"),
                        _ => out.push_str("[User shared a file]\n\n"),
                    }
                }
            }
            Message::Assistant(a) => {
                for c in &a.content {
                    match c {
                        AssistantContent::Text(t) if !t.text.trim().is_empty() => out.push_str(&format!("[Assistant]\n{}\n\n", t.text.trim())),
                        AssistantContent::ToolCall(call) => {
                            let args = serde_json::to_string(&call.function.arguments).unwrap_or_default();
                            out.push_str(&format!("[Assistant called {}]\n{}\n\n", call.function.name, clip(&args, TOOL_CLIP)));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    out
}

/// The summary out of the summarizer's reply (inside `<summary>` when it
/// used the tags).
pub fn summary_of(reply: &str) -> Option<String> {
    let inner = match (reply.find("<summary>"), reply.rfind("</summary>")) {
        (Some(a), Some(b)) if b > a => &reply[a + "<summary>".len()..b],
        (Some(a), None) => &reply[a + "<summary>".len()..],
        _ => reply,
    };
    let s = inner.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// The conversation after compaction: the summary, its reply, the kept turns.
pub fn compacted(summary: &str, kept: &[Message]) -> Vec<Message> {
    let mut out = vec![Message::user(format!("{SUMMARY_HEAD}\n\n{summary}")), Message::assistant(SUMMARY_ACK)];
    out.extend(keep(kept));
    out
}
