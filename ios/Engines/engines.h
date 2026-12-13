// llama.cpp and whisper.cpp behind a few functions. Each is a framework of its own that
// exports nothing else, since both bring their own, different ggml.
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

typedef struct PosLlama PosLlama;
// NULL if the model cannot be loaded. An engine is used from one thread at a time.
ENGINE_API PosLlama *pos_llama_open(const char *path, int context_tokens);
// One answer to a conversation, in the form of the grammar (GBNF). Freed with free().
// NULL if it fails: the conversation is too long, the answer is cut off, the GPU is not there.
ENGINE_API char *pos_llama_chat(PosLlama *llama, const char *const *roles, const char *const *texts, int count,
                                const char *grammar, float temperature, int max_tokens);
ENGINE_API void pos_llama_close(PosLlama *llama);

#ifdef __cplusplus
}
#endif
