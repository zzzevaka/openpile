-- A note is text with attachments: pictures and recordings, any number of them.
-- The kinds of notes (text, screenshot, audio) are gone.
CREATE TABLE attachments (
  id         TEXT PRIMARY KEY,
  item_id    TEXT NOT NULL REFERENCES items(id),
  kind       TEXT NOT NULL,              -- image, audio
  path       TEXT,                       -- NULL: the file of a deleted one is gone
  text       TEXT,                       -- read in the picture or heard in the recording
  in_text    INTEGER NOT NULL DEFAULT 0, -- 1: what was heard is part of the note's own text
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  revision   INTEGER NOT NULL DEFAULT 1,
  deleted_at INTEGER
);
CREATE INDEX attachments_item ON attachments(item_id, created_at);

INSERT INTO attachments(id, item_id, kind, path, text, created_at, updated_at)
SELECT lower(substr(h,1,8) || '-' || substr(h,9,4) || '-4' || substr(h,14,3) || '-a' || substr(h,18,3) || '-' || substr(h,21,12)),
       item_id, kind, path, text, created_at, updated_at
FROM (SELECT hex(randomblob(16)) AS h, i.id AS item_id,
             CASE i.kind WHEN 'audio' THEN 'audio' ELSE 'image' END AS kind, i.attachment_path AS path,
             CASE i.kind WHEN 'audio' THEN r.transcript ELSE r.image_text END AS text, i.created_at, i.updated_at
      FROM items i LEFT JOIN processing_results r ON r.id = i.current_result_id
      WHERE i.attachment_path IS NOT NULL);

ALTER TABLE items DROP COLUMN kind;
ALTER TABLE items DROP COLUMN attachment_path;
ALTER TABLE processing_results DROP COLUMN transcript;
ALTER TABLE processing_results DROP COLUMN image_text;
