//! One job through the team: the specialist drafts (with read-only tools),
//! the verifier and agent-devil check it, the specialist fixes what they
//! found (at most MAX_FIXES times). Saving is the caller's part.

use super::{devil, verify, Agent, Stage};
use crate::brain::errors::{classify, BrainError};
use crate::brain::filter::ReplyFilter;
use crate::brain::usage::Usage;
use crate::brain::{ChatReply, ChatRequest, Msg, Provider, Role, ToolCall, ToolResult, ToolSpec};
use std::time::Duration;

/// Times a draft can go back to be fixed.
pub const MAX_FIXES: usize = 2;
/// Tool rounds per draft (reading news, pages, notes).
pub const TOOL_ROUNDS: usize = 6;
const DRAFT_TOKENS: u32 = 8_000;
const REVIEW_TOKENS: u32 = 1_500;

/// What the pipeline needs from the app (faked in tests).
#[async_trait::async_trait]
pub trait JobIo: Send + Sync {
    /// Run one of the team's tools (asks the user when its level says so).
    async fn tool(&self, call: &ToolCall) -> ToolResult;
    fn stage(&self, stage: Stage);
    /// Tokens a request used (counted in the month's spending).
    fn usage(&self, u: &Usage);
    fn cancelled(&self) -> bool;
}

/// How a job can end before it is saved.
#[derive(Debug, Clone, PartialEq)]
pub enum JobError {
    Cancelled,
    Brain(BrainError),
}

/// The work after the last check.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub draft: String,
    /// What the checks still found after the last fix (empty = passed).
    pub problems_left: Vec<String>,
    /// How many times it went back to be fixed.
    pub fixes: usize,
}

pub async fn produce(provider: &dyn Provider, agent: Agent, brief: &str, tools: &[ToolSpec], io: &dyn JobIo) -> Result<Outcome, JobError> {
    let mut feedback: Option<(String, Vec<String>)> = None;
    let mut round = 0;
    loop {
        io.stage(Stage::Working { round });
        let draft = draft(provider, agent, brief, feedback.as_ref(), tools, io).await?;
        let mut problems = verify::check(&draft);
        io.stage(Stage::Reviewing { round });
        let verdict = review(provider, agent, brief, &draft, io).await?;
        let pass = verdict.pass && problems.is_empty();
        problems.extend(verdict.problems);
        if pass || round == MAX_FIXES {
            return Ok(Outcome { draft, problems_left: if pass { Vec::new() } else { problems }, fixes: round });
        }
        feedback = Some((draft, problems));
        round += 1;
    }
}

/// The first message a specialist gets: the brief, and on a fix round the
/// last draft with what to change.
pub fn work_request(brief: &str, feedback: Option<&(String, Vec<String>)>) -> String {
    let mut s = format!("<brief>\n{}\n</brief>", brief.trim());
    if let Some((draft, problems)) = feedback {
        s.push_str(&format!(
            "\n\nYour last draft was sent back. Deliver the whole piece again with these fixed:\n{}\n\n<last_draft>\n{}\n</last_draft>",
            problems.iter().map(|p| format!("- {p}")).collect::<Vec<_>>().join("\n"),
            draft.trim()
        ));
    }
    s
}

async fn draft(
    provider: &dyn Provider,
    agent: Agent,
    brief: &str,
    feedback: Option<&(String, Vec<String>)>,
    tools: &[ToolSpec],
    io: &dyn JobIo,
) -> Result<String, JobError> {
    let mut req = ChatRequest {
        system_stable: agent.system_prompt(),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, work_request(brief, feedback))],
        max_tokens: DRAFT_TOKENS,
        tools: tools.to_vec(),
    };
    let mut rounds = 0;
    loop {
        compact_old_results(&mut req.messages);
        let reply = ask(provider, &req, io).await?;
        if reply.calls.is_empty() || rounds >= agent.tool_rounds() {
            return Ok(ReplyFilter::clean(&reply.text).0);
        }
        rounds += 1;
        let mut asst = Msg::new(Role::Assistant, reply.text.clone());
        asst.calls = reply.calls.clone();
        asst.raw = reply.raw.clone();
        req.messages.push(asst);
        let mut results = Msg::new(Role::User, "");
        for call in &reply.calls {
            let r = if reply.truncated {
                ToolResult { call_id: call.id.clone(), text: "Your output was cut off, so this call was not run.".into(), image: None, is_error: true }
            } else {
                io.tool(call).await
            };
            results.results.push(r);
        }
        if io.cancelled() {
            return Err(JobError::Cancelled);
        }
        req.messages.push(results);
        if rounds == agent.tool_rounds() {
            // Last round: write the piece with what was found.
            req.tools.clear();
            req.messages.push(Msg::new(Role::User, "No more tools now: deliver the finished piece."));
        }
    }
}

/// Tool results the model has already seen this many rounds ago get shortened.
const KEEP_FULL_ROUNDS: usize = 2;
/// What is left of an older result.
pub const OLD_RESULT_CHARS: usize = 1_200;

/// Keep the prompt small as tools pile up (plan CLIs resend the whole job
/// every round): results older than the last KEEP_FULL_ROUNDS rounds keep
/// only their start, with a note that they can be read again.
pub fn compact_old_results(messages: &mut [Msg]) {
    let with_results: Vec<usize> = messages.iter().enumerate().filter(|(_, m)| !m.results.is_empty()).map(|(i, _)| i).collect();
    let old = with_results.len().saturating_sub(KEEP_FULL_ROUNDS);
    for &i in &with_results[..old] {
        for r in &mut messages[i].results {
            // Test command output is evidence for the report: keep more of it.
            let keep = if r.text.starts_with("Ran `") { OLD_RESULT_CHARS * 4 } else { OLD_RESULT_CHARS };
            if r.text.chars().count() > keep + 100 {
                let start: String = r.text.chars().take(keep).collect();
                r.text = format!("{start}\n… (shortened to keep the job small: call the tool again if you need the rest; your notes so far still stand)");
            }
        }
    }
}

async fn review(provider: &dyn Provider, agent: Agent, brief: &str, draft: &str, io: &dyn JobIo) -> Result<devil::Verdict, JobError> {
    let req = ChatRequest {
        system_stable: devil::SYSTEM.to_string(),
        system_memory: String::new(),
        messages: vec![Msg::new(Role::User, devil::request(agent, brief, draft))],
        max_tokens: REVIEW_TOKENS,
        tools: Vec::new(),
    };
    let reply = ask(provider, &req, io).await?;
    Ok(devil::Verdict::parse(&reply.text))
}

/// One request; gives up as soon as the job is cancelled.
async fn ask(provider: &dyn Provider, req: &ChatRequest, io: &dyn JobIo) -> Result<ChatReply, JobError> {
    if io.cancelled() {
        return Err(JobError::Cancelled);
    }
    let watch = async {
        while !io.cancelled() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    let reply = tokio::select! {
        r = provider.chat(req.clone(), &|_| {}) => r,
        _ = watch => return Err(JobError::Cancelled),
    };
    let reply = reply.map_err(|e| JobError::Brain(classify(&e)))?;
    io.usage(&reply.usage);
    Ok(reply)
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
