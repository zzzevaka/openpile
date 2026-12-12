//! Manual check of the Hugging Face listing (no model is downloaded):
//! cargo run -p putonstack-ai --example hf_list -- <llama|whisper> <owner/repo>
use putonstack_ai::{models::Downloader, ServerKind};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let kind = if args[1] == "whisper" { ServerKind::Whisper } else { ServerKind::Llama };
    println!("{:#?}", Downloader::new(std::env::temp_dir()).files(kind, &args[2]).await);
}
