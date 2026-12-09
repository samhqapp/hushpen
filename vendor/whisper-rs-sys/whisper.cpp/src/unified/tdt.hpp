#pragma once
#include "rnnt.hpp"
#include <vector>
#include <cstdint>

namespace pk {

// TDT (Token-and-Duration Transducer) greedy decoding over encoder frames [t, to).
// Hushpen port of mudler/parakeet.cpp tdt_greedy (2eac2e77, MIT), which ports NeMo
// GreedyTDTInfer._greedy_decode. The joint output is vocab+1 token logits followed by
// one logit per duration; each step advances t by durations[argmax(duration logits)].
//
// enc_proj: Joint::precompute_enc_proj over all frames, row-major [T, joint_hidden].
// st:       carried decoder state (the RNNT struct: LSTM state, last token, hyp), so a
//           window can resume from the state its neighbor saved.
// tokens:   appended with absolute frames, span = the token's duration.
// Returns the frame where decoding stopped; a duration can carry it past `to`.
int tdt_decode_range(const PredictionNet& pred, const Joint& joint,
                     const std::vector<float>& enc_proj, int t, int to,
                     const std::vector<int32_t>& durations, RnntDecodeState& st,
                     int blank_id, int max_symbols, std::vector<TokenInfo>* tokens);

} // namespace pk
