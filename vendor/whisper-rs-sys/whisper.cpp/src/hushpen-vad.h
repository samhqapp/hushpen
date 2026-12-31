#pragma once
// The Silero v5 speech detector as plain loops. Its graph has about 60 tiny nodes for each 32 ms of
// audio, so with ggml most of the time went into running the graph. The loops give the same
// probabilities up to float rounding.

#include "ggml.h"
#include "ggml-backend.h"

#include <algorithm>
#include <cmath>
#include <vector>

class hushpen_vad {
public:
    // Weights in the layout of whisper_vad_model: conv [kernel, in, out], linear [in, out].
    void set_basis(const ggml_tensor * t) { basis = read(t, true); }
    void set_conv(int i, const ggml_tensor * w, const ggml_tensor * b) {
        conv[i].in = w->ne[1];
        conv[i].out = w->ne[2];
        conv[i].bias = read(b, false);
        const std::vector<float> src = read(w, false);
        auto & dst = conv[i].weight;
        dst.resize(src.size());
        for (int o = 0; o < conv[i].out; ++o) {
            for (int c = 0; c < conv[i].in; ++c) {
                for (int k = 0; k < KERNEL; ++k) {
                    dst[(size_t) (k * conv[i].in + c) * conv[i].out + o] = src[(size_t) (o * conv[i].in + c) * KERNEL + k];
                }
            }
        }
    }
    void set_lstm(const ggml_tensor * ih, const ggml_tensor * ih_b, const ggml_tensor * hh, const ggml_tensor * hh_b) {
        input = read(ih, true);
        hidden = read(hh, true);
        gate_bias = read(ih_b, false);
        const std::vector<float> more = read(hh_b, false);
        for (size_t i = 0; i < gate_bias.size(); ++i) {
            gate_bias[i] += more[i];
        }
    }
    void set_final(const ggml_tensor * w, const ggml_tensor * b) {
        final_weight = read(w, false);
        final_bias = read(b, false)[0];
    }

    // The shapes of the one model this code knows.
    static bool supports(const ggml_tensor * basis, const ggml_tensor * ih, int n_window) {
        return n_window == WINDOW && basis->ne[0] == FFT && ggml_nelements(basis) == FFT * 2 * BINS
            && ih->ne[0] == HIDDEN && ih->ne[1] == 4 * HIDDEN;
    }

    void reset() {
        std::fill_n(h, HIDDEN, 0.0f);
        std::fill_n(c, HIDDEN, 0.0f);
    }

    // The speech probability of the next WINDOW samples.
    float next(const float * samples) {
        // The end of the window is mirrored on both sides, as ggml_pad_reflect_1d does.
        float padded[WINDOW + 2 * PAD];
        std::copy_n(samples, WINDOW, padded + PAD);
        for (int i = 0; i < PAD; ++i) {
            padded[i] = samples[PAD - i];
            padded[PAD + WINDOW + i] = samples[WINDOW - 2 - i];
        }
        float a[FRAMES * MAX_CHANNELS], b[FRAMES * MAX_CHANNELS];
        for (int t = 0; t < FRAMES; ++t) {
            float parts[2 * BINS] = {};
            add_product(basis.data(), padded + t * HOP, FFT, parts, 2 * BINS);
            for (int i = 0; i < BINS; ++i) {
                a[t * BINS + i] = std::sqrt(parts[i] * parts[i] + parts[BINS + i] * parts[BINS + i]);
            }
        }
        int frames = FRAMES;
        frames = run_conv(conv[0], a, frames, 1, b);
        frames = run_conv(conv[1], b, frames, 2, a);
        frames = run_conv(conv[2], a, frames, 2, b);
        run_conv(conv[3], b, frames, 1, a);

        float gates[4 * HIDDEN];
        std::copy_n(gate_bias.data(), 4 * HIDDEN, gates);
        add_product(input.data(), a, HIDDEN, gates, 4 * HIDDEN);
        add_product(hidden.data(), h, HIDDEN, gates, 4 * HIDDEN);
        float sum = final_bias;
        for (int i = 0; i < HIDDEN; ++i) {
            const float in = sigmoid(gates[i]);
            const float keep = sigmoid(gates[HIDDEN + i]);
            const float out = sigmoid(gates[3 * HIDDEN + i]);
            c[i] = keep * c[i] + in * std::tanh(gates[2 * HIDDEN + i]);
            h[i] = out * std::tanh(c[i]);
            sum += final_weight[i] * std::max(0.0f, h[i]);
        }
        return sigmoid(sum);
    }

private:
    static constexpr int WINDOW = 512, PAD = 64, FFT = 256, HOP = 128, BINS = 129;
    static constexpr int FRAMES = 4, KERNEL = 3, HIDDEN = 128, MAX_CHANNELS = 129;

    struct layer {
        int in = 0, out = 0;
        std::vector<float> weight; // [kernel * in][out]
        std::vector<float> bias;
    };

    std::vector<float> basis, input, hidden, gate_bias, final_weight;
    layer conv[4];
    float final_bias = 0.0f;
    float h[HIDDEN] = {}, c[HIDDEN] = {};

    static float sigmoid(float x) { return 1.0f / (1.0f + std::exp(-x)); }

    // The values as F32. `by_input` turns [out][in] rows into [in][out], for add_product.
    static std::vector<float> read(const ggml_tensor * t, bool by_input) {
        const size_t n = ggml_nelements(t);
        std::vector<float> values(n);
        if (t->type == GGML_TYPE_F16) {
            std::vector<ggml_fp16_t> half(n);
            ggml_backend_tensor_get(t, half.data(), 0, ggml_nbytes(t));
            ggml_fp16_to_fp32_row(half.data(), values.data(), n);
        } else {
            ggml_backend_tensor_get(t, values.data(), 0, ggml_nbytes(t));
        }
        if (!by_input) {
            return values;
        }
        const size_t in = t->ne[0], out = n / in;
        std::vector<float> turned(n);
        for (size_t o = 0; o < out; ++o) {
            for (size_t i = 0; i < in; ++i) {
                turned[i * out + o] = values[o * in + i];
            }
        }
        return turned;
    }

    // y += x * w for w[n_in][n_out], four inputs at a time so the compiler can use wide registers.
    static void add_product(const float * w, const float * x, int n_in, float * y, int n_out) {
        int i = 0;
        for (; i + 4 <= n_in; i += 4, w += 4 * n_out) {
            const float x0 = x[i], x1 = x[i + 1], x2 = x[i + 2], x3 = x[i + 3];
            if (x0 == 0.0f && x1 == 0.0f && x2 == 0.0f && x3 == 0.0f) {
                continue;
            }
            const float * w1 = w + n_out, * w2 = w1 + n_out, * w3 = w2 + n_out;
            for (int o = 0; o < n_out; ++o) {
                y[o] += x0 * w[o] + x1 * w1[o] + x2 * w2[o] + x3 * w3[o];
            }
        }
        for (; i < n_in; ++i, w += n_out) {
            for (int o = 0; o < n_out; ++o) {
                y[o] += x[i] * w[o];
            }
        }
    }

    // A convolution over time with one frame of padding on each side, then ReLU. Returns its frames.
    static int run_conv(const layer & l, const float * in, int frames, int stride, float * out) {
        const int n = (frames - 1) / stride + 1;
        for (int t = 0; t < n; ++t) {
            float * y = out + t * l.out;
            std::copy(l.bias.begin(), l.bias.end(), y);
            for (int k = 0; k < KERNEL; ++k) {
                const int from = t * stride + k - 1;
                if (from >= 0 && from < frames) {
                    add_product(l.weight.data() + (size_t) k * l.in * l.out, in + from * l.in, l.in, y, l.out);
                }
            }
            for (int o = 0; o < l.out; ++o) {
                y[o] = std::max(0.0f, y[o]);
            }
        }
        return n;
    }
};
