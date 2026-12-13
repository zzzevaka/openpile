//! Local AI: supervises llama-server / whisper-server processes and talks to them over HTTP.

mod language;
pub mod models;
pub mod prompts;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use putonstack_core::reminder::Spoken;
use putonstack_core::{AiOutput, CaptureKind, Job, MAX_SUGGESTED_TAGS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use models::{Downloader, InstalledModel};
use prompts::{PromptKind, Prompts};

const PROMPT_VERSION: &str = "card.v3";
/// One HTTP request to a model.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// Cold start of a model process, until /health is ok.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(180);
/// Upper bound for a whole job. Audio is the worst case: two cold starts
/// (whisper + llama) and two requests.
pub const JOB_TIMEOUT: Duration = Duration::from_secs(2 * STARTUP_TIMEOUT.as_secs() + 2 * REQUEST_TIMEOUT.as_secs());
/// A model is unloaded this long after it finished its last request.
const IDLE_UNLOAD: Duration = Duration::from_secs(30);
/// Long side of the image sent to the VLM (limits visual tokens).
const VLM_IMAGE_PX: u32 = 1600;
const MAX_INPUT_CHARS: usize = 12_000;
/// Less text in a screenshot does not decide the language of its card.
const MIN_PICTURE_LETTERS: usize = 30;
const MIN_COMMENT_LETTERS: usize = 8;
/// A server log is started over when it has grown past this.
const MAX_LOG_BYTES: u64 = 5 << 20;

/// Start of the message of `AiError::ModelMissing`. Failed jobs keep the message
/// in the database; they are found by it when a model arrives.
pub const MODEL_MISSING: &str = "model file missing";

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("binary not found: {0}")]
    BinaryMissing(String),
    #[error("model file missing: {0}")]
    ModelMissing(String),
    #[error("runtime failed to start: {0}")]
    Startup(String),
    /// `ManagedServer::stop` was called while the model was loading.
    #[error("{0} was stopped")]
    Stopped(&'static str),
    #[error("runtime error: {0}")]
    Runtime(String),
    #[error("bad model output: {0}")]
    BadOutput(String),
    /// Message code, translated by the UI.
    #[error("{0}")]
    Code(&'static str),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl AiError {
    /// Errors worth a retry (process died, timeout) vs permanent ones.
    pub fn retryable(&self) -> bool {
        matches!(self, AiError::Runtime(_) | AiError::Startup(_) | AiError::Stopped(_))
    }
}

pub type Result<T> = std::result::Result<T, AiError>;

/// Models used until another one is selected.
pub struct Catalog;
impl Catalog {
    pub const VLM_FILE: &'static str = "Qwen3VL-4B-Instruct-Q4_K_M.gguf";
    pub const VLM_MMPROJ: &'static str = "mmproj-Qwen3VL-4B-Instruct-F16.gguf";
    pub const WHISPER_FILE: &'static str = "ggml-large-v3-turbo-q5_0.bin";
    /// Hugging Face repositories with these files.
    pub const VLM_REPO: &'static str = "Qwen/Qwen3-VL-4B-Instruct-GGUF";
    pub const WHISPER_REPO: &'static str = "ggerganov/whisper.cpp";
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeState {
    Stopped,
    Starting,
    Running,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeStatus {
    pub name: String,
    pub model: String,
    pub state: RuntimeState,
    pub pid: Option<u32>,
    pub model_present: bool,
    pub binary: Option<String>,
    pub idle_secs: Option<u64>,
    pub last_error: Option<String>,
}

struct Running {
    child: Child,
    port: u16,
    api_key: String,
    last_used: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerKind {
    Llama,
    Whisper,
}

/// Where a ManagedServer looks for its executable.
#[derive(Clone, Debug)]
pub enum BinarySource {
    /// Inside the app bundle, else (development) what scripts/bundle-runtime.sh built, else PATH.
    Lookup,
    Fixed(PathBuf),
}

/// One sidecar process: lazy start, health wait, idle unload, restart on crash.
pub struct ManagedServer {
    kind: ServerKind,
    name: &'static str,
    binary: BinarySource,
    model: std::sync::Mutex<InstalledModel>,
    logs_dir: PathBuf,
    inner: Mutex<Option<Running>>,
    starting: AtomicBool,
    /// Grows with every `stop`: a start in progress gives up when it changes.
    stops: AtomicUsize,
    /// Requests in flight: the idle reaper never stops a busy process.
    busy: AtomicUsize,
    last_error: std::sync::Mutex<Option<String>>,
}

pub fn find_binary(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Contents/Helpers: filled by scripts/bundle-runtime.sh.
            for p in [dir.join("../Helpers").join(name), dir.join(name)] {
                if p.is_file() {
                    return Some(p.canonicalize().unwrap_or(p));
                }
            }
        }
    }
    #[cfg(debug_assertions)]
    {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/runtime/Helpers").join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths).map(|d| d.join(name)).find(|p| p.is_file())
    })
}

fn free_port() -> Result<u16> {
    let l = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(l.local_addr()?.port())
}

/// Marks a request in flight for the lifetime of the guard.
struct BusyGuard<'a>(&'a AtomicUsize);
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct StartingFlag<'a>(&'a AtomicBool);
impl Drop for StartingFlag<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl ManagedServer {
    fn new(kind: ServerKind, binary: BinarySource, models_dir: &Path, logs_dir: PathBuf) -> Self {
        let name = match kind {
            ServerKind::Llama => "llama-server",
            ServerKind::Whisper => "whisper-server",
        };
        Self {
            kind,
            name,
            binary,
            model: std::sync::Mutex::new(models::default_model(kind, models_dir)),
            logs_dir,
            inner: Mutex::new(None),
            starting: AtomicBool::new(false),
            stops: AtomicUsize::new(0),
            busy: AtomicUsize::new(0),
            last_error: Default::default(),
        }
    }

    fn binary_path(&self) -> Option<PathBuf> {
        match &self.binary {
            BinarySource::Lookup => find_binary(self.name),
            BinarySource::Fixed(p) => p.is_file().then(|| p.clone()),
        }
    }

    fn model_files(&self) -> Vec<PathBuf> {
        self.model().paths
    }

    pub fn model(&self) -> InstalledModel {
        self.model.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Takes effect on the next start of the process; see `Ai::select_model`.
    fn set_model(&self, model: InstalledModel) {
        *self.model.lock().unwrap_or_else(|p| p.into_inner()) = model;
        self.set_error(None);
    }

    fn pid_file(&self) -> PathBuf {
        self.logs_dir.join(format!("{}.pid", self.name))
    }

    fn set_error(&self, e: Option<String>) {
        *self.last_error.lock().unwrap_or_else(|p| p.into_inner()) = e;
    }

    /// Kills a process left over from a previous app run (crash, kill -9),
    /// so a stray model does not keep ~7 GB of memory.
    fn kill_stale(&self) {
        let Ok(pid) = std::fs::read_to_string(self.pid_file()) else { return };
        let _ = std::fs::remove_file(self.pid_file());
        let Ok(pid) = pid.trim().parse::<u32>() else { return };
        // Only kill it if it still is our runtime (pids get reused).
        let out = std::process::Command::new("/bin/ps").args(["-p", &pid.to_string(), "-o", "command="]).output();
        if let Ok(out) = out {
            let cmd = String::from_utf8_lossy(&out.stdout);
            if cmd.contains(self.name) || self.binary_path().is_some_and(|b| cmd.contains(&*b.to_string_lossy())) {
                tracing::warn!("killing stale {} (pid {pid})", self.name);
                let _ = std::process::Command::new("/bin/kill").arg(pid.to_string()).status();
            }
        }
    }

    /// Returns (port, api_key, busy guard), starting the process if needed.
    async fn acquire(&self) -> Result<(u16, String, BusyGuard<'_>)> {
        self.busy.fetch_add(1, Ordering::SeqCst);
        let guard = BusyGuard(&self.busy);
        let (port, key) = self.ensure().await?;
        Ok((port, key, guard))
    }

    async fn ensure(&self) -> Result<(u16, String)> {
        let mut inner = self.inner.lock().await;
        if let Some(r) = inner.as_mut() {
            match r.child.try_wait() {
                Ok(None) => {
                    r.last_used = Instant::now();
                    return Ok((r.port, r.api_key.clone()));
                }
                _ => {
                    tracing::warn!("{} exited, restarting", self.name);
                    *inner = None;
                }
            }
        }
        // Reset by Drop: a job timeout may cancel this future mid-start.
        self.starting.store(true, Ordering::SeqCst);
        let flag = StartingFlag(&self.starting);
        let res = self.spawn().await;
        drop(flag);
        match res {
            Ok(r) => {
                self.set_error(None);
                let out = (r.port, r.api_key.clone());
                *inner = Some(r);
                Ok(out)
            }
            Err(e) => {
                if !matches!(e, AiError::Stopped(_)) {
                    self.set_error(Some(e.to_string()));
                }
                Err(e)
            }
        }
    }

    async fn spawn(&self) -> Result<Running> {
        let stops = self.stops.load(Ordering::SeqCst);
        let bin = self.binary_path().ok_or_else(|| AiError::BinaryMissing(self.name.into()))?;
        let files = self.model_files();
        if let Some(missing) = files.iter().find(|f| !f.is_file()) {
            return Err(AiError::ModelMissing(missing.display().to_string()));
        }
        let port = free_port()?;
        let api_key = uuid::Uuid::now_v7().simple().to_string();
        let mut cmd = Command::new(&bin);
        match self.kind {
            ServerKind::Llama => {
                cmd.arg("--model").arg(&files[0]).arg("--mmproj").arg(&files[1]);
                cmd.args(["-c", "8192", "-ngl", "99", "--host", "127.0.0.1", "--no-webui"]);
                cmd.args(["--port", &port.to_string(), "--api-key", &api_key]);
            }
            ServerKind::Whisper => {
                // whisper-server has no API key option; it listens on loopback only.
                cmd.arg("--model").arg(&files[0]);
                cmd.args(["--host", "127.0.0.1", "--port", &port.to_string(), "-l", "auto"]);
            }
        }
        std::fs::create_dir_all(&self.logs_dir)?;
        let log_path = self.logs_dir.join(format!("{}.log", self.name));
        if std::fs::metadata(&log_path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
            let _ = std::fs::remove_file(&log_path);
        }
        let log = std::fs::OpenOptions::new().create(true).append(true).open(log_path)?;
        cmd.stdout(Stdio::from(log.try_clone()?)).stderr(Stdio::from(log)).stdin(Stdio::null());
        cmd.kill_on_drop(true);
        tracing::info!("starting {} on port {}", self.name, port);
        let started = Instant::now();
        let mut child = cmd.spawn().map_err(|e| AiError::Startup(e.to_string()))?;
        if let Some(pid) = child.id() {
            let _ = std::fs::write(self.pid_file(), pid.to_string());
        }

        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/health");
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(AiError::Startup(format!(
                    "{} exited with {status}; see logs/{}.log",
                    self.name, self.name
                )));
            }
            if self.stops.load(Ordering::SeqCst) != stops {
                let _ = child.kill().await;
                let _ = std::fs::remove_file(self.pid_file());
                return Err(AiError::Stopped(self.name));
            }
            if started.elapsed() > STARTUP_TIMEOUT {
                let _ = child.kill().await;
                return Err(AiError::Startup(format!("{} health timeout", self.name)));
            }
            if let Ok(r) = client.get(&url).timeout(Duration::from_secs(2)).send().await {
                if r.status().is_success() {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        tracing::info!("{} ready in {:?}", self.name, started.elapsed());
        Ok(Running { child, port, api_key, last_used: Instant::now() })
    }

    async fn touch(&self) {
        if let Some(r) = self.inner.lock().await.as_mut() {
            r.last_used = Instant::now();
        }
    }

    /// Also ends a start in progress, which holds the lock until the model is
    /// loaded: quitting the app must not wait for that.
    pub async fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
        if let Some(mut r) = self.inner.lock().await.take() {
            tracing::info!("stopping {}", self.name);
            let _ = r.child.kill().await;
            let _ = std::fs::remove_file(self.pid_file());
        }
    }

    /// Returns true when the process was stopped.
    async fn stop_if_idle(&self, idle: Duration) -> bool {
        if self.busy.load(Ordering::SeqCst) > 0 {
            return false;
        }
        let mut inner = self.inner.lock().await;
        let Some(r) = inner.as_mut() else { return false };
        if r.last_used.elapsed() < idle {
            return false;
        }
        tracing::info!("{} idle for {:?}, unloading", self.name, idle);
        let _ = r.child.kill().await;
        *inner = None;
        let _ = std::fs::remove_file(self.pid_file());
        true
    }

    pub async fn status(&self) -> RuntimeStatus {
        // try_lock: while a start holds the lock, report from the flag.
        let (state, pid, idle) = match self.inner.try_lock() {
            Ok(mut g) => match g.as_mut() {
                Some(r) => match r.child.try_wait() {
                    Ok(None) => {
                        (RuntimeState::Running, r.child.id(), Some(r.last_used.elapsed().as_secs()))
                    }
                    _ => (RuntimeState::Stopped, None, None),
                },
                None => (RuntimeState::Stopped, None, None),
            },
            Err(_) if self.starting.load(Ordering::SeqCst) => (RuntimeState::Starting, None, None),
            Err(_) => (RuntimeState::Running, None, Some(0)),
        };
        RuntimeStatus {
            name: self.name.into(),
            model: self.model().label,
            state,
            pid,
            model_present: self.model_files().iter().all(|f| f.is_file()),
            binary: self.binary_path().map(|p| p.display().to_string()),
            idle_secs: idle,
            last_error: self.last_error.lock().unwrap_or_else(|p| p.into_inner()).clone(),
        }
    }
}

/// The AI service used by the job worker.
pub struct Ai {
    pub llama: ManagedServer,
    pub whisper: ManagedServer,
    pub downloads: Arc<Downloader>,
    http: reqwest::Client,
    prompts: Prompts,
    models_dir: PathBuf,
    tmp_dir: PathBuf,
}

impl Ai {
    pub fn new(data_dir: &Path) -> Arc<Self> {
        Self::with_binaries(data_dir, BinarySource::Lookup, BinarySource::Lookup)
    }

    pub fn with_binaries(data_dir: &Path, llama: BinarySource, whisper: BinarySource) -> Arc<Self> {
        let models = data_dir.join("models");
        let logs = data_dir.join("logs");
        let ai = Self {
            llama: ManagedServer::new(ServerKind::Llama, llama, &models, logs.clone()),
            whisper: ManagedServer::new(ServerKind::Whisper, whisper, &models, logs),
            downloads: Downloader::new(models.clone()),
            models_dir: models,
            http: reqwest::Client::builder().timeout(REQUEST_TIMEOUT).build().expect("http client"),
            prompts: Prompts::default(),
            tmp_dir: data_dir.join("staging"),
        };
        ai.llama.kill_stale();
        ai.whisper.kill_stale();
        Arc::new(ai)
    }

    /// Unloads models `IDLE_UNLOAD` after their last request. Returns the loop
    /// future; the caller spawns it on its runtime.
    pub fn idle_reaper(self: &Arc<Self>) -> impl std::future::Future<Output = ()> + Send + 'static {
        let me = Arc::clone(self);
        async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                me.reap_idle(IDLE_UNLOAD).await;
            }
        }
    }

    pub async fn reap_idle(&self, idle: Duration) {
        self.llama.stop_if_idle(idle).await;
        self.whisper.stop_if_idle(idle).await;
    }

    pub async fn shutdown(&self) {
        self.llama.stop().await;
        self.whisper.stop().await;
    }

    pub async fn statuses(&self) -> Vec<RuntimeStatus> {
        vec![self.llama.status().await, self.whisper.status().await]
    }

    pub fn prompt(&self, kind: PromptKind) -> String {
        self.prompts.text(kind)
    }

    /// The user's own text, if there is one.
    pub fn custom_prompt(&self, kind: PromptKind) -> Option<String> {
        self.prompts.custom(kind)
    }

    /// None: back to the default.
    pub fn set_prompt(&self, kind: PromptKind, text: Option<&str>) -> Result<()> {
        self.prompts.set(kind, text)
    }

    /// Kept with every card.
    pub fn prompt_version(&self) -> &'static str {
        if self.prompts.custom(PromptKind::Card).is_some() { "card.custom" } else { PROMPT_VERSION }
    }

    fn server(&self, kind: ServerKind) -> &ManagedServer {
        match kind {
            ServerKind::Llama => &self.llama,
            ServerKind::Whisper => &self.whisper,
        }
    }

    pub fn active_model(&self, kind: ServerKind) -> InstalledModel {
        self.server(kind).model()
    }

    /// Whether every file of the active model is on disk.
    pub fn model_present(&self, kind: ServerKind) -> bool {
        self.active_model(kind).paths.iter().all(|f| f.is_file())
    }

    /// Without a choice by the user: the default model, or one that is already on
    /// disk rather than a download (an earlier version had another default).
    pub fn use_installed_model(&self, kind: ServerKind) {
        if !self.model_present(kind) {
            if let Some(model) = self.installed_models(kind).into_iter().next() {
                self.server(kind).set_model(model);
            }
        }
    }

    pub fn installed_models(&self, kind: ServerKind) -> Vec<InstalledModel> {
        models::installed(&self.models_dir, kind)
    }

    /// Switches to an installed model without touching the process (app start).
    pub fn set_model(&self, kind: ServerKind, file: &str) -> Result<()> {
        let model = self
            .installed_models(kind)
            .into_iter()
            .find(|m| m.file == file)
            .ok_or_else(|| AiError::ModelMissing(file.into()))?;
        self.server(kind).set_model(model);
        Ok(())
    }

    /// Switches the model and unloads the old one. A request in flight fails
    /// as a runtime error and is retried with the new model.
    pub async fn select_model(&self, kind: ServerKind, file: &str) -> Result<()> {
        if self.active_model(kind).file == file {
            return Ok(());
        }
        self.set_model(kind, file)?;
        self.server(kind).stop().await;
        Ok(())
    }

    pub fn delete_model(&self, kind: ServerKind, file: &str) -> Result<()> {
        if self.active_model(kind).file == file {
            return Err(AiError::Code("model_active"));
        }
        models::delete(&self.models_dir, kind, file)
    }

    /// Runs one job end to end. Returns the card and the transcript (audio only).
    pub async fn process(&self, job: &Job, known_tags: &[String], fallback_lang: &str) -> Result<(AiOutput, Option<String>)> {
        let transcript = self.transcript(job).await?;
        let card = self.card_for(job, transcript.as_deref(), known_tags, fallback_lang).await?;
        Ok((card, transcript))
    }

    /// What was said in a voice note; None for other kinds.
    pub async fn transcript(&self, job: &Job) -> Result<Option<String>> {
        match job.kind {
            CaptureKind::Audio => Ok(Some(self.transcribe(attachment(job)?).await?)),
            CaptureKind::Text | CaptureKind::Screenshot => Ok(None),
        }
    }

    pub async fn card_for(
        &self,
        job: &Job,
        transcript: Option<&str>,
        known_tags: &[String],
        fallback_lang: &str,
    ) -> Result<AiOutput> {
        let mut card = self.card_of_kind(job, transcript, known_tags, fallback_lang).await?;
        // The card shows the note itself: a description that only repeats it says nothing.
        let source = transcript.or(job.content_text.as_deref()).unwrap_or_default();
        if same_words(&card.description, source) || same_words(&card.description, &card.title) {
            card.description.clear();
        }
        Ok(card)
    }

    async fn card_of_kind(
        &self,
        job: &Job,
        transcript: Option<&str>,
        known_tags: &[String],
        fallback_lang: &str,
    ) -> Result<AiOutput> {
        match job.kind {
            CaptureKind::Text => {
                let text = job.content_text.as_deref().unwrap_or_default();
                self.card_from_text(text, known_tags, "a text note").await
            }
            CaptureKind::Audio => match transcript.unwrap_or_default() {
                // The UI says "no speech" in its own language.
                "" => Ok(AiOutput::default()),
                text => self.card_from_text(text, known_tags, "a voice memo transcript").await,
            },
            CaptureKind::Screenshot => {
                self.card_from_image(attachment(job)?, job.content_text.as_deref(), known_tags, fallback_lang).await
            }
        }
    }

    pub async fn card_from_text(&self, text: &str, known_tags: &[String], what: &str) -> Result<AiOutput> {
        let text: String = text.chars().take(MAX_INPUT_CHARS).collect();
        let rule = card_rules(&text);
        let messages = json!([
            {"role": "system", "content": system_prompt(&self.prompt(PromptKind::Card), known_tags, false, &rule)},
            // Again at the end: small models follow what they have read last.
            {"role": "user", "content": format!("Here is {what}:\n\n{text}\n\n({rule})")}
        ]);
        self.card_in_language_of(&text, messages, false).await
    }

    /// The reminder that the user's own words ask for, if they do.
    pub async fn spoken_reminder(&self, text: &str) -> Result<Option<Spoken>> {
        if !mentions_reminder(text) {
            return Ok(None);
        }
        let text: String = text.chars().take(MAX_INPUT_CHARS).collect();
        let messages = json!([
            {"role": "system", "content": self.prompt(PromptKind::Reminder)},
            {"role": "user", "content": text}
        ]);
        let spoken: Spoken = self.chat(&chat_body(messages, "reminder", reminder_schema(), 0.0)).await?;
        Ok(Some(spoken.checked(text.as_str())))
    }

    /// `comment`: what the user wrote or said about the screenshot.
    pub async fn card_from_image(
        &self,
        png: &Path,
        comment: Option<&str>,
        known_tags: &[String],
        fallback_lang: &str,
    ) -> Result<AiOutput> {
        let bytes = self.scaled_png(png).await?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        let rule = match comment {
            Some(c) => card_rules(c),
            None => format!("Write the card in the language of the text in the screenshot. If it has little text, write in {fallback_lang}."),
        };
        let messages = json!([
            {"role": "system", "content": system_prompt(&self.prompt(PromptKind::Card), known_tags, true, &rule)},
            {"role": "user", "content": [
                {"type": "text", "text": image_intro(comment)},
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{b64}")}},
                {"type": "text", "text": format!("({rule})")}
            ]}
        ]);
        self.card_in_language_of(comment.unwrap_or_default(), messages, true).await
    }

    /// Small models translate now and then. Such a card is asked for once more. If a
    /// note is translated again, the card is dropped: the note itself is a better title.
    /// `words`: what the user wrote. For a screenshot without a real comment the text
    /// that the model has read in it tells the language.
    async fn card_in_language_of(&self, words: &str, mut messages: Value, image: bool) -> Result<AiOutput> {
        let mut retried = false;
        loop {
            let out: AiOutput = self.chat(&chat_body(messages.clone(), "card", card_schema(image), 0.2)).await?;
            let mut card = out.normalized();
            // "OK" as a comment says nothing about the language, nor do a word or two in a picture.
            let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).count();
            let (source, enough) = if image && letters(words) < MIN_COMMENT_LETTERS {
                (card.image_text.clone(), MIN_PICTURE_LETTERS)
            } else {
                (words.to_string(), 0)
            };
            // What is in a picture is not shown otherwise: a translated title beats none.
            if image && (retried || letters(&source) < enough) {
                return Ok(card);
            }
            if language::same_script(&source, &format!("{} {}", card.title, card.description)) {
                return Ok(card);
            }
            tracing::info!("card in another language than the note, retried before: {retried}");
            if retried {
                card.title.clear();
                card.description.clear();
                card.tags.retain(|t| language::same_script(&source, t));
                return Ok(card);
            }
            retried = true;
            if let Some(list) = messages.as_array_mut() {
                list.push(json!({"role": "assistant", "content": serde_json::to_string(&card).unwrap_or_default()}));
                list.push(json!({"role": "user", "content": format!("This is a translation. {} Return the card again.", language::rule(&source))}));
            }
        }
    }

    /// PNG bytes with VLM_IMAGE_PX on the long side. Smaller images are enlarged
    /// on purpose: the model misreads small text at its original size.
    async fn scaled_png(&self, png: &Path) -> Result<Vec<u8>> {
        std::fs::create_dir_all(&self.tmp_dir)?;
        let scaled = self.tmp_dir.join(format!("{}.vlm.png", uuid::Uuid::now_v7()));
        let ok = Command::new("/usr/bin/sips")
            .args(["-Z", &VLM_IMAGE_PX.to_string()])
            .arg(png)
            .arg("--out")
            .arg(&scaled)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);
        let bytes = tokio::fs::read(&scaled).await;
        let _ = tokio::fs::remove_file(&scaled).await;
        match bytes {
            Ok(b) if ok => Ok(b),
            _ => Ok(tokio::fs::read(png).await?),
        }
    }

    async fn chat<T: serde::de::DeserializeOwned>(&self, body: &Value) -> Result<T> {
        let (port, key, _busy) = self.llama.acquire().await?;
        let resp = self
            .http
            .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .bearer_auth(key)
            .json(body)
            .send()
            .await
            .map_err(|e| AiError::Runtime(e.to_string()))?;
        let status = resp.status();
        let v: Value = resp.json().await.map_err(|e| AiError::Runtime(e.to_string()))?;
        self.llama.touch().await;
        if !status.is_success() {
            return Err(AiError::Runtime(format!("llama-server {status}: {v}")));
        }
        parse_chat_response(&v)
    }

    pub async fn transcribe(&self, wav: &Path) -> Result<String> {
        let bytes = tokio::fs::read(wav).await?;
        let (port, _, _busy) = self.whisper.acquire().await?;
        let form = reqwest::multipart::Form::new()
            .part("file", reqwest::multipart::Part::bytes(bytes).file_name("audio.wav"))
            .text("response_format", "json")
            .text("language", "auto")
            .text("temperature", "0.0");
        let resp = self
            .http
            .post(format!("http://127.0.0.1:{port}/inference"))
            .multipart(form)
            .send()
            .await
            .map_err(|e| AiError::Runtime(e.to_string()))?;
        let v: Value = resp.json().await.map_err(|e| AiError::Runtime(e.to_string()))?;
        self.whisper.touch().await;
        if let Some(err) = v.get("error") {
            return Err(AiError::Runtime(format!("whisper: {err}")));
        }
        Ok(v["text"].as_str().unwrap_or_default().trim().to_string())
    }
}

/// What depends on the user's words: the language, and that the reminder is kept apart.
fn card_rules(words: &str) -> String {
    let mut rules = language::rule(words);
    if mentions_reminder(words) {
        rules.push_str(
            " The request to be reminded and its time are stored separately: the title and the description name only the task itself, \
             without \"remind\", \"reminder\", \"every hour\", \"tomorrow\" and the like. \
             \"Remind me every hour to call Tom\" has the title \"Call Tom\" and the description \"\".",
        );
    }
    rules
}

/// Equal apart from case, punctuation and spacing.
fn same_words(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
    };
    !a.trim().is_empty() && words(a) == words(b)
}

fn attachment(job: &Job) -> Result<&Path> {
    job.attachment_path.as_deref().map(Path::new).ok_or_else(|| AiError::BadOutput("job has no attachment".into()))
}

fn image_intro(comment: Option<&str>) -> String {
    match comment {
        Some(c) => {
            let c: String = c.chars().take(MAX_INPUT_CHARS).collect();
            format!(
                "The user captured the screenshot below and commented on it:\n\n{c}\n\n\
                 The comment says why it matters or what to do with it: base the title and description \
                 on it first, write in its language, and take the details from the screenshot."
            )
        }
        None => "Here is a screenshot the user captured:".into(),
    }
}

fn system_prompt(prompt: &str, known_tags: &[String], image: bool, language_rule: &str) -> String {
    let tags = if known_tags.is_empty() { "(none yet)".to_string() } else { known_tags.join(", ") };
    let rule = if image {
        "- \"image_text\": the important readable text in the screenshot (headings, key lines), up to ~500 characters, for search."
    } else {
        ""
    };
    prompt.replace("{{TAGS}}", &tags).replace("{{IMAGE_TEXT_RULE}}", rule).replace("{{LANGUAGE_RULE}}", language_rule)
}

fn card_schema(image: bool) -> Value {
    let mut props = json!({
        "title": {"type": "string"},
        "description": {"type": "string"},
        "tags": {"type": "array", "items": {"type": "string"}, "maxItems": MAX_SUGGESTED_TAGS}
    });
    let mut required = vec!["title", "description", "tags"];
    if image {
        props["image_text"] = json!({"type": "string"});
        required.push("image_text");
    }
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

/// Cheap check before asking the model: stems of "remind", "напомни", "напоминание", "recuérdame", "recordatorio".
fn mentions_reminder(text: &str) -> bool {
    // "Напоминаем, что…" is how companies write to the user. Only such forms: speech
    // recognition also hears "напоминаем мне" for "напоминай мне".
    let mut text = text.to_lowercase();
    for form in ["напоминаем, что", "напоминаем что", "напоминаем вам", "напоминаем о", "напоминаем:"] {
        text = text.replace(form, "");
    }
    ["remind", "напомн", "напомин", "recuerd", "recuérd", "recordar", "recordator"].iter().any(|s| text.contains(s))
}

/// The model fills the fields in alphabetical order: it quotes the words first,
/// without that it invents repeats. One letter each, since every token takes time.
fn reminder_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "a": {"type": "string"},
            "b": {"type": "string"},
            "c": {"type": "string", "enum": ["none", "delay", "clock", "before"]},
            "d": {"type": "integer"},
            "e": {"type": "string", "enum": ["minute", "hour", "day", "week", "month"]},
            "f": {"type": "string"},
            "g": {"type": "string"},
            "h": {"type": "integer"},
            "i": {"type": "string", "enum": ["minute", "hour", "day", "week", "month"]}
        },
        "required": ["a", "b", "c"],
        "additionalProperties": false
    })
}

/// OpenAI-compatible request; llama-server turns the schema into a grammar.
/// `temperature` 0 for answers that must not vary.
fn chat_body(messages: Value, name: &str, schema: Value, temperature: f64) -> Value {
    json!({
        "messages": messages,
        "temperature": temperature,
        // Title + 1000-char description + image_text in Cyrillic can pass 1024 tokens;
        // a cut-off reply is invalid JSON.
        "max_tokens": 2048,
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": name, "schema": schema}
        }
    })
}

fn parse_chat_response<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    let content = v["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| AiError::BadOutput(v.to_string()))?;
    serde_json::from_str(content).map_err(|e| AiError::BadOutput(format!("{e}: {content}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_text_is_no_description() {
        assert!(same_words("Позвонить маме.", "позвонить  маме"));
        assert!(!same_words("Позвонить маме, код 12", "позвонить маме"));
        assert!(!same_words("", ""));
    }

    #[test]
    fn only_words_about_reminding_cost_a_request() {
        for yes in ["Напомни завтра", "поставь напоминание", "Remind me", "recuérdame", "напоминай мне", "Напоминаем мне каждые полчаса"] {
            assert!(mentions_reminder(yes), "{yes}");
        }
        for no in ["купить молоко завтра в 9", "Напоминаем об отключении воды", "Напоминаем, что офис закрыт"] {
            assert!(!mentions_reminder(no), "{no}");
        }
    }

    #[test]
    fn missing_model_message_keeps_its_prefix() {
        assert!(AiError::ModelMissing("x.gguf".into()).to_string().starts_with(MODEL_MISSING));
    }

    #[test]
    fn prompt_lists_tags_and_image_rule() {
        let p = system_prompt(PromptKind::Card.default_text(), &["work".into(), "дом".into()], true, "Write in Spanish.");
        assert!(p.contains("Existing tags: work, дом"));
        assert!(p.contains("\"image_text\""));
        assert!(!p.contains("{{"));
        assert!(p.contains("Write in Spanish."));
        let p = system_prompt(PromptKind::Card.default_text(), &[], false, "Write in English.");
        assert!(p.contains("(none yet)"));
        assert!(!p.contains("image_text"));
    }

    #[test]
    fn screenshot_comment_reaches_the_prompt() {
        assert!(image_intro(Some("оплатить до пятницы")).contains("оплатить до пятницы"));
        assert!(!image_intro(None).contains("comment"));
    }

    #[test]
    fn schema_requires_image_text_only_for_images() {
        let s = card_schema(true);
        assert!(s["required"].as_array().unwrap().iter().any(|v| v == "image_text"));
        assert_eq!(s["properties"]["tags"]["maxItems"], MAX_SUGGESTED_TAGS);
        let s = card_schema(false);
        assert!(s["properties"].get("image_text").is_none());
        let b = chat_body(json!([]), "card", card_schema(false), 0.2);
        assert_eq!(b["response_format"]["type"], "json_schema");
    }

    #[test]
    fn parses_and_normalizes_model_output() {
        let v = json!({"choices": [{"message": {"content":
            "{\"title\":\"  Звонок \",\"description\":\"d\",\"tags\":[\"Bank\",\"bank\"]}"}}]});
        let out = parse_chat_response::<AiOutput>(&v).unwrap().normalized();
        assert_eq!(out.title, "Звонок");
        assert_eq!(out.tags, vec!["Bank".to_string()]);
        assert!(matches!(
            parse_chat_response::<AiOutput>(&json!({"choices": [{"message": {"content": "not json"}}]})),
            Err(AiError::BadOutput(_))
        ));
        assert!(matches!(parse_chat_response::<AiOutput>(&json!({})), Err(AiError::BadOutput(_))));
    }

    #[test]
    fn retryable_errors() {
        assert!(AiError::Runtime("x".into()).retryable());
        assert!(AiError::Startup("x".into()).retryable());
        assert!(!AiError::ModelMissing("x".into()).retryable());
        assert!(!AiError::BadOutput("x".into()).retryable());
    }
}
