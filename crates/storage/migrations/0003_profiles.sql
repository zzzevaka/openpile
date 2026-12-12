-- Profiles: each has its own items and tags. Ids, updated_at, revision and
-- deleted_at follow the items table, so profiles can be synced later.
CREATE TABLE profiles (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  revision   INTEGER NOT NULL DEFAULT 1,
  deleted_at INTEGER
);

-- The first profile takes over everything that exists. Random UUID v4; the app
-- fills in the name in the user's language.
INSERT INTO profiles(id, name, created_at, updated_at)
SELECT lower(substr(h,1,8) || '-' || substr(h,9,4) || '-4' || substr(h,14,3) || '-a' || substr(h,18,3) || '-' || substr(h,21,12)),
       '', now, now
FROM (SELECT hex(randomblob(16)) AS h, CAST(unixepoch('subsec') * 1000 AS INTEGER) AS now);

ALTER TABLE items ADD COLUMN profile_id TEXT REFERENCES profiles(id);
UPDATE items SET profile_id = (SELECT id FROM profiles);
CREATE INDEX items_profile ON items(profile_id, created_at DESC);
DROP INDEX items_created;

-- Tag names are unique within a profile now. SQLite cannot change a UNIQUE
-- constraint, so both tag tables are rebuilt.
CREATE TABLE tags_new (
  id         TEXT PRIMARY KEY,
  profile_id TEXT NOT NULL REFERENCES profiles(id),
  name       TEXT NOT NULL,
  norm       TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  revision   INTEGER NOT NULL DEFAULT 1,
  deleted_at INTEGER,
  UNIQUE (profile_id, norm)
);
INSERT INTO tags_new(id, profile_id, name, norm, created_at, updated_at, revision, deleted_at)
SELECT id, (SELECT id FROM profiles), name, norm, created_at, updated_at, revision, deleted_at FROM tags;

CREATE TABLE item_tags_new (
  item_id    TEXT NOT NULL REFERENCES items(id),
  tag_id     TEXT NOT NULL REFERENCES tags_new(id),
  created_at INTEGER NOT NULL,
  PRIMARY KEY (item_id, tag_id)
);
INSERT INTO item_tags_new SELECT item_id, tag_id, created_at FROM item_tags;

DROP TABLE item_tags;
DROP TABLE tags;
ALTER TABLE tags_new RENAME TO tags;
ALTER TABLE item_tags_new RENAME TO item_tags;
