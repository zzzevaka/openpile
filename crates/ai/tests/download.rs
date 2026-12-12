//! Hugging Face downloads against a local server that drops connections.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use putonstack_ai::models::{installed, DownloadPhase, Downloader};
use putonstack_ai::ServerKind;

const MODEL: &[u8] = b"0123456789abcdef";
const MMPROJ: &[u8] = b"projector";
/// SHA-256 of MODEL.
const SHA: &str = "9f9f5111f7b27a781f1f1ddde5ebc2dd2b796bfc7365c9c28b548e564176929f";

/// The first model request is cut in half; /slow/ never finishes.
fn serve(sha: &'static str) -> (String, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let ranged = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&ranged);
    std::thread::spawn(move || {
        let cut = Arc::new(AtomicUsize::new(0));
        for s in l.incoming() {
            let (mut s, seen, cut) = (s.unwrap(), Arc::clone(&seen), Arc::clone(&cut));
            std::thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                r.read_line(&mut first).unwrap();
                let mut from = None;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if let Some(v) = h.to_lowercase().strip_prefix("range: bytes=") {
                        from = v.trim().trim_end_matches('-').parse::<usize>().ok();
                    }
                    if h.trim().is_empty() {
                        break;
                    }
                }
                let path = first.split_whitespace().nth(1).unwrap().to_string();
                let send = |s: &mut std::net::TcpStream, code: &str, len: usize, body: &[u8]| {
                    let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n");
                    let _ = s.write_all(body);
                };
                if path.contains("/missing/") {
                    send(&mut s, "401 Unauthorized", 0, b"");
                } else if path.contains("/tree/") {
                    let body = format!(
                        r#"[{{"type":"directory","path":"q4","size":0}},
                            {{"type":"file","path":"q4/m-Q4.gguf","size":{},"lfs":{{"oid":"{sha}"}}}},
                            {{"type":"file","path":"mmproj-F16.gguf","size":{}}},
                            {{"type":"file","path":"../evil.gguf","size":1}}]"#,
                        MODEL.len(),
                        MMPROJ.len()
                    );
                    send(&mut s, "200 OK", body.len(), body.as_bytes());
                } else if path.ends_with("mmproj-F16.gguf") {
                    send(&mut s, "200 OK", MMPROJ.len(), MMPROJ);
                } else if path.contains("/slow/") {
                    send(&mut s, "200 OK", MODEL.len(), &MODEL[..4]);
                    std::thread::sleep(Duration::from_secs(20));
                } else if let Some(n) = from {
                    seen.fetch_add(1, Ordering::SeqCst);
                    send(&mut s, "206 Partial Content", MODEL.len() - n, &MODEL[n..]);
                } else if cut.fetch_add(1, Ordering::SeqCst) == 0 {
                    send(&mut s, "200 OK", MODEL.len(), &MODEL[..8]);
                } else {
                    send(&mut s, "200 OK", MODEL.len(), MODEL);
                }
            });
        }
    });
    (base, ranged)
}

#[tokio::test]
async fn resumes_verifies_and_installs_next_to_the_projector() {
    let d = tempfile::tempdir().unwrap();
    let (base, ranged) = serve(SHA);
    let dl = Downloader::with_base(d.path().into(), &base);
    let files = dl.files(ServerKind::Llama, "o/r").await.unwrap();
    assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["q4/m-Q4.gguf"]);

    let id = dl.download(ServerKind::Llama, "o/r", "q4/m-Q4.gguf").await.unwrap().unwrap();
    assert_eq!(ranged.load(Ordering::SeqCst), 1, "continued, not restarted");
    let all = installed(d.path(), ServerKind::Llama);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].file, id);
    assert_eq!(std::fs::read(&all[0].paths[0]).unwrap(), MODEL);
    assert_eq!(std::fs::read(&all[0].paths[1]).unwrap(), MMPROJ);
    assert!(dl.state().is_none());
}

#[tokio::test]
async fn bad_checksum_and_unknown_repo_are_reported() {
    let d = tempfile::tempdir().unwrap();
    let (base, _) = serve("00");
    let dl = Downloader::with_base(d.path().into(), &base);
    let err = dl.download(ServerKind::Llama, "o/r", "q4/m-Q4.gguf").await.unwrap_err();
    assert_eq!(err.to_string(), "bad_checksum");
    assert_eq!(dl.state().unwrap().phase, DownloadPhase::Failed);
    assert!(installed(d.path(), ServerKind::Llama).is_empty());
    dl.cancel();
    assert!(dl.state().is_none(), "a failed download can be dismissed");

    assert_eq!(dl.files(ServerKind::Llama, "missing/r").await.unwrap_err().to_string(), "hf_not_found");
    assert_eq!(dl.files(ServerKind::Llama, "nope").await.unwrap_err().to_string(), "hf_bad_repo");
    assert_eq!(dl.files(ServerKind::Whisper, "o/r").await.unwrap_err().to_string(), "hf_no_models");
}

#[tokio::test]
async fn cancel_stops_and_removes_the_partial_file() {
    let d = tempfile::tempdir().unwrap();
    let (base, _) = serve(SHA);
    let dl = Downloader::with_base(d.path().into(), &base);
    let task = tokio::spawn({
        let dl = Arc::clone(&dl);
        async move { dl.download(ServerKind::Llama, "slow/r", "q4/m-Q4.gguf").await }
    });
    let part = d.path().join("hf/slow/r/q4/m-Q4.gguf.part");
    while std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0) < 4 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let busy = dl.download(ServerKind::Llama, "o/r", "q4/m-Q4.gguf").await.unwrap_err();
    assert_eq!(busy.to_string(), "download_busy");
    dl.cancel();
    assert!(task.await.unwrap().unwrap().is_none());
    assert!(!part.exists());
    assert!(dl.state().is_none());
}
