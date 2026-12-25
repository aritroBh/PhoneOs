// llama.cpp reports most problems by throwing C++ exceptions. One that reaches Rust ends the
// process, so every call that can throw goes through a function here that catches it and
// hands the message over instead.
//
// Each function takes a buffer for that message. An empty message means nothing was thrown.

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <exception>
#include <stdexcept>

#include "llama.h"
// Not installed with the others: how much memory a model takes, and its list of tensors.
#include "llama-ext.h"
#include "llama-model.h"

namespace {

void put(char * error, size_t size, const char * message) {
    if (size == 0) {
        return;
    }
    size_t n = 0;
    for (; n + 1 < size && message[n] != '\0'; ++n) {
        error[n] = message[n];
    }
    error[n] = '\0';
}

// Runs `call`; returns its result, or `failed` with the message of what was thrown.
template <typename Result, typename Call>
Result caught(char * error, size_t size, Result failed, Call call) {
    put(error, size, "");
    try {
        return call();
    } catch (const std::exception & e) {
        put(error, size, e.what()[0] == '\0' ? "unnamed error" : e.what());
    } catch (...) {
        put(error, size, "unknown error");
    }
    return failed;
}

// llama.cpp asserts much of what a file says about itself (that no two tokens are the same, how
// many layers there are), and a failed assertion ends the process. It calls `asserted` before
// that. While this thread opens a file `asserted` throws instead, and the loader refuses the
// file as it does for everything else that is wrong with one. Only then: a call to a model in
// use that is left in the middle would leave its context in no known state. An assertion on
// one of llama.cpp's own threads still ends the process.
thread_local bool opening = false;

void asserted(const char * message) {
    // Without the path the source had where it was compiled.
    const char * place_end = std::strstr(message, ": ");
    for (const char * c = message; place_end != nullptr && c < place_end; ++c) {
        if (*c == '/') {
            message = c + 1;
        }
    }
    if (opening) {
        throw std::runtime_error(message);
    }
    std::fprintf(stderr, "%s\n", message);
}

// As `caught`, for the calls that open a file.
template <typename Result, typename Call>
Result opened(char * error, size_t size, Result failed, Call call) {
    static const auto before = ggml_set_abort_callback(asserted);
    static_cast<void>(before);
    opening = true;
    const Result result = caught(error, size, failed, call);
    opening = false;
    return result;
}

} // namespace

extern "C" {

llama_model * jarvis_llm_load(const char * path, llama_model_params params, char * error, size_t size) {
    return opened(error, size, static_cast<llama_model *>(nullptr),
                  [&] { return llama_model_load_from_file(path, params); });
}

llama_context * jarvis_llm_context(llama_model * model, llama_context_params params, char * error, size_t size) {
    return opened(error, size, static_cast<llama_context *>(nullptr),
                  [&] { return llama_init_from_model(model, params); });
}

struct jarvis_llm_memory {
    uint64_t plain;    // weights as they are in the file
    uint64_t repacked; // weights copied and rearranged for speed
    uint64_t context;
    uint64_t compute;
    uint64_t converted; // room for one weight matrix as 32-bit numbers, for Accelerate
};

// What the model and its context take, or would take when the model was opened with
// `no_alloc`. False when it threw.
bool jarvis_llm_memory_of(const llama_context * context, jarvis_llm_memory * memory, char * error, size_t size) {
    return caught(error, size, false, [&] {
        *memory = {};
        for (const auto & [type, part] : llama_get_memory_breakdown(context)) {
            (type == ggml_backend_cpu_buffer_type() ? memory->plain : memory->repacked) += part.model;
            memory->context += part.context;
            memory->compute += part.compute;
        }
        if (ggml_backend_dev_by_type(GGML_BACKEND_DEVICE_TYPE_ACCEL) != nullptr) {
            const llama_model * model = llama_get_model(context);
            const int64_t vocabulary = llama_vocab_n_tokens(llama_model_get_vocab(model));
            for (const auto & [name, tensor] : llama_internal_get_tensor_map(model)) {
                // Not for the scores: only one token's are asked for at a time, and Accelerate
                // is used from 32 tokens on.
                if (ggml_n_dims(tensor) == 2 && tensor->ne[1] != vocabulary) {
                    memory->converted = std::max<uint64_t>(memory->converted, ggml_nelements(tensor) * sizeof(float));
                }
            }
        }
        return true;
    });
}

// As llama_tokenize: the number of tokens, or minus the number there would be when `room` is
// too small. 0 with a message when it threw.
int32_t jarvis_llm_tokenize(const llama_vocab * vocab, const char * text, int32_t length, llama_token * tokens,
                            int32_t room, bool control, char * error, size_t size) {
    return caught(error, size, static_cast<int32_t>(0), [&] {
        return llama_tokenize(vocab, text, length, tokens, room, /*add_special=*/false, control);
    });
}

// As llama_decode. -1000 with a message when it threw.
int32_t jarvis_llm_decode(llama_context * context, llama_batch batch, char * error, size_t size) {
    return caught(error, size, static_cast<int32_t>(-1000), [&] { return llama_decode(context, batch); });
}

// Forgets the positions from `keep` on. False when the memory cannot.
bool jarvis_llm_truncate(llama_context * context, int32_t keep, char * error, size_t size) {
    return caught(error, size, false, [&] {
        return llama_memory_seq_rm(llama_get_memory(context), /*seq_id=*/0, keep, /*p1=*/-1);
    });
}

void jarvis_llm_clear(llama_context * context, char * error, size_t size) {
    caught(error, size, 0, [&] {
        llama_memory_clear(llama_get_memory(context), /*data=*/true);
        return 0;
    });
}

// Of the state only the part that cannot be cut back is saved (PARTIAL_ONLY): the recurrent
// state, or the cache of a sliding window. The ordinary attention cache of the other layers
// stays in place and is cut back to the same position.
size_t jarvis_llm_state_size(llama_context * context, char * error, size_t size) {
    return caught(error, size, static_cast<size_t>(0),
                  [&] { return llama_state_seq_get_size_ext(context, /*seq_id=*/0, LLAMA_STATE_SEQ_FLAGS_PARTIAL_ONLY); });
}

// The number of bytes written, 0 when it failed.
size_t jarvis_llm_state_save(llama_context * context, uint8_t * to, size_t room, char * error, size_t size) {
    return caught(error, size, static_cast<size_t>(0), [&] {
        return llama_state_seq_get_data_ext(context, to, room, /*seq_id=*/0, LLAMA_STATE_SEQ_FLAGS_PARTIAL_ONLY);
    });
}

// The number of bytes read, 0 when it failed.
size_t jarvis_llm_state_restore(llama_context * context, const uint8_t * from, size_t length, char * error,
                                size_t size) {
    return caught(error, size, static_cast<size_t>(0), [&] {
        return llama_state_seq_set_data_ext(context, from, length, /*dest_seq_id=*/0,
                                            LLAMA_STATE_SEQ_FLAGS_PARTIAL_ONLY);
    });
}

llama_sampler * jarvis_llm_grammar(const llama_vocab * vocab, const char * grammar, const char * root, char * error,
                                   size_t size) {
    return caught(error, size, static_cast<llama_sampler *>(nullptr),
                  [&] { return llama_sampler_init_grammar(vocab, grammar, root); });
}

// Sets the logit of every candidate that may not follow to minus infinity. False when it threw.
bool jarvis_llm_grammar_filter(llama_sampler * grammar, llama_token_data * candidates, size_t count, char * error,
                               size_t size) {
    return caught(error, size, false, [&] {
        llama_token_data_array array = {candidates, count, /*selected=*/-1, /*sorted=*/false};
        llama_sampler_apply(grammar, &array);
        return true;
    });
}

bool jarvis_llm_grammar_accept(llama_sampler * grammar, llama_token token, char * error, size_t size) {
    return caught(error, size, false, [&] {
        llama_sampler_accept(grammar, token);
        return true;
    });
}

} // extern "C"
