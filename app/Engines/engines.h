// whisper.cpp behind a few functions, see whisper_engine.cpp.
#pragma once

#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif
#define ENGINE_API __attribute__((visibility("default")))

typedef struct PosWhisper PosWhisper;
// NULL if the model cannot be loaded. An engine is used from one thread at a time.
ENGINE_API PosWhisper *pos_whisper_open(const char *path);
// 16 kHz mono samples in [-1, 1]; nothing is translated. `language`: "en", or NULL to detect it.
// `before`: what was said just before, or NULL. `quick`: twice as fast, for text that is shown for a
// moment; it may have a word wrong or twice. NULL if it fails, "" for silence. Freed with free().
ENGINE_API char *pos_whisper_transcribe(PosWhisper *whisper, const float *samples, int count, const char *language, const char *before, bool quick);
// The language of the last transcription.
ENGINE_API const char *pos_whisper_language(PosWhisper *whisper);
ENGINE_API void pos_whisper_close(PosWhisper *whisper);

#ifdef __cplusplus
}
#endif
