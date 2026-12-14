#include "engines.h"
#include "whisper.h"

#include <TargetConditionals.h>
#include <algorithm>
#include <cstdio>
#include <cstring>
#include <string>

struct PosWhisper {
    whisper_context *context;
};

static void only_errors(ggml_log_level level, const char *text, void *) {
    if (level == GGML_LOG_LEVEL_ERROR) fputs(text, stderr);
}

PosWhisper *pos_whisper_open(const char *path) {
    whisper_log_set(only_errors, nullptr);
    auto params = whisper_context_default_params();
    // The simulator's Metal lacks what ggml needs.
    params.use_gpu = !TARGET_OS_SIMULATOR;
    whisper_context *context = whisper_init_from_file_with_params(path, params);
    return context ? new PosWhisper{context} : nullptr;
}

char *pos_whisper_transcribe(PosWhisper *whisper, const float *samples, int count, const char *language, const char *before, bool quick) {
    auto params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    params.language = language ? language : "auto";
    params.initial_prompt = before;
    params.translate = false;
    // It always looks at 30 seconds, however short the speech: 1500 steps of 20 ms. With fewer it
    // repeats sentences, below 768 in every fourth recording.
    if (quick) params.audio_ctx = std::min(1500, std::max(768, count / 320 + 128));
    params.temperature = 0;
    params.print_progress = params.print_realtime = params.print_timestamps = params.print_special = false;
    if (whisper_full(whisper->context, params, samples, count) != 0) return nullptr;
    std::string text;
    for (int i = 0; i < whisper_full_n_segments(whisper->context); i++) {
        text += whisper_full_get_segment_text(whisper->context, i);
    }
    return strdup(text.c_str());
}

const char *pos_whisper_language(PosWhisper *whisper) {
    return whisper_lang_str(whisper_full_lang_id(whisper->context));
}

void pos_whisper_close(PosWhisper *whisper) {
    if (!whisper) return;
    whisper_free(whisper->context);
    delete whisper;
}
