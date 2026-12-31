#pragma once
// The transducer predictor and joint of Parakeet as plain CPU code, for a model whose encoder runs
// on Metal. A step is a few small matrix products: as a graph on the GPU most of its time is the
// round trip, and it takes the GPU away from the encoder of the next span.
//
// Keep the weights at full precision. With 8-bit rows the decoder skipped a whole clause of a
// 30 minute recording that it finds with F32.

#if defined(__APPLE__)
#define HUSHPEN_CPU_DECODER 1

#include <Accelerate/Accelerate.h>

#include <algorithm>
#include <vector>

// Views of F32 tensors in host memory, which the model owns.
struct hushpen_matrix {
    const float * data = nullptr;
    int rows = 0;
    int cols = 0;

    // y += this * x
    void add_product(const float * x, float * y) const {
        // Deprecated, but its replacement needs macOS 13.3 and Hushpen runs on 13.0.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        cblas_sgemv(CblasRowMajor, CblasNoTrans, rows, cols, 1.0f, data, cols, x, 1, 1.0f, y, 1);
#pragma clang diagnostic pop
    }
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
            const int n_gates = 4 * n;
            vvtanhf(g, g, &n_gates);
            for (int i = 0; i < n; ++i) {
                cl[i] = 0.5f * ((g[n + i] + 1.0f) * cl[i] + (g[i] + 1.0f) * cell[i]);
            }
            vvtanhf(hl, cl, &n);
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
