//! Files of deleted notes and attachments: screenshots and recordings go to the Trash, where the
//! user can still get them back; thumbnails are removed.

use std::path::Path;

use putonstack_storage::Storage;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// After a deletion, and on start for what was left behind. In the background.
pub fn spawn(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let n = run(&state.storage, &state.data_dir, putonstack_macos::move_to_trash);
        if n > 0 {
            tracing::info!("moved {n} files of deleted notes to the Trash");
        }
    });
}

/// Returns the number of files handed to `trash`. One that fails is tried again next time.
fn run(storage: &Storage, data_dir: &Path, trash: impl Fn(&Path) -> std::io::Result<()>) -> usize {
    let files = match storage.files_of_deleted() {
        Ok(f) => f,
        Err(e) => {
            tracing::error!("files of deleted notes: {e}");
            return 0;
        }
    };
    let mut moved = 0;
    for (attachment, path) in files {
        let file = Path::new(&path);
        // The path comes from the database: never touch anything but the app's own attachments.
        let own = file.starts_with(data_dir) && path.contains("/attachments/") && !path.contains("/../");
        if !own {
            tracing::warn!("not an attachment, left alone: {path}");
            continue;
        }
        if file.is_file() {
            if let Err(e) = trash(file) {
                tracing::warn!("{path} not moved to the Trash: {e}");
                continue;
            }
            moved += 1;
        }
        let thumb = path.replace("/attachments/images/", "/attachments/thumbs/");
        if thumb != path {
            let _ = std::fs::remove_file(thumb);
        }
        if let Err(e) = storage.forget_file(&attachment) {
            tracing::error!("file of {attachment}: {e}");
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use putonstack_storage::NewAttachment;

    #[test]
    fn only_files_of_deleted_notes_go() {
        let d = tempfile::tempdir().unwrap();
        let s = Storage::open(&d.path().join("db.sqlite")).unwrap();
        let p = s.active_profile().unwrap();
        let file = |name: &str| {
            let path = d.path().join("attachments").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
            path
        };
        let add = |path: &Path| s.create_item(&p, None, &[NewAttachment::image(path.to_str().unwrap())]).unwrap();
        let (kept, gone, thumb) = (file("images/a.png"), file("images/b.png"), file("thumbs/b.png"));
        let outside = d.path().join("mine.png");
        std::fs::write(&outside, b"x").unwrap();
        add(&kept);
        // The same file in a deleted and a living note: the living one wins.
        for path in [&gone, &outside, &kept, &d.path().join("attachments/images/missing.png")] {
            s.delete_item(&add(path)).unwrap();
        }

        assert_eq!(run(&s, d.path(), |_| Err(std::io::Error::other("no Trash"))), 0);
        assert!(gone.exists() && thumb.exists(), "a failure changes nothing");
        assert_eq!(run(&s, d.path(), |f| std::fs::remove_file(f)), 1);
        assert!(!gone.exists() && !thumb.exists());
        assert!(kept.exists() && outside.exists());
        assert_eq!(run(&s, d.path(), |_| panic!("nothing left")), 0);
    }
}
