-- IDs: UUID v7 text. Time: ms UTC. Files: names in the app's folder for attachments.
CREATE TABLE items (
  id             TEXT PRIMARY KEY,
  created_at     INTEGER NOT NULL,
  place          TEXT NOT NULL DEFAULT 'stack', -- stack, permanent, archive
  moved_at       INTEGER,            -- there
  own_text       TEXT,               -- typed or dictated by the user
  title_user     TEXT,               -- edits by the user, never written by the model
  text_user      TEXT,
  title_ai       TEXT,
  text_ai        TEXT,
  suggested_tags TEXT NOT NULL DEFAULT '[]',

  -- Making the card. `job` changes when it is started anew: an answer for an older one is dropped.
  job            TEXT NOT NULL,
  job_status     TEXT NOT NULL,      -- pending, running, completed, failed
  job_error      TEXT,
  attempts       INTEGER NOT NULL DEFAULT 0,
  queued_at      INTEGER NOT NULL,
  retry_at       INTEGER,

  remind_start   TEXT,               -- "2026-12-13T09:00", wall-clock time
  repeat_every   INTEGER,            -- NULL: one time
  repeat_unit    TEXT
);
CREATE INDEX items_created ON items(place, created_at DESC);
CREATE INDEX items_queue ON items(job_status, queued_at);

CREATE TABLE attachments (
  id         TEXT PRIMARY KEY,
  item_id    TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  kind       TEXT NOT NULL,          -- image, audio
  path       TEXT NOT NULL,
  text       TEXT,                   -- read in the picture or heard in the recording; NULL: not yet
  in_text    INTEGER NOT NULL DEFAULT 0 -- what was heard is part of own_text already
);
CREATE INDEX attachments_item ON attachments(item_id);

CREATE TABLE tags (
  id   TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  norm TEXT NOT NULL UNIQUE
);

CREATE TABLE item_tags (
  item_id TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  tag_id  TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  PRIMARY KEY (item_id, tag_id)
);

-- Search index, maintained by code in the same transaction as the source rows.
CREATE VIRTUAL TABLE items_fts USING fts5(
  item_id UNINDEXED, title, text, body, tags,
  tokenize = 'trigram'
);
