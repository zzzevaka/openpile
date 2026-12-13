// whisper.cpp behind a few functions, see whisper_engine.cpp.
#pragma once

#ifdef __cplusplus
extern "C" {
#endif
#define ENGINE_API __attribute__((visibility("default")))

typedef struct PosWhisper PosWhisper;
// NULL if the model cannot be loaded. An engine is used from one thread at a time.
ENGINE_API PosWhisper *pos_whisper_open(const char *path);
// 16 kHz mono samples in [-1, 1]; the language is detected, nothing is translated.
// NULL if it fails, "" for silence. Freed with free().
ENGINE_API char *pos_whisper_transcribe(PosWhisper *whisper, const float *samples, int count);
ENGINE_API void pos_whisper_close(PosWhisper *whisper);

#ifdef __cplusplus
}
#endif
