// The Rust core of Put On Stack, see crates/ffi/src/lib.rs.
#ifndef PUTONSTACK_H
#define PUTONSTACK_H

typedef struct PosCore PosCore;

// Opens the database, creating it if needed. NULL if that fails.
PosCore *pos_open(const char *path);

// Runs one request: JSON in, JSON out, {"ok": …} or {"error": "…"}. From any thread.
// The answer is freed with pos_free.
char *pos_call(const PosCore *core, const char *request);

void pos_free(char *answer);

// Only on the Mac: the command line. `args` without the name of the program. The exit status.
int pos_cli(const char *path, int count, char *const *args);

#endif
