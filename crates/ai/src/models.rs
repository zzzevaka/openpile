//! Model files on disk and downloads from Hugging Face.
//!
//! Models live in <data>/models: the defaults at the top level, downloads in
//! hf/<owner>/<repo>/. A model is identified by its path relative to that folder.
//! A llama model needs the vision projector (mmproj) that sits next to it.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::Notify;

use crate::{AiError, Catalog, Result, ServerKind};

const HF: &str = "https://huggingface.co";
const DOWNLOAD_ATTEMPTS: u32 = 5;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct InstalledModel {
    /// Path relative to the models folder; the model's id.
    pub file: String,
    pub label: String,
    /// Bytes, projector included.
    pub size: u64,
    #[serde(skip)]
    pub paths: Vec<PathBuf>,
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_mmproj(path: &str) -> bool {
    let n = file_name(path).to_lowercase();
    n.ends_with(".gguf") && n.contains("mmproj")
}

/// A file the runtime can load as its main model. Split GGUFs are not supported.
fn is_model(kind: ServerKind, path: &str) -> bool {
    let n = file_name(path).to_lowercase();
    match kind {
        ServerKind::Llama => n.ends_with(".gguf") && !is_mmproj(path) && !n.contains("-of-0"),
        ServerKind::Whisper => n.starts_with("ggml-") && n.ends_with(".bin") && !n.contains("for-tests"),
    }
}

/// F16 is what llama.cpp recommends for projectors; full F32 only if nothing else.
fn best_mmproj<'a>(paths: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    paths.filter(|p| is_mmproj(p)).min_by_key(|p| {
        let n = file_name(p).to_lowercase();
        let rank = if n.contains("f32") {
            3
        } else if n.contains("bf16") {
            1
        } else if n.contains("f16") {
            0
        } else {
            2
        };
        (rank, n)
    })
}

pub fn default_file(kind: ServerKind) -> &'static str {
    match kind {
        ServerKind::Llama => Catalog::VLM_FILE,
        ServerKind::Whisper => Catalog::WHISPER_FILE,
    }
}

/// Repository of `default_file`.
pub fn default_repo(kind: ServerKind) -> &'static str {
    match kind {
        ServerKind::Llama => Catalog::VLM_REPO,
        ServerKind::Whisper => Catalog::WHISPER_REPO,
    }
}

fn label(file: &str) -> String {
    let n = file_name(file);
    n.trim_end_matches(".gguf").trim_end_matches(".bin").to_string()
}

/// What the runtime loads before anything is installed or selected.
pub(crate) fn default_model(kind: ServerKind, models_dir: &Path) -> InstalledModel {
    let file = default_file(kind);
    let mut paths = vec![models_dir.join(file)];
    if kind == ServerKind::Llama {
        paths.push(models_dir.join(Catalog::VLM_MMPROJ));
    }
    InstalledModel { file: file.into(), label: label(file), size: 0, paths }
}

/// Complete models on disk, sorted by name.
pub fn installed(models_dir: &Path, kind: ServerKind) -> Vec<InstalledModel> {
    let mut files = Vec::new();
    collect_files(models_dir, models_dir, &mut files);
    let size = |rel: &str| std::fs::metadata(models_dir.join(rel)).map(|m| m.len()).unwrap_or(0);
    let mut out: Vec<InstalledModel> = files
        .iter()
        .filter(|f| is_model(kind, f))
        .filter_map(|f| {
            let mut paths = vec![models_dir.join(f)];
            let mut total = size(f);
            if kind == ServerKind::Llama {
                let dir = parent(f);
                let mm = best_mmproj(files.iter().map(String::as_str).filter(|p| parent(p) == dir))?;
                paths.push(models_dir.join(mm));
                total += size(mm);
            }
            Some(InstalledModel { file: f.clone(), label: label(f), size: total, paths })
        })
        .collect();
    out.sort_by(|a, b| a.label.cmp(&b.label).then(a.file.cmp(&b.file)));
    out
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(d, _)| d)
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_files(root, &p, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push(rel.to_string_lossy().into_owned());
        }
    }
}

/// Deletes an installed model; its projector goes with the last model that uses it.
pub fn delete(models_dir: &Path, kind: ServerKind, file: &str) -> Result<()> {
    let all = installed(models_dir, kind);
    // Only paths from the listing: `file` comes from the UI.
    let model = all.iter().find(|m| m.file == file).ok_or_else(|| AiError::ModelMissing(file.into()))?;
    for p in &model.paths {
        if !all.iter().any(|m| m.file != file && m.paths.contains(p)) {
            std::fs::remove_file(p)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- Hugging Face

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RemoteFile {
    pub path: String,
    pub size: u64,
    #[serde(skip)]
    sha256: Option<String>,
}

#[derive(Deserialize)]
struct TreeEntry {
    path: String,
    #[serde(default)]
    size: u64,
    lfs: Option<Lfs>,
}

#[derive(Deserialize)]
struct Lfs {
    oid: String,
}

/// "owner/repo" from that form or a huggingface.co link.
pub fn parse_repo(input: &str) -> Option<String> {
    let s = input.trim();
    let s = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let s = s.strip_prefix("huggingface.co/").or_else(|| s.strip_prefix("hf.co/")).unwrap_or(s);
    let s = s.split(['?', '#']).next()?;
    let mut parts = s.split('/').filter(|p| !p.is_empty());
    let (owner, repo) = (parts.next()?, parts.next()?);
    let ok = |p: &str| {
        !p.starts_with('.') && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (ok(owner) && ok(repo)).then(|| format!("{owner}/{repo}"))
}

/// Repository paths become local paths: no "..", no absolute ones.
fn safe_rel(path: &str) -> bool {
    !path.is_empty() && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DownloadPhase {
    Downloading,
    Verifying,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadState {
    pub kind: ServerKind,
    pub label: String,
    pub done: u64,
    pub total: u64,
    pub phase: DownloadPhase,
    pub error: Option<String>,
}

/// One download at a time.
pub struct Downloader {
    base: String,
    models_dir: PathBuf,
    http: reqwest::Client,
    state: Mutex<Option<DownloadState>>,
    cancel: Notify,
}

impl Downloader {
    pub fn new(models_dir: PathBuf) -> Arc<Self> {
        Self::with_base(models_dir, HF)
    }

    pub fn with_base(models_dir: PathBuf, base: &str) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()
            .expect("http client");
        Arc::new(Self { base: base.into(), models_dir, http, state: Mutex::new(None), cancel: Notify::new() })
    }

    pub fn state(&self) -> Option<DownloadState> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<DownloadState>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn update(&self, f: impl FnOnce(&mut DownloadState)) {
        if let Some(s) = self.lock().as_mut() {
            f(s);
        }
    }

    /// Stops a running download, or dismisses a failed one.
    pub fn cancel(&self) {
        let mut g = self.lock();
        match g.as_ref().map(|s| &s.phase) {
            Some(DownloadPhase::Failed) => *g = None,
            Some(_) => self.cancel.notify_one(),
            None => {}
        }
    }

    async fn tree(&self, repo: &str) -> Result<Vec<RemoteFile>> {
        let url = format!("{}/api/models/{repo}/tree/main?recursive=true", self.base);
        let resp = self.http.get(url).send().await.map_err(net)?;
        // Without a token, private, gated and missing repositories all look alike.
        if matches!(resp.status().as_u16(), 401 | 403 | 404) {
            return Err(AiError::Code("hf_not_found"));
        }
        let resp = resp.error_for_status().map_err(net)?;
        let entries: Vec<TreeEntry> = resp.json().await.map_err(net)?;
        Ok(entries
            .into_iter()
            .filter(|e| safe_rel(&e.path))
            .map(|e| RemoteFile { path: e.path, size: e.size, sha256: e.lfs.map(|l| l.oid) })
            .collect())
    }

    /// Files of a repository this runtime can use.
    pub async fn files(&self, kind: ServerKind, repo: &str) -> Result<Vec<RemoteFile>> {
        let repo = parse_repo(repo).ok_or(AiError::Code("hf_bad_repo"))?;
        let all = self.tree(&repo).await?;
        let models: Vec<_> = all.iter().filter(|f| is_model(kind, &f.path)).cloned().collect();
        if models.is_empty() {
            return Err(AiError::Code("hf_no_models"));
        }
        if kind == ServerKind::Llama && best_mmproj(all.iter().map(|f| f.path.as_str())).is_none() {
            return Err(AiError::Code("hf_no_mmproj"));
        }
        Ok(models)
    }

    /// Downloads a model (and its projector), checks SHA-256 and returns its id.
    /// `Ok(None)`: cancelled by the user.
    pub async fn download(&self, kind: ServerKind, repo: &str, file: &str) -> Result<Option<String>> {
        {
            let mut g = self.lock();
            if g.as_ref().is_some_and(|s| s.phase != DownloadPhase::Failed) {
                return Err(AiError::Code("download_busy"));
            }
            // Drop a cancel that came after the previous download had ended.
            let stale = self.cancel.notified();
            tokio::pin!(stale);
            stale.as_mut().enable();
            *g = Some(DownloadState {
                kind,
                label: label(file),
                done: 0,
                total: 0,
                phase: DownloadPhase::Downloading,
                error: None,
            });
        }
        let mut parts = Vec::new();
        let result = tokio::select! {
            r = self.fetch_all(kind, repo, file, &mut parts) => Some(r),
            _ = self.cancel.notified() => None,
        };
        match result {
            Some(Ok(id)) => {
                *self.lock() = None;
                Ok(Some(id))
            }
            // Partial files stay: the next attempt continues from them.
            Some(Err(e)) => {
                let msg = e.to_string();
                self.update(|s| {
                    s.phase = DownloadPhase::Failed;
                    s.error = Some(msg);
                });
                Err(e)
            }
            None => {
                for p in parts {
                    let _ = std::fs::remove_file(p);
                }
                *self.lock() = None;
                Ok(None)
            }
        }
    }

    async fn fetch_all(&self, kind: ServerKind, repo: &str, file: &str, parts: &mut Vec<PathBuf>) -> Result<String> {
        let repo = parse_repo(repo).ok_or(AiError::Code("hf_bad_repo"))?;
        let all = self.tree(&repo).await?;
        let model = all
            .iter()
            .find(|f| f.path == file && is_model(kind, &f.path))
            .ok_or(AiError::Code("hf_no_models"))?;
        let dir = self.models_dir.join("hf").join(&repo).join(parent(&model.path));
        let mut wanted = Vec::new();
        if kind == ServerKind::Llama {
            let mm = best_mmproj(all.iter().map(|f| f.path.as_str())).ok_or(AiError::Code("hf_no_mmproj"))?;
            wanted.extend(all.iter().find(|f| f.path == mm));
        }
        // The model itself last: it is listed as installed only when complete.
        wanted.push(model);
        let total = wanted.iter().map(|f| f.size).sum();
        self.update(|s| s.total = total);
        std::fs::create_dir_all(&dir)?;
        let mut before = 0;
        for f in wanted {
            // The projector may come from another folder of the repo; keep it next to the model.
            let dst = dir.join(file_name(&f.path));
            let part = dir.join(format!("{}.part", file_name(&f.path)));
            parts.push(part.clone());
            if std::fs::metadata(&dst).map(|m| m.len()).ok() != Some(f.size) {
                self.fetch(&repo, f, &part, before).await?;
                self.update(|s| s.phase = DownloadPhase::Verifying);
                if let Some(want) = &f.sha256 {
                    if sha256(&part).await? != *want {
                        let _ = std::fs::remove_file(&part);
                        return Err(AiError::Code("bad_checksum"));
                    }
                }
                std::fs::rename(&part, &dst)?;
                self.update(|s| s.phase = DownloadPhase::Downloading);
            }
            before += f.size;
            self.update(|s| s.done = before);
        }
        let rel = format!("hf/{repo}/{}", model.path);
        tracing::info!("model {rel} downloaded");
        Ok(rel)
    }

    /// Fetches one file into `part`, resuming after dropped connections.
    async fn fetch(&self, repo: &str, f: &RemoteFile, part: &Path, before: u64) -> Result<()> {
        let mut failures = 0;
        loop {
            match self.fetch_once(repo, f, part, before).await {
                Ok(()) => return Ok(()),
                Err(e @ AiError::Runtime(_)) if failures + 1 < DOWNLOAD_ATTEMPTS => {
                    failures += 1;
                    tracing::warn!("download {}: {e}, retry {failures}", f.path);
                    tokio::time::sleep(Duration::from_millis(500) * failures * failures).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn fetch_once(&self, repo: &str, f: &RemoteFile, part: &Path, before: u64) -> Result<()> {
        let mut have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        if have > f.size {
            std::fs::remove_file(part)?;
            have = 0;
        }
        if have == f.size && have > 0 {
            return Ok(());
        }
        let path: Vec<_> = f.path.split('/').map(encode).collect();
        let url = format!("{}/{repo}/resolve/main/{}", self.base, path.join("/"));
        let mut req = self.http.get(url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let mut resp = req.send().await.map_err(net)?.error_for_status().map_err(net)?;
        if resp.status().as_u16() != 206 {
            have = 0; // the server sends the file from the start
        }
        let mut out = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(have > 0)
            .truncate(have == 0)
            .open(part)
            .await?;
        while let Some(chunk) = resp.chunk().await.map_err(net)? {
            out.write_all(&chunk).await?;
            have += chunk.len() as u64;
            self.update(|s| s.done = before + have);
        }
        out.flush().await?;
        if have != f.size {
            return Err(AiError::Runtime(format!("got {have} of {} bytes", f.size)));
        }
        Ok(())
    }
}

fn net(e: reqwest::Error) -> AiError {
    AiError::Runtime(e.to_string())
}

/// Percent-encodes one path segment.
fn encode(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// System tool: hashing gigabytes in an unoptimized build would take minutes.
async fn sha256(path: &Path) -> Result<String> {
    let out = tokio::process::Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(path)
        .kill_on_drop(true)
        .output()
        .await?;
    // Not a wrong checksum: the caller would delete a good download.
    if !out.status.success() {
        return Err(std::io::Error::other(String::from_utf8_lossy(&out.stderr).trim().to_string()).into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // shasum prefixes the line with "\" when the file name needs escaping.
    Ok(text.trim_start_matches('\\').split_whitespace().next().unwrap_or_default().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_from_name_or_link() {
        for s in ["Qwen/Qwen3-GGUF", " https://huggingface.co/Qwen/Qwen3-GGUF/tree/main ", "hf.co/Qwen/Qwen3-GGUF?x=1"] {
            assert_eq!(parse_repo(s).as_deref(), Some("Qwen/Qwen3-GGUF"), "{s}");
        }
        for s in ["", "Qwen", "../etc", "a/..", "a b/c", "https://example.com/a/b/c d"] {
            let r = parse_repo(s);
            assert!(r.is_none() || r.as_deref() == Some("example.com/a"), "{s}: {r:?}");
        }
        assert!(!safe_rel("../x.gguf") && !safe_rel("/x.gguf") && safe_rel("q4/x.gguf"));
    }

    #[test]
    fn model_files_are_recognized() {
        use ServerKind::{Llama, Whisper};
        assert!(is_model(Llama, "q4/Model-Q4_K_M.gguf"));
        assert!(!is_model(Llama, "mmproj-Model-F16.gguf"));
        assert!(!is_model(Llama, "Model-00001-of-00003.gguf"));
        assert!(is_model(Whisper, "ggml-base.bin"));
        assert!(!is_model(Whisper, "for-tests-ggml-base.bin"));
        assert!(!is_model(Whisper, "pytorch_model.bin"));
        let mm = ["mmproj-F32.gguf", "mmproj-BF16.gguf", "mmproj-F16.gguf", "m.gguf"];
        assert_eq!(best_mmproj(mm.into_iter()), Some("mmproj-F16.gguf"));
    }

    #[test]
    fn installed_needs_projector_and_delete_keeps_a_shared_one() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("hf/o/r");
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["a-Q4.gguf", "a-Q8.gguf", "b.gguf.part"] {
            std::fs::write(dir.join(f), b"1234").unwrap();
        }
        assert!(installed(d.path(), ServerKind::Llama).is_empty());
        std::fs::write(dir.join("mmproj-F16.gguf"), b"12").unwrap();
        let all = installed(d.path(), ServerKind::Llama);
        assert_eq!(all.iter().map(|m| (m.file.as_str(), m.size)).collect::<Vec<_>>(), vec![
            ("hf/o/r/a-Q4.gguf", 6),
            ("hf/o/r/a-Q8.gguf", 6)
        ]);
        assert!(delete(d.path(), ServerKind::Llama, "../x").is_err());
        delete(d.path(), ServerKind::Llama, "hf/o/r/a-Q4.gguf").unwrap();
        assert!(dir.join("mmproj-F16.gguf").exists());
        delete(d.path(), ServerKind::Llama, "hf/o/r/a-Q8.gguf").unwrap();
        assert!(!dir.join("mmproj-F16.gguf").exists());
    }
}
