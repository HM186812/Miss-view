//! The team's job queue: dispatch_agent starts a job in the background
//! (at most MAX_RUNNING at once), each change of stage goes to the UI as
//! "agent-jobs", the stop key cancels them all. Jobs live for the session.

use super::pipeline::{self, JobError, JobIo};
use super::{note_content, Agent, JobView, Stage, MAX_RUNNING};
use crate::brain::commands::BrainState;
use crate::brain::usage::Usage;
use crate::brain::{make_team_provider, mode, secrets, Settings, ToolCall, ToolResult};
use crate::tools::job_call::{self, JobCtx, SaveError};
use crate::tools::ToolState;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Semaphore;

/// Unfinished jobs allowed at once (running + waiting).
const MAX_OPEN: usize = 6;

pub struct AgentState {
    jobs: Mutex<Vec<JobView>>,
    cancels: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    next: AtomicU64,
    slots: Arc<Semaphore>,
}

impl Default for AgentState {
    fn default() -> Self {
        Self { jobs: Mutex::new(Vec::new()), cancels: Mutex::new(HashMap::new()), next: AtomicU64::new(1), slots: Arc::new(Semaphore::new(MAX_RUNNING)) }
    }
}

impl AgentState {
    fn list(&self) -> Vec<JobView> {
        self.jobs.lock().map(|j| j.clone()).unwrap_or_default()
    }

    fn open_jobs(&self) -> usize {
        self.list().iter().filter(|j| !j.stage.finished()).count()
    }
}

fn set_stage(app: &AppHandle, id: u64, stage: Stage) {
    let st = app.state::<AgentState>();
    if let Ok(mut jobs) = st.jobs.lock() {
        if let Some(j) = jobs.iter_mut().find(|j| j.id == id) {
            // A cancelled job stays cancelled.
            if j.stage == Stage::Cancelled {
                return;
            }
            j.stage = stage;
        }
    }
    let _ = app.emit("agent-jobs", st.list());
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The dispatch_agent tool. Blocking context (the tool thread): starts the job and returns.
pub fn dispatch(app: &AppHandle, input: &Value) -> Result<String, String> {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let raw_agent = s("agent");
    let (agent, custom_label, custom_prompt, custom_section) = match Agent::from_id(&raw_agent) {
        Some(a) => (a, None, None, None),
        None => match super::custom::find(app, &raw_agent) {
            Some(c) => (Agent::Research, Some(c.label.clone()), Some(c.system_prompt()), Some(c.default_section)),
            None => return Err(format!("unknown agent '{raw_agent}'; use dev, design, creative, research, test or a custom agent id")),
        },
    };
    let (title, brief, mut section) = (s("title"), s("brief"), s("section"));
    if section.is_empty() {
        if let Some(cs) = custom_section {
            section = cs;
        }
    }
    if title.is_empty() || brief.chars().count() < 10 {
        return Err("give the job a title and a brief with what to make".into());
    }
    let project = match (agent, s("project").as_str()) {
        (Agent::Test, "") => return Err("a test job needs the project's folder (project: full path); ask the user where it is".into()),
        (Agent::Test, raw) => {
            let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default();
            Some(crate::tools::project::check_root(raw, &home)?)
        }
        _ => None,
    };
    if agent == Agent::Test {
        // Test reports are documents.
        section = "documents".into();
    }
    let brain = app.state::<BrainState>();
    let (settings, key) = {
        let mem = brain.mem();
        let settings = mode::active(app, &mem).1.ok_or("no brain is set up yet")?;
        let key = secrets::get(&settings.provider);
        (settings, key)
    };
    if key.is_none() && mode::needs_key(&settings.provider) {
        return Err("the brain has no API key".into());
    }
    let display_agent = custom_label.clone().unwrap_or_else(|| format!("agent-{}", agent.id()));
    let id = start(
        app,
        agent,
        Job {
            title: title.clone(),
            brief,
            section,
            project,
            start_round: 0,
            resume_feedback: None,
            custom_label,
            custom_prompt,
        },
        settings,
        key,
    )?;
    let waiting = app.state::<AgentState>().open_jobs() > MAX_RUNNING;
    Ok(format!(
        "Job {id} started: {display_agent} is working on “{title}” in the background{}. agent-devil checks it, then the user is asked before it is saved. \
         Tell the user in one short sentence; you'll see progress with agent_jobs.",
        if waiting { " (it waits for a free place first)" } else { "" }
    ))
}

pub struct Job {
    pub title: String,
    pub brief: String,
    pub section: String,
    /// agent-test: the project folder.
    pub project: Option<std::path::PathBuf>,
    /// Resume point from a saved checkpoint (0 = fresh).
    pub start_round: usize,
    /// Prior draft & reviewer problems when resuming from a checkpoint.
    pub resume_feedback: Option<(String, Vec<String>)>,
    /// Custom specialist label & system prompt (None = built-in agent).
    pub custom_label: Option<String>,
    pub custom_prompt: Option<String>,
}

/// Queue a job on `settings`' brain and start it in the background; returns its id.
pub fn start(app: &AppHandle, agent: Agent, job: Job, settings: Settings, key: Option<String>) -> Result<u64, String> {
    let st = app.state::<AgentState>();
    if st.open_jobs() >= MAX_OPEN {
        return Err(format!("your team already has {MAX_OPEN} jobs open; wait for some to finish"));
    }
    let id = st.next.fetch_add(1, Ordering::SeqCst);
    let cancel = Arc::new(AtomicBool::new(false));
    st.cancels.lock().unwrap().insert(id, cancel.clone());
    let label_str: &'static str = match &job.custom_label {
        Some(l) => Box::leak(l.clone().into_boxed_str()),
        None => agent.label(),
    };
    st.jobs.lock().unwrap().push(JobView {
        id,
        agent,
        label: label_str,
        title: job.title.clone(),
        section: job.section.clone(),
        stage: Stage::Queued,
        started: unix_now(),
    });
    let _ = app.emit("agent-jobs", st.list());
    tauri::async_runtime::spawn(run_job(app.clone(), id, agent, job, settings, key, cancel));
    Ok(id)
}

/// Where job `id` is now.
pub fn stage_of(app: &AppHandle, id: u64) -> Option<Stage> {
    app.state::<AgentState>().list().into_iter().find(|j| j.id == id).map(|j| j.stage)
}

/// Cancel one job (the jobs bar's ✕, or the smoke test).
pub fn cancel_job(app: &AppHandle, id: u64) {
    cancel(app, &app.state::<AgentState>(), id);
}

async fn run_job(app: AppHandle, id: u64, agent: Agent, job: Job, settings: Settings, key: Option<String>, cancel: Arc<AtomicBool>) {
    let st = app.state::<AgentState>();
    let watch = {
        let c = cancel.clone();
        async move {
            while !c.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    };
    let permit = tokio::select! {
        p = st.slots.clone().acquire_owned() => p.ok(),
        _ = watch => None,
    };
    let stage = match permit {
        None => Stage::Cancelled,
        Some(_permit) => work(&app, id, agent, &job, &settings, key, &cancel).await,
    };
    set_stage(&app, id, stage);
    st.cancels.lock().unwrap().remove(&id);
}

async fn work(app: &AppHandle, id: u64, agent: Agent, job: &Job, settings: &Settings, key: Option<String>, cancel: &Arc<AtomicBool>) -> Stage {
    let http = app.state::<BrainState>().http.clone();
    let provider = make_team_provider(http, settings, key);
    let names = agent.tools();
    let tools = app.state::<ToolState>().offered_for(&names);
    let ctx = JobCtx::new(agent.label(), names, cancel.clone(), job.project.clone());
    let io = AppIo {
        app: app.clone(),
        id,
        agent,
        job_title: job.title.clone(),
        job_brief: job.brief.clone(),
        job_section: job.section.clone(),
        job_project: job.project.as_ref().map(|p| p.to_string_lossy().into_owned()),
        ctx,
        settings: settings.clone(),
    };
    let cp_id = crate::brain::checkpoint::job_checkpoint_id(id);
    // Save initial checkpoint right away so even a round-0 crash is recoverable.
    io.checkpoint(job.start_round, job.resume_feedback.as_ref().map(|(d, _)| d.as_str()), job.resume_feedback.as_ref().map(|(_, p)| p.as_slice()).unwrap_or(&[]));
    let brief = match &job.project {
        Some(p) => format!("{}\n\nProject folder: {}", job.brief, crate::tools::project::display(p)),
        None => job.brief.clone(),
    };
    let stage = match pipeline::produce_from(
        &*provider,
        agent,
        &brief,
        &tools,
        &io,
        job.start_round,
        job.resume_feedback.clone(),
        job.custom_prompt.as_deref(),
    )
    .await
    {
        Err(JobError::Cancelled) => Stage::Cancelled,
        Err(JobError::Brain(e)) => Stage::Failed { why: e.to_string(), error: Some(e) },
        Ok(outcome) => {
            set_stage(app, id, Stage::Saving);
            let content = note_content(agent, &outcome);
            // A whole web page (dev, design) is also saved as .html, to open in the browser.
            let page = matches!(agent, Agent::Dev | Agent::Design).then(|| super::web_page_in(&outcome.draft)).flatten();
            match job_call::save(app, agent.label(), &job.section, &job.title, &content, page.as_deref(), cancel).await {
                Ok(path) => Stage::Done { path: path.to_string_lossy().into_owned(), problems: outcome.problems_left.len() },
                Err(SaveError::Denied) => Stage::NotSaved,
                Err(SaveError::Cancelled) => Stage::Cancelled,
                Err(SaveError::Failed(why)) => Stage::Failed { error: None, why },
            }
        }
    };
    let brain = app.state::<BrainState>();
    let mem = brain.mem();
    match &stage {
        Stage::Failed { why, .. } => {
            if let Ok(Some((_, json))) = mem.load_checkpoint(&cp_id) {
                let _ = mem.save_checkpoint(&cp_id, "job", &job.title, 0, &json, why);
            }
        }
        _ => {
            let _ = mem.delete_checkpoint(&cp_id);
        }
    }
    crate::brain::checkpoint::emit_checkpoints(app, &mem);
    stage
}

struct AppIo {
    app: AppHandle,
    id: u64,
    agent: Agent,
    job_title: String,
    job_brief: String,
    job_section: String,
    job_project: Option<String>,
    ctx: JobCtx,
    settings: Settings,
}

#[async_trait::async_trait]
impl JobIo for AppIo {
    async fn tool(&self, call: &ToolCall) -> ToolResult {
        job_call::run(&self.app, &self.ctx, call).await
    }

    fn stage(&self, stage: Stage) {
        set_stage(&self.app, self.id, stage);
    }

    fn usage(&self, u: &Usage) {
        if !u.is_empty() {
            let _ = self.app.state::<BrainState>().mem().add_usage(&self.settings.provider, &self.settings.model, u);
        }
    }

    fn cancelled(&self) -> bool {
        self.ctx.cancel.load(Ordering::SeqCst)
    }

    fn checkpoint(&self, round: usize, draft: Option<&str>, problems: &[String]) {
        let cp = crate::brain::checkpoint::JobCheckpoint {
            agent: self.agent.id().into(),
            title: self.job_title.clone(),
            brief: self.job_brief.clone(),
            section: self.job_section.clone(),
            project: self.job_project.clone(),
            round,
            draft: draft.map(str::to_string),
            problems: problems.to_vec(),
        };
        if let Ok(json) = serde_json::to_string(&cp) {
            let cp_id = crate::brain::checkpoint::job_checkpoint_id(self.id);
            let _ = self.app.state::<BrainState>().mem().save_checkpoint(&cp_id, "job", &self.job_title, 0, &json, "");
        }
    }
}

/// The stop key: cancel every job.
pub fn cancel_all(app: &AppHandle) {
    let Some(st) = app.try_state::<AgentState>() else { return };
    let ids: Vec<u64> = st.cancels.lock().map(|c| c.keys().copied().collect()).unwrap_or_default();
    for id in ids {
        cancel(app, &st, id);
    }
}

fn cancel(app: &AppHandle, st: &AgentState, id: u64) {
    if let Some(c) = st.cancels.lock().unwrap().get(&id) {
        c.store(true, Ordering::SeqCst);
    }
    let open = st.list().iter().any(|j| j.id == id && !j.stage.finished());
    if open {
        set_stage(app, id, Stage::Cancelled);
    }
}

/// The agent_jobs tool: this session's jobs, newest last.
pub fn jobs_text(app: &AppHandle) -> String {
    let jobs = app.state::<AgentState>().list();
    if jobs.is_empty() {
        return "Your team has no jobs this session.".into();
    }
    let lines: Vec<String> = jobs.iter().map(|j| format!("- job {} · agent-{} · “{}”: {}", j.id, j.agent.id(), j.title, j.stage.describe())).collect();
    format!("Your team's jobs this session:\n{}", lines.join("\n"))
}

#[tauri::command]
pub fn agent_jobs_list(state: State<'_, AgentState>) -> Vec<JobView> {
    state.list()
}

#[tauri::command]
pub fn agent_job_cancel(app: AppHandle, state: State<'_, AgentState>, id: u64) {
    cancel(&app, &state, id);
}

/// Resume a failed or interrupted team job from its last SQLite checkpoint.
#[tauri::command]
pub fn agent_job_resume(app: AppHandle, id: String) -> Result<u64, String> {
    let brain = app.state::<BrainState>();
    let (cp, settings, key) = {
        let mem = brain.mem();
        let Some((kind, json)) = mem.load_checkpoint(&id).map_err(|e| e.to_string())? else {
            return Err("ບໍ່ພົບ checkpoint ຂອງວຽກນີ້".into());
        };
        if kind != "job" {
            return Err("checkpoint ນີ້ບໍ່ແມ່ນວຽກຂອງທີມ".into());
        }
        let cp: crate::brain::checkpoint::JobCheckpoint = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        let settings = mode::active(&app, &mem).1.ok_or("no brain is set up yet")?;
        let key = secrets::get(&settings.provider);
        let _ = mem.delete_checkpoint(&id);
        crate::brain::checkpoint::emit_checkpoints(&app, &mem);
        (cp, settings, key)
    };
    if key.is_none() && mode::needs_key(&settings.provider) {
        return Err("the brain has no API key".into());
    }
    let agent = Agent::from_id(&cp.agent).ok_or("unknown agent in checkpoint")?;
    let resume_feedback = cp.draft.map(|d| (d, cp.problems));
    start(
        &app,
        agent,
        Job {
            title: cp.title,
            brief: cp.brief,
            section: cp.section,
            project: cp.project.map(std::path::PathBuf::from),
            start_round: cp.round,
            resume_feedback,
            custom_label: None,
            custom_prompt: None,
        },
        settings,
        key,
    )
}
