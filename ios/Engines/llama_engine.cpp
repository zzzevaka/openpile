#include "engines.h"
#include "llama.h"

#include <TargetConditionals.h>
#include <algorithm>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

static const int BATCH = 512;

struct PosLlama {
    llama_model *model;
    llama_context *context;
};

static void only_errors(ggml_log_level level, const char *text, void *) {
    if (level == GGML_LOG_LEVEL_ERROR) fputs(text, stderr);
}

PosLlama *pos_llama_open(const char *path, int context_tokens) {
    static std::once_flag once;
    std::call_once(once, [] {
        llama_log_set(only_errors, nullptr);
        llama_backend_init();
    });
    auto model_params = llama_model_default_params();
    // The simulator's Metal lacks what ggml needs.
    model_params.n_gpu_layers = TARGET_OS_SIMULATOR ? 0 : 999;
    llama_model *model = llama_model_load_from_file(path, model_params);
    if (!model) return nullptr;
    auto params = llama_context_default_params();
    params.n_ctx = context_tokens;
    params.n_batch = BATCH;
    // Half the memory for the conversation, which counts on a phone.
    params.flash_attn_type = LLAMA_FLASH_ATTN_TYPE_ENABLED;
    params.type_k = params.type_v = GGML_TYPE_Q8_0;
    llama_context *context = llama_init_from_model(model, params);
    if (!context) {
        llama_model_free(model);
        return nullptr;
    }
    return new PosLlama{model, context};
}

static std::string prompt_of(const llama_model *model, const std::vector<llama_chat_message> &messages) {
    const char *chat_template = llama_model_chat_template(model, nullptr);
    std::string prompt(8192, '\0');
    for (;;) {
        int length = llama_chat_apply_template(chat_template, messages.data(), messages.size(), true, prompt.data(), prompt.size());
        if (length < 0) return "";
        bool fits = length <= (int) prompt.size();
        prompt.resize(length);
        if (fits) return prompt;
    }
}

static bool decode(llama_context *context, llama_token *tokens, int count) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    return llama_decode(context, llama_batch_get_one(tokens, count)) == 0;
#pragma clang diagnostic pop
}

char *pos_llama_chat(PosLlama *llama, const char *const *roles, const char *const *texts, int count,
                     const char *grammar, float temperature, int max_tokens) {
    const llama_vocab *vocab = llama_model_get_vocab(llama->model);

    std::vector<llama_chat_message> messages;
    for (int i = 0; i < count; i++) messages.push_back({roles[i], texts[i]});
    std::string prompt = prompt_of(llama->model, messages);

    std::vector<llama_token> tokens(prompt.size() + 8);
    int n = llama_tokenize(vocab, prompt.data(), prompt.size(), tokens.data(), tokens.size(), true, true);
    if (prompt.empty() || n <= 0 || n + max_tokens > (int) llama_n_ctx(llama->context)) return nullptr;

    llama_sampler *rules = llama_sampler_init_grammar(vocab, grammar, "root");
    if (!rules) return nullptr;
    llama_sampler *sampler = llama_sampler_chain_init(llama_sampler_chain_default_params());
    llama_sampler_chain_add(sampler, rules);
    if (temperature > 0) {
        llama_sampler_chain_add(sampler, llama_sampler_init_top_k(40));
        llama_sampler_chain_add(sampler, llama_sampler_init_top_p(0.95f, 1));
        llama_sampler_chain_add(sampler, llama_sampler_init_temp(temperature));
        llama_sampler_chain_add(sampler, llama_sampler_init_dist(LLAMA_DEFAULT_SEED));
    } else {
        llama_sampler_chain_add(sampler, llama_sampler_init_greedy());
    }

    llama_memory_clear(llama_get_memory(llama->context), true);
    bool ok = true, finished = false;
    for (int at = 0; ok && at < n; at += BATCH) {
        ok = decode(llama->context, &tokens[at], std::min(BATCH, n - at));
    }
    std::string answer;
    for (int i = 0; ok && i < max_tokens; i++) {
        llama_token token = llama_sampler_sample(sampler, llama->context, -1);
        if (llama_vocab_is_eog(vocab, token)) {
            finished = true;
            break;
        }
        char piece[256];
        int size = llama_token_to_piece(vocab, token, piece, sizeof piece, 0, false);
        if (size > 0) answer.append(piece, size);
        ok = decode(llama->context, &token, 1);
    }
    llama_sampler_free(sampler);
    return ok && finished ? strdup(answer.c_str()) : nullptr;
}

void pos_llama_close(PosLlama *llama) {
    if (!llama) return;
    llama_free(llama->context);
    llama_model_free(llama->model);
    delete llama;
}
