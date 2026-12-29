#pragma once
#include "ggml-cpu.h"
#include "hushpen-pace.h"

// The CPU backend outlives the Rust cancellation flag borrowed for this graph.
static bool hushpen_compute(ggml_backend_sched_t sched, ggml_cgraph * graph,
                            ggml_abort_callback abort, void * data) {
    ggml_backend_t cpu = nullptr;
    for (int i = 0; abort && i < ggml_backend_sched_get_n_backends(sched); ++i) {
        auto backend = ggml_backend_sched_get_backend(sched, i);
        if (ggml_backend_is_cpu(backend)) {
            cpu = backend;
            ggml_backend_cpu_set_abort_callback(cpu, abort, data);
            break;
        }
    }
    hushpen_pace();
    const auto status = ggml_backend_sched_graph_compute(sched, graph);
    if (cpu) {
        ggml_backend_cpu_set_abort_callback(cpu, nullptr, nullptr);
    }
    return status == GGML_STATUS_SUCCESS;
}
