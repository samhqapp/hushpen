// Hushpen: CrispASR builds against its own ggml fork. These stand-ins map the three fork-only
// names it uses onto the ggml that ships with Hushpen's whisper.cpp.
#pragma once

#include "ggml.h"

// The fork's per-node F32 accumulation switch. Upstream has it per op.
static inline bool ggml_prec_set_acc(struct ggml_tensor* t, enum ggml_prec prec) {
    if (t->op == GGML_OP_MUL_MAT) {
        ggml_mul_mat_set_prec(t, prec);
        return true;
    }
    if (t->op == GGML_OP_FLASH_ATTN_EXT) {
        ggml_flash_attn_ext_set_prec(t, prec);
        return true;
    }
    return false;
}

// First half * sigmoid(second half), as the fork's fused op computes it.
static inline struct ggml_tensor* ggml_siglu_swapped(struct ggml_context* g, struct ggml_tensor* h) {
    const int64_t d = h->ne[0] / 2;
    struct ggml_tensor* gate = ggml_view_2d(g, h, d, h->ne[1], h->nb[1], (size_t)d * ggml_element_size(h));
    return ggml_mul(g, ggml_view_2d(g, h, d, h->ne[1], h->nb[1], 0), ggml_sigmoid(g, gate));
}

// Weight-usage hints that steer the fork's CPU repacking. Zero turns repacking off.
#ifndef GGML_TENSOR_FLAG_WEIGHT_MATMUL_ONLY
#define GGML_TENSOR_FLAG_WEIGHT_MATMUL_ONLY 0
#define GGML_TENSOR_FLAG_WEIGHT_GENERAL 0
#endif
