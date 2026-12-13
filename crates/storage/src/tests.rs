use super::*;

fn store() -> (tempfile::TempDir, Storage) {
    let dir = tempfile::tempdir().unwrap();
    let s = Storage::open(&dir.path().join("db.sqlite")).unwrap();
    (dir, s)
}

fn ai(title: &str) -> AiOutput {
    AiOutput {
        title: title.into(),
        description: "desc".into(),
        tags: vec!["Дизайн".into(), "rust".into()],
        image_text: String::new(),
    }
}

#[test]
fn capture_process_and_user_priority() {
    let (_d, s) = store();
    let id = s.create_item(Some("купить молоко и хлеб"), &[], now_ms()).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!(item.title_source, FieldSource::Placeholder);
    assert_eq!(item.job_status, JobStatus::Pending);

    // A title typed while the job runs must win over the AI result.
    s.set_user_field(&id, UserField::Title, Some("Моё")).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    assert_eq!(job.item_id, id);
    s.complete_job(&job, &ai("Покупки")).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!(item.title, "Моё");
    assert_eq!(item.title_source, FieldSource::User);
    assert_eq!(item.suggested_tags.len(), 2);
    // "Return AI variant".
    s.set_user_field(&id, UserField::Title, None).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!(item.title, "Покупки");
    assert_eq!(item.title_source, FieldSource::Ai);
}

#[test]
fn tags_dedupe_and_suggestions_filter() {
    let (_d, s) = store();
    let id = s.create_item(Some("x"), &[], now_ms()).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.complete_job(&job, &ai("t")).unwrap();
    let a = s.assign_tag(&id, "дизайн").unwrap();
    let b = s.assign_tag(&id, "ДИЗАЙН").unwrap();
    assert_eq!(a.id, b.id);
    let item = s.get_item(&id).unwrap();
    assert_eq!(item.tags.len(), 1);
    assert_eq!(item.suggested_tags, vec!["rust".to_string()]);
    assert_eq!(s.list_tags().unwrap()[0].count, 1);
}

#[test]
fn search_fts_and_like() {
    let (_d, s) = store();
    let id = s.create_item(Some("Позвонить в банк насчёт карты"), &[], now_ms()).unwrap();
    s.create_item(Some("other note"), &[], now_ms()).unwrap();
    let r = s.list_items(Place::Stack, Some("банк")).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].id, id);
    let r = s.list_items(Place::Stack, Some("ба")).unwrap();
    assert_eq!(r.len(), 1);
    let r = s.list_items(Place::Stack, Some("note")).unwrap();
    assert_eq!(r.len(), 1);
}

#[test]
fn delete_and_recover() {
    let (_d, s) = store();
    let id = s.create_item(Some("x"), &[], now_ms()).unwrap();
    s.claim_next_job().unwrap().unwrap();
    assert_eq!(s.recover_jobs().unwrap(), 1);
    s.delete_item(&id).unwrap();
    assert!(s.list_items(Place::Stack, None).unwrap().is_empty());
    assert!(s.claim_next_job().unwrap().is_none());
}

#[test]
fn requeue_takes_only_the_named_failure() {
    let (_d, s) = store();
    let missing = s.create_item(Some("a"), &[], now_ms()).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.fail_job(&job.id, "model file missing: /x", None).unwrap();
    let other = s.create_item(Some("b"), &[], now_ms()).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.fail_job(&job.id, "bad output", None).unwrap();

    assert_eq!(s.requeue_failed("model file missing").unwrap(), 1);
    assert_eq!(s.get_item(&other).unwrap().job_status, JobStatus::Failed);
    let item = s.get_item(&missing).unwrap();
    assert_eq!((item.job_status, item.job_error), (JobStatus::Pending, None));
    assert_eq!(s.claim_next_job().unwrap().unwrap().item_id, missing);
}

#[test]
fn retry_then_fail_is_visible_on_card() {
    let (_d, s) = store();
    let id = s.create_item(None, &[NewAttachment::image("/tmp/x.png")], now_ms()).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    assert_eq!(job.attempts, 0);
    s.fail_job(&job.id, "crash", Some(std::time::Duration::from_secs(60))).unwrap();
    assert_eq!(s.get_item(&id).unwrap().job_status, JobStatus::Pending);
    assert!(s.claim_next_job().unwrap().is_none(), "retry waits for its time");
    let wait = s.next_retry_in().unwrap().unwrap();
    assert!(wait > std::time::Duration::from_secs(50) && wait <= std::time::Duration::from_secs(60));
    let other = s.create_item(Some("next"), &[], now_ms()).unwrap();
    let j2 = s.claim_next_job().unwrap().unwrap();
    assert_eq!(j2.item_id, other, "a delayed retry does not block other jobs");
    s.complete_job(&j2, &ai("t")).unwrap();
    let job = s.claim_next_job_at(now_ms() + 61_000).unwrap().unwrap();
    assert_eq!(job.attempts, 1);
    s.fail_job(&job.id, "bad output", None).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!(item.job_status, JobStatus::Failed);
    assert_eq!(item.job_error.as_deref(), Some("bad output"));
    assert_eq!(item.title_source, FieldSource::Placeholder);
    assert!(s.claim_next_job().unwrap().is_none());
}

#[test]
fn stale_job_result_is_rejected() {
    let (_d, s) = store();
    let id = s.create_item(Some("x"), &[], now_ms()).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.recover_jobs().unwrap(); // e.g. app restarted meanwhile
    assert!(matches!(
        s.complete_job(&job, &ai("t")),
        Err(StorageError::NotFound)
    ));
    assert_eq!(s.get_item(&id).unwrap().title_source, FieldSource::Placeholder);
}

#[test]
fn completed_job_indexes_transcript() {
    let (_d, s) = store();
    let id = s.create_item(None, &[NewAttachment::audio("/tmp/a.wav")], now_ms()).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.set_attachment_text(&job.attachments[0].id, "расшифровка встречи").unwrap();
    assert_eq!(s.get_item(&id).unwrap().text, "расшифровка встречи", "there before the card");
    s.complete_job(&job, &ai("Голос")).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!(item.job_status, JobStatus::Completed);
    assert_eq!(item.text, "desc");
    let original = &item.attachments[1];
    assert_eq!((original.kind, original.text.as_deref()), (AttachmentKind::Original, Some("расшифровка встречи")));
    assert_eq!(s.list_items(Place::Stack, Some("встреч")).unwrap().len(), 1, "transcript is searchable");
}

#[test]
fn search_follows_edits_and_tags() {
    let (_d, s) = store();
    let id = s.create_item(Some("alpha"), &[], now_ms()).unwrap();
    s.set_user_field(&id, UserField::Title, Some("Квартальный отчёт")).unwrap();
    assert_eq!(s.list_items(Place::Stack, Some("квартал")).unwrap().len(), 1, "user title indexed");
    s.set_user_field(&id, UserField::Text, Some("про бюджет")).unwrap();
    assert_eq!(s.list_items(Place::Stack, Some("бюджет")).unwrap().len(), 1, "user description indexed");
    s.assign_tag(&id, "финансы").unwrap();
    assert_eq!(s.list_items(Place::Stack, Some("финанс")).unwrap().len(), 1, "tag names indexed");
}

#[test]
fn another_process_can_write_and_is_noticed() {
    let (dir, s) = store();
    let other = Storage::open(&dir.path().join("db.sqlite")).unwrap();
    let id = s.create_item(Some("x"), &[], now_ms()).unwrap();
    let before = s.version().unwrap();
    assert_eq!(s.version().unwrap(), before);
    other.assign_tag(&id, "Агент").unwrap();
    assert_ne!(s.version().unwrap(), before);
    assert_eq!(s.find_items(Place::Stack, None, Some("#агент"), 10).unwrap().len(), 1);
    // Both at once: each waits for the other instead of failing.
    std::thread::scope(|t| {
        for (n, store) in [&s, &other].into_iter().enumerate() {
            let id = &id;
            t.spawn(move || (0..40).for_each(|i| drop(store.assign_tag(id, &format!("{n}-{i}")).unwrap())));
        }
    });
    assert_eq!(s.get_item(&id).unwrap().tags.len(), 81);
}

#[test]
fn search_escapes_special_characters() {
    let (_d, s) = store();
    s.create_item(Some("скидка 50% на всё"), &[], now_ms()).unwrap();
    s.create_item(Some("цена 500"), &[], now_ms()).unwrap();
    assert_eq!(s.list_items(Place::Stack, Some("0%")).unwrap().len(), 1, "% is literal in LIKE");
    assert_eq!(s.list_items(Place::Stack, Some("\"50%")).unwrap().len(), 0, "quote does not break FTS");
    assert_eq!(s.list_items(Place::Stack, Some("  ")).unwrap().len(), 2, "blank query = no filter");
}

#[test]
fn unassign_and_counts_ignore_deleted_items() {
    let (_d, s) = store();
    let a = s.create_item(Some("a"), &[], now_ms()).unwrap();
    let b = s.create_item(Some("b"), &[], now_ms()).unwrap();
    let t = s.assign_tag(&a, "work").unwrap();
    s.assign_tag(&b, "Work").unwrap();
    assert_eq!(s.list_tags().unwrap()[0].count, 2);
    s.delete_item(&b).unwrap();
    assert_eq!(s.list_tags().unwrap()[0].count, 1);
    s.unassign_tag(&a, &t.id).unwrap();
    assert!(s.get_item(&a).unwrap().tags.is_empty());
    assert!(s.list_tags().unwrap().is_empty(), "an unused tag is gone");
    assert!(matches!(s.assign_tag(&a, " # "), Err(StorageError::Tag(TagError::Empty))));
}

#[test]
fn short_query_is_case_insensitive_for_cyrillic() {
    let (_d, s) = store();
    s.create_item(Some("Яблоко"), &[], now_ms()).unwrap();
    assert_eq!(s.list_items(Place::Stack, Some("яб")).unwrap().len(), 1);
    assert_eq!(s.list_items(Place::Stack, Some("ЯБ")).unwrap().len(), 1);
    assert_eq!(s.list_items(Place::Stack, Some("яблок")).unwrap().len(), 1, "trigram path folds case too");
}

#[test]
fn deleting_cancels_running_job() {
    let (_d, s) = store();
    let id = s.create_item(Some("x"), &[], now_ms()).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.delete_item(&id).unwrap();
    assert!(s.claim_next_job().unwrap().is_none());
    assert!(matches!(s.complete_job(&job, &ai("t")), Err(StorageError::NotFound)));
    assert!(matches!(s.delete_item(&id), Err(StorageError::NotFound)));
}

#[test]
fn list_batches_tags_and_jobs_per_item() {
    let (_d, s) = store();
    let a = s.create_item(Some("a"), &[], now_ms()).unwrap();
    let b = s.create_item(Some("b"), &[], now_ms()).unwrap();
    s.assign_tag(&a, "one").unwrap();
    s.assign_tag(&a, "two").unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.complete_job(&job, &ai("A")).unwrap();
    let list = s.list_items(Place::Stack, None).unwrap();
    let get = |id: &str| list.iter().find(|i| i.id == id).unwrap();
    let names: Vec<_> = get(&a).tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["one", "two"], "assignment order kept");
    assert!(get(&b).tags.is_empty());
    assert_eq!(get(&a).job_status, JobStatus::Completed);
    assert_eq!(get(&b).job_status, JobStatus::Pending);
    assert_eq!(get(&a).title, "A");
}

#[test]
fn edits_on_deleted_items_fail() {
    let (_d, s) = store();
    let id = s.create_item(Some("x"), &[], now_ms()).unwrap();
    s.delete_item(&id).unwrap();
    assert!(matches!(s.get_item(&id), Err(StorageError::NotFound)));
    assert!(matches!(
        s.set_user_field(&id, UserField::Title, Some("t")),
        Err(StorageError::NotFound)
    ));
    assert!(matches!(s.assign_tag(&id, "t"), Err(StorageError::NotFound)));
    assert!(matches!(s.unassign_tag(&id, "t"), Err(StorageError::NotFound)));
}

#[test]
fn reminder_set_replace_remove() {
    let (_d, s) = store();
    let id = s.create_item(Some("a"), &[], now_ms()).unwrap();
    let daily = Some(Repeat { every: 1, unit: RepeatUnit::Day });
    assert!(matches!(s.set_reminder(&id, "2020-01-01T09:00", None), Err(StorageError::Code("reminder_past"))));
    assert!(matches!(s.set_reminder(&id, "soon", None), Err(StorageError::Code("reminder_invalid"))));
    assert!(matches!(s.set_reminder("nope", "2099-01-01T09:00", None), Err(StorageError::NotFound)));

    s.set_reminder(&id, "2099-01-01T09:00", None).unwrap();
    s.set_reminder(&id, "2020-01-01T09:00", daily).unwrap();
    let r = s.get_item(&id).unwrap().reminder.unwrap();
    assert_eq!((r.start.as_str(), r.repeat), ("2020-01-01T09:00", daily));
    assert!(r.next_at.unwrap() > now_ms());
    assert_eq!(s.items_to_remind().unwrap().len(), 1);

    s.remove_reminder(&id).unwrap();
    assert!(s.get_item(&id).unwrap().reminder.is_none());
    // Set again after removal, then the item goes away.
    s.set_reminder(&id, "2099-01-01T09:00", None).unwrap();
    s.delete_item(&id).unwrap();
    assert!(s.items_to_remind().unwrap().is_empty());
}

#[test]
fn the_original_text_becomes_an_attachment_when_the_ai_changes_it() {
    let (_d, s) = store();
    let id = s.create_item(Some("зуб болит, в среду в 16 стоматолог"), &[], now_ms()).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!((item.text.as_str(), item.attachments.len()), ("зуб болит, в среду в 16 стоматолог", 0));
    assert_eq!(item.preview, "", "the title says it all");

    let job = s.claim_next_job().unwrap().unwrap();
    s.complete_job(&job, &AiOutput { description: String::new(), ..ai("Стоматолог") }).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!((item.text.as_str(), item.attachments.len()), ("зуб болит, в среду в 16 стоматолог", 0), "only a title");

    s.redo_item(&id).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.complete_job(&job, &ai("Стоматолог")).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!(item.text, "desc");
    assert_eq!(item.attachments[0].kind, AttachmentKind::Original);
    assert_eq!(item.attachments[0].text.as_deref(), Some("зуб болит, в среду в 16 стоматолог"));
    assert_eq!(s.list_items(Place::Stack, Some("болит")).unwrap().len(), 1, "and is found");
}

#[test]
fn several_attachments_of_one_note() {
    let (_d, s) = store();
    let dictated = NewAttachment { text: Some("купить билеты"), ..NewAttachment::audio("/a.wav") };
    let id = s.create_item(Some("купить билеты"), &[dictated, NewAttachment::image("/1.png")], now_ms()).unwrap();
    let old = s.claim_next_job().unwrap().unwrap();
    assert_eq!(old.own_words(), "купить билеты", "not twice");

    let second = s.attach(&id, NewAttachment::image("/2.png")).unwrap();
    assert!(s.complete_job(&old, &ai("t")).is_err(), "made without the second picture");
    let job = s.claim_next_job().unwrap().unwrap();
    let paths: Vec<_> = job.of_kind(AttachmentKind::Image).filter_map(|a| a.path.clone()).collect();
    assert_eq!(paths, ["/1.png", "/2.png"]);
    s.set_attachment_text(&second, "рейс 4471").unwrap();
    s.complete_job(&job, &ai("Билеты")).unwrap();
    assert_eq!(s.list_items(Place::Stack, Some("4471")).unwrap().len(), 1);

    assert_eq!(s.remove_attachment(&second).unwrap(), "/2.png");
    assert!(s.list_items(Place::Stack, Some("4471")).unwrap().is_empty());
    assert!(matches!(s.remove_attachment(&second), Err(StorageError::NotFound)));
    assert_eq!(s.delete_item(&id).unwrap(), ["/a.wav", "/1.png"]);
}

#[test]
fn editing_the_own_words_makes_no_second_text() {
    let (_d, s) = store();
    let id = s.create_item(None, &[NewAttachment::audio("/a.wav")], now_ms()).unwrap();
    let job = s.claim_next_job().unwrap().unwrap();
    s.set_attachment_text(&job.attachments[0].id, "позвонить Анне").unwrap();
    s.set_user_field(&id, UserField::Text, Some("позвонить Ане")).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!((item.text.as_str(), item.attachments.len()), ("позвонить Ане", 1));
    s.redo_item(&id).unwrap();
    assert_eq!(s.claim_next_job().unwrap().unwrap().own_words(), "позвонить Ане");
}

#[test]
fn what_was_said_stays_without_the_recording() {
    let (_d, s) = store();
    let id = s.create_item(Some("срочно"), &[NewAttachment::audio("/a.wav"), NewAttachment::image("/a.png")], now_ms()).unwrap();
    let files = s.claim_next_job().unwrap().unwrap().attachments;
    let audio = files[0].id.clone();
    s.set_attachment_text(&audio, "позвонить Ане").unwrap();
    s.remove_attachment(&files[1].id).unwrap();
    assert!(!s.get_item(&id).unwrap().attachments[0].in_text, "a picture has none of the user's words");
    s.remove_attachment(&audio).unwrap();
    let item = s.get_item(&id).unwrap();
    assert_eq!((item.text.as_str(), item.attachments.len()), ("срочно\n\nпозвонить Ане", 0));
}

#[test]
fn the_archive_keeps_notes_out_of_the_way() {
    let (_d, s) = store();
    let id = s.create_item(Some("купить молоко"), &[], now_ms()).unwrap();
    let other = s.create_item(Some("купить хлеб"), &[], now_ms()).unwrap();
    let start = putonstack_core::local_time(now_ms() + 86_400_000).replace(' ', "T");
    s.set_reminder(&id, &start, None).unwrap();
    s.move_item(&id, Place::Archive).unwrap();
    assert!(s.get_item(&id).unwrap().place == Place::Archive);
    let ids = |items: Vec<ItemView>| items.into_iter().map(|i| i.id).collect::<Vec<_>>();
    assert_eq!(ids(s.list_items(Place::Stack, Some("купить")).unwrap()), [other.as_str()]);
    assert_eq!(ids(s.list_items(Place::Archive, Some("купить")).unwrap()), [id.as_str()]);
    assert!(s.items_to_remind().unwrap().is_empty(), "silent in the archive");

    s.delete_item(&other).unwrap();
    assert_eq!(s.list_items(Place::Archive, Some("молоко")).unwrap().len(), 1, "still found");
    s.move_item(&id, Place::Stack).unwrap();
    assert_eq!(ids(s.list_items(Place::Stack, None).unwrap()), [id.as_str()]);
    assert_eq!(s.items_to_remind().unwrap().len(), 1);
    s.delete_item(&id).unwrap();
    assert!(matches!(s.move_item(&id, Place::Archive), Err(StorageError::NotFound)));
}

#[test]
fn permanent_notes_are_not_on_the_stack_but_remind() {
    let (_d, s) = store();
    let id = s.create_item(Some("wifi password"), &[], now_ms()).unwrap();
    s.set_reminder(&id, "2099-01-01T09:00", None).unwrap();
    s.move_item(&id, Place::Permanent).unwrap();
    assert!(s.list_items(Place::Stack, None).unwrap().is_empty() && s.list_items(Place::Archive, None).unwrap().is_empty());
    assert_eq!(s.list_items(Place::Permanent, Some("wifi")).unwrap().len(), 1);
    assert_eq!(s.items_to_remind().unwrap().len(), 1);
}
