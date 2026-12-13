// The Rust core of Put On Stack, see crates/mobile/src/lib.rs.
#pragma once

typedef struct PosCore PosCore;

// Opens the database, creating it if needed. NULL if that fails.
PosCore *pos_open(const char *path);

// Runs one request: JSON in, JSON out, {"ok": …} or {"error": "…"}. From any thread.
// The answer is freed with pos_free.
char *pos_call(const PosCore *core, const char *request);

void pos_free(char *answer);
