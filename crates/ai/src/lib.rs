//! Local AI: supervises llama-server / whisper-server processes and talks to them over HTTP.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use putonstack_core::{AiOutput, CaptureKind, Job};
use serde::Serialize;
use serde_json::json;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

pub const PROMPT_VERSION: &str = "card.v1";
const PROMPT: &str = include_str!("../prompts/card.v1.md");
const JOB_TIMEOUT: Duration = Duration::from_secs(120);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("binary not found: {0}")]
    BinaryMissing(String),
    #[error("model file missing: {0}")]
    ModelMissing(String),
    #[error("runtime failed to start: {0}")]
    Startup(String),
    #[error("runtime error: {0}")]
    Runtime(String),
    #[error("bad model output: {0}")]
    BadOutput(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl AiError {
    /// Errors worth a retry (process died, timeout) vs permanent ones.
    pub fn retryable(&self) -> bool {
        matches!(self, AiError::Runtime(_) | AiError::Startup(_))
    }
}

pub type Result<T> = std::result::Result<T, AiError>;

/// Model catalog of the PoC (hardcoded). Files live in <data>/models.
pub struct Catalog;
impl Catalog {
    pub const VLM_NAME: &'static str = "Qwen3-VL-8B-Instruct Q4_K_M";
    pub const VLM_FILE: &'static str = "Qwen3VL-8B-Instruct-Q4_K_M.gguf";
    pub const VLM_MMPROJ: &'static str = "mmproj-Qwen3VL-8B-Instruct-F16.gguf";
    pub const WHISPER_NAME: &'static str = "whisper large-v3-turbo q5_0";
    pub const WHISPER_FILE: &'static str = "ggml-large-v3-turbo-q5_0.bin";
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
    pub port: Option<u16>,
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

#[derive(Clone, Copy)]
enum ServerKind {
    Llama,
    Whisper,
}

/// One sidecar process: lazy start, health wait, idle unload, restart on crash.
pub struct ManagedServer {
    kind: ServerKind,
    name: &'static str,
    model_label: &'static str,
    models_dir: PathBuf,
    logs_dir: PathBuf,
    inner: Mutex<Option<Running>>,
    starting: std::sync::atomic::AtomicBool,
    last_error: std::sync::Mutex<Option<String>>,
}

pub fn find_binary(name: &str) -> Option<PathBuf> {
    // Bundled sidecar next to the executable first, then Homebrew, then PATH.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
        let p = Path::new(dir).join(name);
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

impl ManagedServer {
    fn new(kind: ServerKind, models_dir: PathBuf, logs_dir: PathBuf) -> Self {
        let (name, model_label) = match kind {
            ServerKind::Llama => ("llama-server", Catalog::VLM_NAME),
            ServerKind::Whisper => ("whisper-server", Catalog::WHISPER_NAME),
        };
        Self {
            kind,
            name,
            model_label,
            models_dir,
            logs_dir,
            inner: Mutex::new(None),
            starting: Default::default(),
            last_error: Default::default(),
        }
    }

    fn model_files(&self) -> Vec<PathBuf> {
        match self.kind {
            ServerKind::Llama => vec![
                self.models_dir.join(Catalog::VLM_FILE),
                self.models_dir.join(Catalog::VLM_MMPROJ),
            ],
            ServerKind::Whisper => vec![self.models_dir.join(Catalog::WHISPER_FILE)],
        }
    }

    fn set_error(&self, e: Option<String>) {
        *self.last_error.lock().unwrap_or_else(|p| p.into_inner()) = e;
    }

    /// Returns (port, api_key), starting the process if needed.
    async fn ensure(&self) -> Result<(u16, String)> {
        let mut guard = self.inner.lock().await;
        if let Some(r) = guard.as_mut() {
            match r.child.try_wait() {
                Ok(None) => {
                    r.last_used = Instant::now();
                    return Ok((r.port, r.api_key.clone()));
                }
                _ => {
                    tracing::warn!("{} exited, restarting", self.name);
                    *guard = None;
                }
            }
        }
        self.starting.store(true, std::sync::atomic::Ordering::SeqCst);
        let res = self.spawn().await;
        self.starting.store(false, std::sync::atomic::Ordering::SeqCst);
        match res {
            Ok(r) => {
                self.set_error(None);
                let out = (r.port, r.api_key.clone());
                *guard = Some(r);
                Ok(out)
            }
            Err(e) => {
                self.set_error(Some(e.to_string()));
                Err(e)
            }
        }
    }

    async fn spawn(&self) -> Result<Running> {
        let bin = find_binary(self.name).ok_or_else(|| AiError::BinaryMissing(self.name.into()))?;
        for f in self.model_files() {
            if !f.is_file() {
                return Err(AiError::ModelMissing(f.display().to_string()));
            }
        }
        let port = free_port()?;
        let api_key = uuid::Uuid::now_v7().simple().to_string();
        let files = self.model_files();
        let mut cmd = Command::new(&bin);
        match self.kind {
            ServerKind::Llama => {
                cmd.arg("--model").arg(&files[0]).arg("--mmproj").arg(&files[1]);
                cmd.args(["-c", "8192", "-ngl", "99", "--host", "127.0.0.1", "--no-webui"]);
                cmd.args(["--port", &port.to_string(), "--api-key", &api_key]);
            }
            ServerKind::Whisper => {
                cmd.arg("--model").arg(&files[0]);
                cmd.args(["--host", "127.0.0.1", "--port", &port.to_string(), "-l", "auto"]);
            }
        }
        std::fs::create_dir_all(&self.logs_dir)?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.logs_dir.join(format!("{}.log", self.name)))?;
        cmd.stdout(Stdio::from(log.try_clone()?)).stderr(Stdio::from(log)).stdin(Stdio::null());
        cmd.kill_on_drop(true);
        tracing::info!("starting {} on port {}", self.name, port);
        let started = Instant::now();
        let mut child = cmd.spawn().map_err(|e| AiError::Startup(e.to_string()))?;

        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/health");
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(AiError::Startup(format!(
                    "{} exited with {status}; see logs/{}.log",
                    self.name, self.name
                )));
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

    pub async fn stop(&self) {
        if let Some(mut r) = self.inner.lock().await.take() {
            tracing::info!("stopping {}", self.name);
            let _ = r.child.kill().await;
        }
    }

    async fn stop_if_idle(&self, idle: Duration) {
        let mut guard = self.inner.lock().await;
        if let Some(r) = guard.as_mut() {
            if r.last_used.elapsed() >= idle {
                tracing::info!("{} idle for {:?}, unloading", self.name, idle);
                let _ = r.child.kill().await;
                *guard = None;
            }
        }
    }

    pub async fn status(&self) -> RuntimeStatus {
        let starting = self.starting.load(std::sync::atomic::Ordering::SeqCst);
        // try_lock: while a request holds the lock, report from flags.
        let (state, pid, port, idle) = match self.inner.try_lock() {
            Ok(mut g) => match g.as_mut() {
                Some(r) => {
                    if matches!(r.child.try_wait(), Ok(None)) {
                        (
                            RuntimeState::Running,
                            r.child.id(),
                            Some(r.port),
                            Some(r.last_used.elapsed().as_secs()),
                        )
                    } else {
                        (RuntimeState::Stopped, None, None, None)
                    }
                }
                None => (RuntimeState::Stopped, None, None, None),
            },
            Err(_) if starting => (RuntimeState::Starting, None, None, None),
            Err(_) => (RuntimeState::Running, None, None, Some(0)),
        };
        RuntimeStatus {
            name: self.name.into(),
            model: self.model_label.into(),
            state,
            pid,
            port,
            model_present: self.model_files().iter().all(|f| f.is_file()),
            binary: find_binary(self.name).map(|p| p.display().to_string()),
            idle_secs: idle,
            last_error: self.last_error.lock().unwrap_or_else(|p| p.into_inner()).clone(),
        }
    }
}

/// The AI service used by the job worker.
pub struct Ai {
    pub llama: ManagedServer,
    pub whisper: ManagedServer,
    http: reqwest::Client,
    tmp_dir: PathBuf,
}

impl Ai {
    pub fn new(data_dir: &Path) -> Arc<Self> {
        let models = data_dir.join("models");
        let logs = data_dir.join("logs");
        Arc::new(Self {
            llama: ManagedServer::new(ServerKind::Llama, models.clone(), logs.clone()),
            whisper: ManagedServer::new(ServerKind::Whisper, models, logs),
            http: reqwest::Client::builder().timeout(JOB_TIMEOUT).build().expect("http client"),
            tmp_dir: data_dir.join("staging"),
        })
    }

    pub fn models_dir(&self) -> &Path {
        &self.llama.models_dir
    }

    /// Background task: unload models after `idle` without use.
    /// Returns the loop future; the caller spawns it on its runtime.
    pub fn idle_reaper(
        self: &Arc<Self>,
        idle: impl Fn() -> Duration + Send + 'static,
    ) -> impl std::future::Future<Output = ()> + Send + 'static {
        let me = Arc::clone(self);
        async move {
            loop {
                tokio::time::sleep(Duration::from_secs(15)).await;
                let d = idle();
                me.llama.stop_if_idle(d).await;
                me.whisper.stop_if_idle(d).await;
            }
        }
    }

    pub async fn shutdown(&self) {
        self.llama.stop().await;
        self.whisper.stop().await;
    }

    pub async fn statuses(&self) -> Vec<RuntimeStatus> {
        vec![self.llama.status().await, self.whisper.status().await]
    }

    /// Runs one job end to end. Returns model output + transcript (audio only).
    pub async fn process(&self, job: &Job, known_tags: &[String]) -> Result<(AiOutput, Option<String>)> {
        match job.kind {
            CaptureKind::Text => {
                let text = job.content_text.clone().unwrap_or_default();
                Ok((self.card_from_text(&text, known_tags, "a text note").await?, None))
            }
            CaptureKind::Audio => {
                let path = job.attachment_path.as_deref().ok_or_else(|| AiError::BadOutput("no audio file".into()))?;
                let transcript = self.transcribe(Path::new(path)).await?;
                if transcript.trim().is_empty() {
                    return Ok((
                        AiOutput { title: String::new(), description: "(тишина — речь не распознана)".into(), ..Default::default() },
                        Some(transcript),
                    ));
                }
                let out = self.card_from_text(&transcript, known_tags, "a voice memo transcript").await?;
                Ok((out, Some(transcript)))
            }
            CaptureKind::Screenshot => {
                let path = job.attachment_path.as_deref().ok_or_else(|| AiError::BadOutput("no image file".into()))?;
                Ok((self.card_from_image(Path::new(path), known_tags).await?, None))
            }
        }
    }

    fn system_prompt(&self, known_tags: &[String], image: bool) -> String {
        let tags = if known_tags.is_empty() { "(none yet)".to_string() } else { known_tags.join(", ") };
        let rule = if image {
            "- \"image_text\": the important readable text in the screenshot (headings, key lines), up to ~500 characters, for search."
        } else {
            ""
        };
        PROMPT.replace("{{TAGS}}", &tags).replace("{{IMAGE_TEXT_RULE}}", rule)
    }

    fn schema(image: bool) -> serde_json::Value {
        let mut props = json!({
            "title": {"type": "string"},
            "description": {"type": "string"},
            "tags": {"type": "array", "items": {"type": "string"}, "maxItems": 4}
        });
        let mut required = vec!["title", "description", "tags"];
        if image {
            props["image_text"] = json!({"type": "string"});
            required.push("image_text");
        }
        json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
    }

    async fn chat(&self, messages: serde_json::Value, image: bool) -> Result<AiOutput> {
        let (port, key) = self.llama.ensure().await?;
        let body = json!({
            "messages": messages,
            "temperature": 0.2,
            "max_tokens": 1024,
            "response_format": {
                "type": "json_schema",
                "json_schema": {"name": "card", "schema": Self::schema(image)}
            }
        });
        let resp = self
            .http
            .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .bearer_auth(key)
            .json(&body)
            .send()
            .await
            .map_err(|e| AiError::Runtime(e.to_string()))?;
        self.llama.touch().await;
        let status = resp.status();
        let v: serde_json::Value = resp.json().await.map_err(|e| AiError::Runtime(e.to_string()))?;
        if !status.is_success() {
            return Err(AiError::Runtime(format!("llama-server {status}: {v}")));
        }
        let content = v["choices"][0]["message"]["content"]
            .as_str()
            .ok_or_else(|| AiError::BadOutput(v.to_string()))?;
        let out: AiOutput = serde_json::from_str(content).map_err(|e| AiError::BadOutput(format!("{e}: {content}")))?;
        Ok(out.normalized())
    }

    pub async fn card_from_text(&self, text: &str, known_tags: &[String], what: &str) -> Result<AiOutput> {
        let text: String = text.chars().take(12_000).collect();
        let messages = json!([
            {"role": "system", "content": self.system_prompt(known_tags, false)},
            {"role": "user", "content": format!("Here is {what}:\n\n{text}")}
        ]);
        self.chat(messages, false).await
    }

    pub async fn card_from_image(&self, png: &Path, known_tags: &[String]) -> Result<AiOutput> {
        // Downscale to 1600 px on the long side with sips (limits visual tokens).
        std::fs::create_dir_all(&self.tmp_dir)?;
        let scaled = self.tmp_dir.join(format!("{}.vlm.png", uuid::Uuid::now_v7()));
        let st = Command::new("/usr/bin/sips")
            .args(["-Z", "1600"])
            .arg(png)
            .arg("--out")
            .arg(&scaled)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await?;
        let src = if st.success() && scaled.is_file() { scaled.clone() } else { png.to_path_buf() };
        let bytes = tokio::fs::read(&src).await?;
        let _ = tokio::fs::remove_file(&scaled).await;
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        let messages = json!([
            {"role": "system", "content": self.system_prompt(known_tags, true)},
            {"role": "user", "content": [
                {"type": "text", "text": "Here is a screenshot the user captured:"},
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{b64}")}}
            ]}
        ]);
        self.chat(messages, true).await
    }

    pub async fn transcribe(&self, wav: &Path) -> Result<String> {
        let (port, _) = self.whisper.ensure().await?;
        let bytes = tokio::fs::read(wav).await?;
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
        self.whisper.touch().await;
        let v: serde_json::Value = resp.json().await.map_err(|e| AiError::Runtime(e.to_string()))?;
        if let Some(err) = v.get("error") {
            return Err(AiError::Runtime(format!("whisper: {err}")));
        }
        Ok(v["text"].as_str().unwrap_or_default().trim().to_string())
    }

    pub fn model_label(&self) -> &'static str {
        Catalog::VLM_NAME
    }
}
