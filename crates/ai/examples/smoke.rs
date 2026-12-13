//! Manual smoke test: cargo run -p putonstack-ai --example smoke -- <data_dir> <text|image.png|audio.wav> [model file]
use putonstack_ai::Ai;
use putonstack_core::{CaptureKind, Job};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ai = Ai::new(std::path::Path::new(&args[1]));
    if let Some(file) = args.get(3) {
        ai.set_model(putonstack_ai::ServerKind::Llama, file).expect("model file relative to models/");
    }
    let input = &args[2];
    let (kind, text, path) = if input.ends_with(".png") {
        (CaptureKind::Screenshot, None, Some(input.clone()))
    } else if input.ends_with(".wav") {
        (CaptureKind::Audio, None, Some(input.clone()))
    } else {
        (CaptureKind::Text, Some(input.clone()), None)
    };
    let job = Job { id: "x".into(), item_id: "x".into(), kind, attempts: 0, content_text: text, attachment_path: path };
    for i in 0..2 {
        let t = std::time::Instant::now();
        let res = ai.process(&job, &["work".into(), "personal".into()], "English").await;
        println!("run {i}: {:?}\n{res:#?}", t.elapsed());
    }
    ai.shutdown().await;
}
