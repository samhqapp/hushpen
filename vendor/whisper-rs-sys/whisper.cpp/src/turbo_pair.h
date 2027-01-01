// Two independently timed recording windows. Only single-token steps can pair.
#include <condition_variable>
#include <chrono>
#include <mutex>
#include <mach/mach.h>
#include <sys/sysctl.h>

#define HUSHPEN_TURBO_PAIR
static thread_local bool turbo_pair_enabled = false;

extern "C" void hushpen_turbo_pair(bool enabled) {
    turbo_pair_enabled = enabled;
}

extern "C" bool hushpen_turbo_headroom() {
    uint64_t bytes = 0;
    size_t size = sizeof(bytes);
    if (sysctlbyname("hw.memsize", &bytes, &size, nullptr, 0) != 0 || bytes < (24ULL << 30)) return false;
    vm_statistics64_data_t vm = {};
    mach_msg_type_number_t count = HOST_VM_INFO64_COUNT;
    mach_port_t host = mach_host_self();
    auto status = host_statistics64(host, HOST_VM_INFO64, (host_info64_t)&vm, &count);
    mach_port_deallocate(mach_task_self(), host);
    return status == KERN_SUCCESS &&
        (uint64_t(vm.free_count) + vm.inactive_count) * vm_page_size >= (4ULL << 30);
}

struct token_step {
    whisper_context & context;
    whisper_state & state;
    const whisper_batch & batch;
    ggml_cgraph * graph;
    void * job;
    int result = 0;
};

static bool pair_compute(token_step & a, token_step & b, int vocab, int threads,
                         ggml_abort_callback stop, void * data) {
    const int count = ggml_graph_n_nodes(a.graph);
    if (count != ggml_graph_n_nodes(b.graph) || count > WHISPER_MAX_NODES / 6) return false;
    auto * ctx = ggml_init({ggml_tensor_overhead()*WHISPER_MAX_NODES + ggml_graph_overhead(), nullptr, true});
    if (!ctx) return false;
    auto * graph = ggml_new_graph_custom(ctx, WHISPER_MAX_NODES, false);
    for (int i = 0; i < count; ++i) {
        auto * x = ggml_graph_node(a.graph, i);
        auto * y = ggml_graph_node(b.graph, i);
        if (x->op == GGML_OP_MUL_MAT && y->op == GGML_OP_MUL_MAT &&
            x->src[0] == y->src[0] && x->src[0]->data && ggml_is_matrix(x->src[0]) &&
            ggml_is_vector(x->src[1]) && ggml_is_vector(y->src[1]) &&
            ggml_are_same_shape(x->src[1], y->src[1]) && x->src[1]->type == y->src[1]->type) {
            auto * input = ggml_concat(ctx, x->src[1], y->src[1], 1);
            auto * result = ggml_mul_mat(ctx, x->src[0], input);
            for (auto * out : {x,y}) {
                out->op = GGML_OP_DUP;
                out->src[0] = ggml_view_2d(ctx, result, result->ne[0], 1, result->nb[1],
                                            out == x ? 0 : result->nb[1]);
                out->src[1] = nullptr;
            }
        }
        // Keep both cache writes ahead of attention in each decoder layer.
        ggml_build_forward_expand(graph, x);
        ggml_build_forward_expand(graph, y);
    }
    auto * sched = a.state.sched_decode.sched;
    ggml_set_output(ggml_graph_node(a.graph,-1));
    ggml_set_output(ggml_graph_node(b.graph,-1));
    bool ok = ggml_backend_sched_alloc_graph(sched, graph);
    if (ok) {
        for (auto * r : {&a, &b}) {
            ggml_backend_tensor_set(ggml_graph_get_tensor(r->graph,"embd"), r->batch.token, 0, 4);
            ggml_backend_tensor_set(ggml_graph_get_tensor(r->graph,"position"), r->batch.pos, 0, 4);
            auto & cache = r->state.kv_self;
            auto & mask = r->state.inp_mask;
            mask.assign(cache.n, 0);
            for (int i=0; i<cache.n; ++i)
                if (!cache.cells[i].has_seq_id(r->batch.seq_id[0][0]) || cache.cells[i].pos > r->batch.pos[0])
                    mask[i] = -INFINITY;
            ggml_backend_tensor_set(ggml_graph_get_tensor(r->graph,"KQ_mask"),mask.data(),0,mask.size()*4);
        }
        ok = ggml_graph_compute_helper(sched, graph, threads, false, stop, data);
        if (ok) for (auto * r : {&a,&b}) {
            r->state.logits.resize(vocab);
            ggml_backend_tensor_get(ggml_graph_node(r->graph,-1),r->state.logits.data(),0,vocab*sizeof(float));
        }
    }
    ggml_backend_sched_reset(sched);
    ggml_free(ctx);
    return ok;
}

static int pair_step(token_step & current, int vocab, int threads, ggml_abort_callback stop, void * data) {
    static std::mutex lock;
    static std::condition_variable signal;
    static token_step * pending = nullptr;
    std::unique_lock<std::mutex> guard(lock);
    if (pending) {
        auto & peer = *pending;
        // A separate engine or cancellation flag must never share the graph.
        if (&peer.context != &current.context || peer.job != current.job ||
            ggml_graph_n_nodes(peer.graph) != ggml_graph_n_nodes(current.graph) ||
            ggml_graph_n_nodes(peer.graph) > WHISPER_MAX_NODES / 6) return 0;
        pending = nullptr;
        peer.result = pair_compute(peer,current,vocab,threads,stop,data) ? 1 : -1;
        signal.notify_one();
        return peer.result;
    }
    pending = &current;
    if (!signal.wait_for(guard,std::chrono::microseconds(800),[&]{return current.result != 0;}))
        pending = nullptr;
    return current.result;
}
