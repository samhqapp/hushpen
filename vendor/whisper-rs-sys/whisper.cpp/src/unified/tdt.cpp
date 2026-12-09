#include "tdt.hpp"
#include "decode_common.hpp"
#include <cassert>

namespace pk {

int tdt_decode_range(const PredictionNet& pred, const Joint& joint,
                     const std::vector<float>& enc_proj, int t, int to,
                     const std::vector<int32_t>& durations, RnntDecodeState& st,
                     int blank_id, int max_symbols, std::vector<TokenInfo>* tokens) {
    const int num_dur = (int)durations.size();
    const int token_count = joint.V_plus() - num_dur;   // vocab + 1 (incl. blank)
    assert(num_dur > 0 && num_dur == joint.num_durations());
    const int H = joint.joint_hidden();

    std::vector<float> g, logits;
    PredState out_state;
    // g depends only on the committed (last token, LSTM state), which change only on an emit.
    bool g_valid = false;

    while (t < to) {
        int symbols_added = 0;
        int skip = 0;
        bool blank_dur0 = false;
        bool need_loop = true;
        while (need_loop && symbols_added < max_symbols) {
            if (!g_valid) {
                const bool is_sos = !st.have_token;
                pred.step(st.have_token ? st.last_token : blank_id, is_sos, st.state, g, out_state);
                g_valid = true;
            }
            joint.step_logits(enc_proj.data() + (size_t)t * H, g.data(), (int)g.size(), logits);
            const int k = decode_argmax(logits.data(), token_count);
            skip = durations[decode_argmax(logits.data() + token_count, num_dur)];
            if (k != blank_id) {
                st.hyp.push_back((int32_t)k);
                if (tokens)
                    tokens->push_back(TokenInfo{(int32_t)k, (int32_t)t,
                                                decode_max_prob_conf(logits.data(), token_count, k),
                                                (int32_t)skip});
                st.last_token = (int32_t)k;
                st.state = out_state;
                st.have_token = true;
                g_valid = false;
            }
            symbols_added += 1;
            t += skip;
            need_loop = skip == 0;
            // A blank with duration 0 would repeat this exact call until max_symbols.
            if (k == blank_id && skip == 0) {
                t += 1;
                blank_dur0 = true;
                break;
            }
        }
        if (!blank_dur0 && symbols_added == max_symbols) t += 1;
    }
    return t;
}

} // namespace pk
