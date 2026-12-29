// Hushpen's device probe: times one small fixed graph, shaped like a speech encoder block
// (Q8_0 weights, 256 frames, 4 layers of matmul, GELU, add, norm and softmax), on the first GPU
// device ggml sees or on the CPU. The app runs it once per GPU list to pick the fastest device.

// The cmake crate can drop every Release flag with MSVC, /O2 and NDEBUG together, and speech then
// runs many times slower with no other sign. build.rs passes them back.
#if defined(_MSC_VER) && !defined(NDEBUG)
#error "whisper.cpp is built without its Release flags: see the msvc block in build.rs"
#endif

#include "parakeet.h"
#include "hushpen-pace.h"

#include "ggml.h"
#include "ggml-alloc.h"
#include "ggml-backend.h"
#include "ggml-cpu.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <vector>

namespace {

constexpr int EMBED = 1024;
constexpr int HIDDEN = 2048;
constexpr int FRAMES = 256;
constexpr int LAYERS = 4;
constexpr int RUNS = 5;

void fill_q8(ggml_tensor * t, int seed) {
    const int64_t cols = t->ne[0];
    const int64_t rows = t->ne[1];
    std::vector<float> src(cols * rows);
    for (size_t i = 0; i < src.size(); ++i) {
        src[i] = 0.05f * std::sin(0.001f * (float)(i * 7 + seed));
    }
    std::vector<uint8_t> dst(ggml_nbytes(t));
    ggml_quantize_chunk(GGML_TYPE_Q8_0, src.data(), dst.data(), 0, rows, cols, nullptr);
    ggml_backend_tensor_set(t, dst.data(), 0, dst.size());
}

double run(ggml_backend_t backend) {
    ggml_init_params wparams = { ggml_tensor_overhead() * (2 * LAYERS + 2), nullptr, true };
    ggml_context * wctx = ggml_init(wparams);
    std::vector<ggml_tensor *> up, down;
    for (int l = 0; l < LAYERS; ++l) {
        up.push_back(ggml_new_tensor_2d(wctx, GGML_TYPE_Q8_0, EMBED, HIDDEN));
        down.push_back(ggml_new_tensor_2d(wctx, GGML_TYPE_Q8_0, HIDDEN, EMBED));
    }
    ggml_tensor * input = ggml_new_tensor_2d(wctx, GGML_TYPE_F32, EMBED, FRAMES);
    ggml_backend_buffer_t weights = ggml_backend_alloc_ctx_tensors(wctx, backend);
    double ms = -1;
    if (weights) {
        for (int l = 0; l < LAYERS; ++l) {
            fill_q8(up[l], l);
            fill_q8(down[l], l + 100);
        }
        std::vector<float> x((size_t)EMBED * FRAMES);
        for (size_t i = 0; i < x.size(); ++i) {
            x[i] = std::cos(0.01f * (float)i);
        }
        ggml_backend_tensor_set(input, x.data(), 0, ggml_nbytes(input));

        ggml_init_params gparams = { ggml_tensor_overhead() * 256 + ggml_graph_overhead(), nullptr, true };
        ggml_context * gctx = ggml_init(gparams);
        ggml_tensor * cur = input;
        for (int l = 0; l < LAYERS; ++l) {
            ggml_tensor * h = ggml_gelu(gctx, ggml_mul_mat(gctx, up[l], cur));
            cur = ggml_norm(gctx, ggml_add(gctx, cur, ggml_mul_mat(gctx, down[l], h)), 1e-5f);
            ggml_tensor * scores = ggml_soft_max(gctx, ggml_mul_mat(gctx, cur, cur));
            cur = ggml_add(gctx, cur, ggml_mul_mat(gctx, ggml_cont(gctx, ggml_transpose(gctx, cur)), scores));
        }
        ggml_cgraph * graph = ggml_new_graph(gctx);
        ggml_build_forward_expand(graph, cur);
        ggml_gallocr_t galloc = ggml_gallocr_new(ggml_backend_get_default_buffer_type(backend));
        if (ggml_gallocr_alloc_graph(galloc, graph)) {
            std::vector<double> times;
            bool ok = true;
            for (int r = 0; r <= RUNS && ok; ++r) {
                auto start = std::chrono::steady_clock::now();
                ok = ggml_backend_graph_compute(backend, graph) == GGML_STATUS_SUCCESS;
                ggml_backend_synchronize(backend);
                auto end = std::chrono::steady_clock::now();
                if (r > 0) {  // the first run warms shaders and caches
                    times.push_back(std::chrono::duration<double, std::milli>(end - start).count());
                }
            }
            if (ok) {
                std::sort(times.begin(), times.end());
                ms = times[times.size() / 2];
            }
        }
        ggml_gallocr_free(galloc);
        ggml_free(gctx);
        ggml_backend_buffer_free(weights);
    }
    ggml_free(wctx);
    return ms;
}

}  // namespace

extern "C" void hushpen_set_pace(void (*hook)(void)) {
    hushpen_pace_hook().store(hook, std::memory_order_release);
}

extern "C" double hushpen_device_probe(bool use_gpu, int n_threads, char * name, size_t name_cap, bool * integrated) {
    if (name_cap > 0) {
        name[0] = '\0';
    }
    *integrated = false;
    ggml_backend_dev_t dev = nullptr;
    for (size_t i = 0; i < ggml_backend_dev_count(); ++i) {
        ggml_backend_dev_t cur = ggml_backend_dev_get(i);
        enum ggml_backend_dev_type type = ggml_backend_dev_type(cur);
        bool gpu = type == GGML_BACKEND_DEVICE_TYPE_GPU || type == GGML_BACKEND_DEVICE_TYPE_IGPU;
        if (gpu == use_gpu) {
            dev = cur;
            break;
        }
    }
    if (!dev) {
        return -1;
    }
    if (name_cap > 0) {
        snprintf(name, name_cap, "%s", ggml_backend_dev_description(dev));
    }
    *integrated = ggml_backend_dev_type(dev) == GGML_BACKEND_DEVICE_TYPE_IGPU;
    ggml_backend_t backend = ggml_backend_dev_init(dev, nullptr);
    if (!backend) {
        return -1;
    }
    if (!use_gpu) {
        ggml_backend_cpu_set_n_threads(backend, n_threads);
    }
    double ms = run(backend);
    ggml_backend_free(backend);
    return ms;
}
