//! The team's pipeline with a scripted brain and app (no network, no UI).

use super::*;
use crate::brain::agents::Agent;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Answers requests in order and remembers what it was asked.
struct Scripted {
    replies: Mutex<Vec<anyhow::Result<ChatReply>>>,
    asked: Mutex<Vec<ChatRequest>>,
}

impl Scripted {
    fn new(replies: Vec<anyhow::Result<ChatReply>>) -> Self {
        Self { replies: Mutex::new(replies.into_iter().rev().collect()), asked: Mutex::new(Vec::new()) }
    }
    fn asked(&self) -> Vec<ChatRequest> {
        self.asked.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Provider for Scripted {
    async fn chat(&self, req: ChatRequest, _on_chunk: &(dyn Fn(String) + Send + Sync)) -> anyhow::Result<ChatReply> {
        self.asked.lock().unwrap().push(req);
        self.replies.lock().unwrap().pop().unwrap_or_else(|| Ok(text("(no more script)")))
    }
}

fn text(t: &str) -> ChatReply {
    ChatReply { text: t.into(), usage: Usage { input: 10, output: 5, ..Default::default() }, ..Default::default() }
}

fn tool(name: &str, input: serde_json::Value) -> ChatReply {
    ChatReply { calls: vec![ToolCall { id: "c1".into(), name: name.into(), input: Ok(input) }], ..Default::default() }
}

const DRAFT1: &str = "# ລົດຄັນສຸດທ້າຍ\n\nLogline: ຊ່າງລົດໜຸ່ມຕ້ອງສ້ອມ Vios ຄັນເກົ່າຂອງພໍ່ກ່ອນງານແຕ່ງ.";
const DRAFT2: &str = "# ລົດຄັນສຸດທ້າຍ\n\nLogline: ຊ່າງລົດໜຸ່ມຕ້ອງສ້ອມ Vios ຄັນເກົ່າຂອງພໍ່ກ່ອນງານແຕ່ງ. ຈຸດຈົບ: ລາວຂັບພາແມ່ໄປງານເອງ.";
const FAIL: &str = r#"{"pass": false, "problems": ["ຈຸດຈົບອ່ອນ"]}"#;
const PASS: &str = r#"{"pass": true, "problems": []}"#;

#[derive(Default)]
struct FakeIo {
    stages: Mutex<Vec<Stage>>,
    calls: Mutex<Vec<String>>,
    tokens: Mutex<u64>,
    cancel: AtomicBool,
    /// Cancel when this stage is reached.
    cancel_at: Option<Stage>,
}

#[async_trait::async_trait]
impl JobIo for FakeIo {
    async fn tool(&self, call: &ToolCall) -> ToolResult {
        self.calls.lock().unwrap().push(call.name.clone());
        ToolResult { call_id: call.id.clone(), text: "<web_page>Vios 2012: oil 0W-20</web_page>".into(), image: None, is_error: false }
    }
    fn stage(&self, stage: Stage) {
        if self.cancel_at.as_ref() == Some(&stage) {
            self.cancel.store(true, Ordering::SeqCst);
        }
        self.stages.lock().unwrap().push(stage);
    }
    fn usage(&self, u: &Usage) {
        *self.tokens.lock().unwrap() += u.input + u.output;
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

fn specs() -> Vec<ToolSpec> {
    vec![crate::tools::catalog::find("fetch_url").unwrap().spec()]
}

#[test]
fn a_draft_sent_back_once_is_fixed_and_passes() {
    tauri::async_runtime::block_on(a_draft_sent_back_once_is_fixed_and_passes_body());
}

async fn a_draft_sent_back_once_is_fixed_and_passes_body() {
    let brain = Scripted::new(vec![
        Ok(tool("fetch_url", json!({ "url": "https://example.com/vios" }))),
        Ok(text(DRAFT1)),
        Ok(text(FAIL)),
        Ok(text(DRAFT2)),
        Ok(text(PASS)),
    ]);
    let io = FakeIo::default();
    let out = produce(&brain, Agent::Creative, "ພล็อតໜັງສັ້ນເລື່ອງລົດ", &specs(), &io).await.unwrap();
    assert_eq!(out, Outcome { draft: DRAFT2.into(), problems_left: vec![], fixes: 1 });
    assert_eq!(
        *io.stages.lock().unwrap(),
        [Stage::Working { round: 0 }, Stage::Reviewing { round: 0 }, Stage::Working { round: 1 }, Stage::Reviewing { round: 1 }]
    );
    assert_eq!(*io.calls.lock().unwrap(), ["fetch_url"]);
    assert_eq!(*io.tokens.lock().unwrap(), 4 * 15, "every answered request counts");

    let asked = brain.asked();
    assert_eq!(asked.len(), 5);
    // The specialist: its own prompt, the brief, the tools, never memories.
    assert!(asked[0].system_stable.contains("agent-creative") && asked[0].system_memory.is_empty());
    assert!(asked[0].messages[0].content.contains("ພล็อតໜັງສັ້ນ") && asked[0].tools.len() == 1);
    // The tool result went back before the draft.
    assert!(asked[1].messages.last().unwrap().results[0].text.contains("0W-20"));
    // The critic: no tools, sees brief and draft.
    assert!(asked[2].system_stable.contains("agent-devil") && asked[2].tools.is_empty());
    assert!(asked[2].messages[0].content.contains(DRAFT1));
    // The fix round: what to change and the last draft.
    let fix = &asked[3].messages[0].content;
    assert!(fix.contains("- ຈຸດຈົບອ່ອນ") && fix.contains("<last_draft>") && fix.contains("Vios ຄັນເກົ່າ"), "{fix}");
}

#[test]
fn it_stops_after_the_last_fix_with_the_open_problems() {
    tauri::async_runtime::block_on(it_stops_after_the_last_fix_with_the_open_problems_body());
}

async fn it_stops_after_the_last_fix_with_the_open_problems_body() {
    let mut script = Vec::new();
    for _ in 0..=MAX_FIXES {
        script.push(Ok(text(DRAFT1)));
        script.push(Ok(text(FAIL)));
    }
    let brain = Scripted::new(script);
    let io = FakeIo::default();
    let out = produce(&brain, Agent::Creative, "ພล็อតໜັງສັ້ນ", &[], &io).await.unwrap();
    assert_eq!(out.fixes, MAX_FIXES);
    assert_eq!(out.problems_left, ["ຈຸດຈົບອ່ອນ"]);
    assert_eq!(brain.asked().len(), 2 * (MAX_FIXES + 1));
}

#[test]
fn the_verifier_sends_back_what_the_critic_let_through() {
    tauri::async_runtime::block_on(the_verifier_sends_back_what_the_critic_let_through_body());
}

async fn the_verifier_sends_back_what_the_critic_let_through_body() {
    let broken = "# ໄອຄອນ\n\nໄອຄອນໃໝ່ສຳລັບໜ້າຕັ້ງຄ່າ:\n\n```svg\n<svg viewBox=\"0 0 4 4\"><g></svg>\n```";
    let fixed = "# ໄອຄອນ\n\nໄອຄອນໃໝ່ສຳລັບໜ້າຕັ້ງຄ່າ:\n\n```svg\n<svg viewBox=\"0 0 4 4\"><g/></svg>\n```";
    let brain = Scripted::new(vec![Ok(text(broken)), Ok(text(PASS)), Ok(text(fixed)), Ok(text(PASS))]);
    let io = FakeIo::default();
    let out = produce(&brain, Agent::Design, "ໄອຄອນ", &[], &io).await.unwrap();
    assert_eq!((out.draft.as_str(), out.fixes), (fixed, 1));
    assert!(brain.asked()[2].messages[0].content.contains("SVG drawing 1 is not valid"));
}

#[test]
fn tools_stop_after_the_round_limit() {
    tauri::async_runtime::block_on(tools_stop_after_the_round_limit_body());
}

async fn tools_stop_after_the_round_limit_body() {
    let mut script: Vec<_> = (0..TOOL_ROUNDS).map(|_| Ok(tool("fetch_url", json!({ "url": "https://example.com" })))).collect();
    script.push(Ok(text(DRAFT1)));
    script.push(Ok(text(PASS)));
    let brain = Scripted::new(script);
    let io = FakeIo::default();
    let out = produce(&brain, Agent::Research, "ຂ່າວລົດ", &specs(), &io).await.unwrap();
    assert_eq!(out.draft, DRAFT1);
    assert_eq!(io.calls.lock().unwrap().len(), TOOL_ROUNDS);
    let last_draft_req = &brain.asked()[TOOL_ROUNDS];
    assert!(last_draft_req.tools.is_empty(), "the last round has no tools");
}

#[test]
fn cancel_and_brain_errors_end_the_job() {
    tauri::async_runtime::block_on(cancel_and_brain_errors_end_the_job_body());
}

async fn cancel_and_brain_errors_end_the_job_body() {
    let brain = Scripted::new(vec![Ok(text(DRAFT1)), Ok(text(FAIL))]);
    let io = FakeIo { cancel_at: Some(Stage::Reviewing { round: 0 }), ..Default::default() };
    assert_eq!(produce(&brain, Agent::Dev, "ເວັບ", &[], &io).await, Err(JobError::Cancelled));
    assert_eq!(brain.asked().len(), 1, "nothing asked after the cancel");

    let brain = Scripted::new(vec![Err(anyhow::anyhow!("HTTP 401: invalid x-api-key"))]);
    let io = FakeIo::default();
    assert!(matches!(produce(&brain, Agent::Dev, "ເວັບ", &[], &io).await, Err(JobError::Brain(_))));
}
