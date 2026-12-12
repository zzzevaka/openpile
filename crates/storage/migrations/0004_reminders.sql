-- At most one reminder per item, so the item id is the key: two devices that
-- set one on the same item update the same row once there is a sync.
CREATE TABLE reminders (
  item_id      TEXT PRIMARY KEY REFERENCES items(id),
  start_local  TEXT NOT NULL,   -- "2026-12-13T09:00", wall-clock time
  repeat_every INTEGER,         -- NULL: one time
  repeat_unit  TEXT,            -- hour, day, week, month
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  revision     INTEGER NOT NULL DEFAULT 1,
  deleted_at   INTEGER
);
