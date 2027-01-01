#pragma once
// The transducer predictor and joint of Parakeet as plain CPU code, for a model whose encoder runs
// on Metal or Vulkan. A step is a few small matrix products: as a graph on the GPU most of its time is the
// round trip, and it takes the GPU away from the encoder of the next span.
//
// Keep the weights at full precision. With 8-bit rows the decoder skipped a whole clause of a
// 30 minute recording that it finds with F32.

#if defined(__APPLE__) || (defined(_M_X64) && !defined(_M_ARM64EC))
#define HUSHPEN_CPU_DECODER 1

#if defined(__APPLE__)
#include <Accelerate/Accelerate.h>
#else
#include <immintrin.h>
#include <intrin.h>

// The OS must save the XMM and YMM registers across context switches.
static bool hushpen_has_avx_fma() {
    int regs[4];
    __cpuid(regs, 1);
    constexpr int required = (1 << 27) | (1 << 28) | (1 << 12); // OSXSAVE, AVX, FMA
    return (regs[2] & required) == required && (_xgetbv(0) & 6) == 6;
}
#endif

#include <algorithm>
#include <cmath>
#include <vector>

static void hushpen_tanh(float * dst, const float * src, int n) {
#if defined(__APPLE__)
    vvtanhf(dst, src, &n);
#else
    for (int i = 0; i < n; ++i) {
        dst[i] = std::tanh(src[i]);
    }
#endif
}

// Views of F32 tensors in host memory, which the model owns.
struct hushpen_matrix {
    const float * data = nullptr;
    int rows = 0;
    int cols = 0;

    // y += this * x
#if defined(__APPLE__)
    void add_product(const float * x, float * y) const {
        // Deprecated, but its replacement needs macOS 13.3 and Hushpen runs on 13.0.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        cblas_sgemv(CblasRowMajor, CblasNoTrans, rows, cols, 1.0f, data, cols, x, 1, 1.0f, y, 1);
#pragma clang diagnostic pop
    }
#else
    // Keep AVX instructions inside this function. The rest of the file targets baseline x64.
#ifdef __clang__
    __attribute__((target("avx,fma")))
#endif
    __declspec(noinline) void add_product(const float * x, float * y) const {
        for (int r = 0; r < rows; ++r) {
            const float * row = data + (size_t) r * cols;
            __m256 a = _mm256_setzero_ps(), b = a, c = a, d = a;
            int j = 0;
            for (; j + 32 <= cols; j += 32) {
                a = _mm256_fmadd_ps(_mm256_loadu_ps(row + j),      _mm256_loadu_ps(x + j),      a);
                b = _mm256_fmadd_ps(_mm256_loadu_ps(row + j + 8),  _mm256_loadu_ps(x + j + 8),  b);
                c = _mm256_fmadd_ps(_mm256_loadu_ps(row + j + 16), _mm256_loadu_ps(x + j + 16), c);
                d = _mm256_fmadd_ps(_mm256_loadu_ps(row + j + 24), _mm256_loadu_ps(x + j + 24), d);
            }
            const __m256 v = _mm256_add_ps(_mm256_add_ps(a, b), _mm256_add_ps(c, d));
            __m128 s = _mm_add_ps(_mm256_castps256_ps128(v), _mm256_extractf128_ps(v, 1));
            s = _mm_add_ps(s, _mm_movehl_ps(s, s));
            float sum = _mm_cvtss_f32(_mm_add_ss(s, _mm_shuffle_ps(s, s, 1)));
            for (; j < cols; ++j) {
                sum += row[j] * x[j];
            }
            y[r] += sum;
        }
    }
#endif
};

// The weights, shared by all states of a model.
struct hushpen_decoder_model {
    struct layer {
        hushpen_matrix ih, hh;
        const float * bias = nullptr;
    };
    // Where a layer keeps its cell gate: [input, forget, output, cell] or, with 2,
    // [input, forget, cell, output].
    int cell_gate = 3;
    hushpen_matrix embed;
    std::vector<layer> layers;
    hushpen_matrix pred, net;
    const float * pred_bias = nullptr;
    const float * net_bias = nullptr;
};

// The predictor's memory for one recording.
struct hushpen_decoder_state {
    std::vector<float> h, c, pred, x, gates;

    void init(const hushpen_decoder_model & m) {
        const int n = m.pred.rows;
        h.assign(n * m.layers.size(), 0.0f);
        c.assign(h.size(), 0.0f);
        pred.assign(n, 0.0f);
        x.resize(n);
        gates.resize(4 * n);
    }

    void reset() {
        std::fill(h.begin(), h.end(), 0.0f);
        std::fill(c.begin(), c.end(), 0.0f);
    }

    // Advances the predictor on a token. A negative one is the zero input before the first token.
    void predict(const hushpen_decoder_model & m, int token) {
        const int n = pred.size();
        const float * in = token < 0 ? nullptr : m.embed.data + (size_t) token * m.embed.cols;
        for (size_t il = 0; il < m.layers.size(); ++il) {
            const auto & layer = m.layers[il];
            float * hl = h.data() + il * n;
            float * cl = c.data() + il * n;
            std::copy_n(layer.bias, 4 * n, gates.begin());
            if (in) {
                layer.ih.add_product(in, gates.data());
            }
            layer.hh.add_product(hl, gates.data());

            // All but the cell gate take a sigmoid, which is (tanh(x / 2) + 1) / 2.
            float * g = gates.data();
            float * cell = g + m.cell_gate * n;
            float * output = g + (5 - m.cell_gate) * n;
            for (int i = 0; i < 2 * n; ++i) {
                g[i] *= 0.5f;
            }
            for (int i = 0; i < n; ++i) {
                output[i] *= 0.5f;
            }
            hushpen_tanh(g, g, 4 * n);
            for (int i = 0; i < n; ++i) {
                cl[i] = 0.5f * ((g[n + i] + 1.0f) * cl[i] + (g[i] + 1.0f) * cell[i]);
            }
            hushpen_tanh(hl, cl, n);
            for (int i = 0; i < n; ++i) {
                hl[i] *= 0.5f * (output[i] + 1.0f);
            }
            in = hl;
        }
        std::copy_n(m.pred_bias, n, pred.begin());
        m.pred.add_product(in, pred.data());
    }

    // The scores of an encoder frame, already projected to the joint, after the last prediction.
    void joint(const hushpen_decoder_model & m, const float * frame, std::vector<float> & out) {
        for (size_t i = 0; i < pred.size(); ++i) {
            x[i] = std::max(0.0f, frame[i] + pred[i]);
        }
        out.assign(m.net_bias, m.net_bias + m.net.rows);
        m.net.add_product(x.data(), out.data());
    }
};
#endif
