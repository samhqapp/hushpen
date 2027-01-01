// Hushpen's C entry points for Cohere Transcribe 2. Every call catches C++ exceptions so none
// crosses into Rust; the last failure is kept per thread for hushpen_cohere_error().
#include "parakeet.h"
#include "cohere_v2.h"

#include <cstdio>
#include <exception>
#include <string>

namespace {
thread_local char error_text[512] = {};

template<class Fn> auto guarded(Fn fn) noexcept -> decltype(fn()) {
    try {
        return fn();
    } catch (const std::exception& e) {
        std::snprintf(error_text, sizeof(error_text), "%s", e.what());
    } catch (...) {
        std::snprintf(error_text, sizeof(error_text), "Unknown Cohere inference error");
    }
    return nullptr;
}

void fail(const char* text) { std::snprintf(error_text, sizeof(error_text), "%s", text); }

void json_string(std::string& out, const char* s) {
    out += '"';
    for (; s && *s; s++) {
        const unsigned char c = *s;
        if (c == '"' || c == '\\') {
            out += '\\';
            out += (char)c;
        } else if (c < 0x20) {
            char buf[8];
            std::snprintf(buf, sizeof(buf), "\\u%04x", c);
            out += buf;
        } else {
            out += (char)c;
        }
    }
    out += '"';
}
}

struct hushpen_cohere_model {
    cohere_v2_context* ctx = nullptr;
    bool gpu = false;
    std::string result;
};

namespace {
// The Rust cancellation flag behind data is borrowed for one call only.
struct AbortScope {
    cohere_v2_context* ctx;
    AbortScope(cohere_v2_context* ctx, ggml_abort_callback abort, void* data) : ctx(ctx) {
        cohere_v2_set_abort(ctx, abort, data);
    }
    ~AbortScope() { cohere_v2_set_abort(ctx, nullptr, nullptr); }
};
}

extern "C" hushpen_cohere_model* hushpen_cohere_load(const char* path, bool use_gpu, int threads) {
    return guarded([&]() -> hushpen_cohere_model* {
        if (!path || threads < 1) {
            fail("Invalid Cohere model load parameters");
            return nullptr;
        }
        auto params = cohere_v2_context_default_params();
        params.n_threads = threads;
        params.verbosity = 0;
        params.use_gpu = use_gpu;
        params.word_timestamps = true;
        cohere_v2_context* ctx = cohere_v2_init_from_file(path, params);
        if (!ctx) {
            fail("Could not load the Cohere Transcribe GGUF");
            return nullptr;
        }
        auto* model = new hushpen_cohere_model();
        model->ctx = ctx;
        model->gpu = use_gpu;
        return model;
    });
}

extern "C" void hushpen_cohere_release_scratch(hushpen_cohere_model* model) {
    cohere_v2_release_scratch(model->ctx);
}

extern "C" void hushpen_cohere_free(hushpen_cohere_model* model) {
    if (!model) return;
    cohere_v2_free(model->ctx);
    delete model;
}

extern "C" bool hushpen_cohere_gpu(const hushpen_cohere_model* model) { return model && model->gpu; }

extern "C" bool hushpen_cohere_supports(hushpen_cohere_model* model, const char* lang) {
    return model && cohere_v2_is_supported_language(model->ctx, lang);
}

extern "C" const char* hushpen_cohere_error(void) { return error_text[0] ? error_text : nullptr; }

extern "C" const char* hushpen_cohere_transcribe(hushpen_cohere_model* model, const float* pcm, int n,
                                                 const char* lang, ggml_abort_callback abort, void* abort_data) {
    return guarded([&]() -> const char* {
        if (!model || n < 0 || (n && !pcm)) {
            fail("Invalid Cohere audio buffer");
            return nullptr;
        }
        const AbortScope scope(model->ctx, abort, abort_data);
        cohere_v2_result* r = cohere_v2_transcribe_ex(model->ctx, pcm, n, lang ? lang : "auto", "verbatim");
        if (!r) {
            fail("Cohere Transcribe returned no result");
            return nullptr;
        }
        std::string& out = model->result;
        out = "{\"text\":";
        json_string(out, r->text);
        if (r->compact)
            out += ",\"compact\":true";
        out += ",\"words\":[";
        for (int i = 0; i < r->n_words; i++) {
            char times[64];
            std::snprintf(times, sizeof(times), ",\"start\":%.3f,\"end\":%.3f}", r->words[i].t0, r->words[i].t1);
            if (i)
                out += ",";
            out += r->words[i].whole_chunk ? "{\"chunk\":" : "{\"word\":";
            json_string(out, r->words[i].text);
            out += times;
        }
        out += "]}";
        cohere_v2_result_free(r);
        return out.c_str();
    });
}
