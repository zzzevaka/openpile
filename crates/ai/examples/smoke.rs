//! Manual smoke test: cargo run -p putonstack-ai --example smoke -- <data_dir> <text|image.png|audio.wav> [model file]
use putonstack_ai::Ai;
use putonstack_core::{Attachment, AttachmentKind, Job};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ai = Ai::new(std::path::Path::new(&args[1]));
    if let Some(file) = args.get(3) {
        ai.set_model(putonstack_ai::ServerKind::Llama, file).expect("model file relative to models/");
    }
    let input = &args[2];
    let file = |kind| Attachment { id: "a".into(), kind, path: Some(input.clone()), text: None, in_text: false };
    let (text, attachments) = if input.ends_with(".png") {
        (None, vec![file(AttachmentKind::Image)])
    } else if input.ends_with(".wav") {
        (None, vec![file(AttachmentKind::Audio)])
    } else {
        (Some(input.clone()), vec![])
    };
    let job = Job { id: "x".into(), item_id: "x".into(), attempts: 0, text, attachments };
    for i in 0..2 {
        let t = std::time::Instant::now();
        let res = ai.process(&job, &["work".into(), "personal".into()], "English").await;
        println!("run {i}: {:?}\n{res:#?}", t.elapsed());
    }
    ai.shutdown().await;
}
