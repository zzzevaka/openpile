-- putonstack PoC schema. IDs: UUID v7 text. Time: ms UTC.
-- Capture data (kind, content_text, attachment_path) is immutable after insert;
-- *_user columns hold manual edits and are never written by AI.
CREATE TABLE items (
  id               TEXT PRIMARY KEY,
  kind             TEXT NOT NULL,
  created_at       INTEGER NOT NULL,
  updated_at       INTEGER NOT NULL,
  revision         INTEGER NOT NULL DEFAULT 1,
  deleted_at       INTEGER,
  archived_at      INTEGER,
  device_id        TEXT NOT NULL,
  content_text     TEXT,
  attachment_path  TEXT,
  title_user       TEXT,
  description_user TEXT,
  current_result_id TEXT
);
CREATE INDEX items_created ON items(created_at DESC);

CREATE TABLE processing_jobs (
  id          TEXT PRIMARY KEY,
  item_id     TEXT NOT NULL REFERENCES items(id),
  status      TEXT NOT NULL,
  attempts    INTEGER NOT NULL DEFAULT 0,
  error       TEXT,
  model       TEXT,
  prompt_version TEXT,
  created_at  INTEGER NOT NULL,
  started_at  INTEGER,
  finished_at INTEGER
);
CREATE INDEX jobs_status ON processing_jobs(status, created_at);
CREATE INDEX jobs_item ON processing_jobs(item_id, created_at DESC);

CREATE TABLE processing_results (
  id             TEXT PRIMARY KEY,
  job_id         TEXT NOT NULL REFERENCES processing_jobs(id),
  item_id        TEXT NOT NULL REFERENCES items(id),
  title          TEXT,
  description    TEXT,
  suggested_tags TEXT NOT NULL DEFAULT '[]',
  transcript     TEXT,
  image_text     TEXT,
  created_at     INTEGER NOT NULL
);

CREATE TABLE tags (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  norm       TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  revision   INTEGER NOT NULL DEFAULT 1,
  deleted_at INTEGER
);

CREATE TABLE item_tags (
  item_id    TEXT NOT NULL REFERENCES items(id),
  tag_id     TEXT NOT NULL REFERENCES tags(id),
  created_at INTEGER NOT NULL,
  PRIMARY KEY (item_id, tag_id)
);

CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- Search index, maintained by code in the same transaction as the source rows.
CREATE VIRTUAL TABLE items_fts USING fts5(
  item_id UNINDEXED, title, description, body, tags,
  tokenize = 'trigram'
);
