//! Without OpenMP or an attached pool, ggml starts and joins workers for every graph.
//! The Android library wraps the calls made by llama-cpp-2 (see build.rs).

use llama_cpp_sys_2 as sys;
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    // LlamaContext is not Send. Construction, decoding and drop all run on the
    // model thread. Keep separate pools even if it loads a second context.
    static POOLS: RefCell<HashMap<*mut sys::llama_context, sys::ggml_threadpool_t>> =
        RefCell::new(HashMap::new());
}

fn pool_params(prompt: i32, reply: i32) -> Option<sys::ggml_threadpool_params> {
    let threads = prompt.max(reply);
    // SAFETY: the counts come from a live context. One thread needs no workers.
    (threads > 1).then(|| unsafe { sys::ggml_threadpool_params_default(threads) })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __wrap_llama_new_context_with_model(
    model: *mut sys::llama_model,
    params: sys::llama_context_params,
) -> *mut sys::llama_context {
    // SAFETY: the wrapped function forwards these arguments to llama_init_from_model.
    // Query the effective thread counts only after successful initialization.
    unsafe {
        let ctx = sys::llama_init_from_model(model, params);
        if !ctx.is_null()
            && let Some(mut settings) =
                pool_params(sys::llama_n_threads_batch(ctx), sys::llama_n_threads(ctx))
        {
            let pool = sys::ggml_threadpool_new(&mut settings);
            if !pool.is_null() {
                sys::llama_attach_threadpool(ctx, pool, pool);
                POOLS.with_borrow_mut(|pools| pools.insert(ctx, pool));
            }
        }
        ctx
    }
}

unsafe extern "C" {
    #[cfg_attr(test, link_name = "llama_free")]
    fn __real_llama_free(ctx: *mut sys::llama_context);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __wrap_llama_free(ctx: *mut sys::llama_context) {
    let pool = POOLS.with_borrow_mut(|pools| pools.remove(&ctx));
    // SAFETY: llama_free finishes any outstanding work. Only then may we join
    // and free the workers borrowed by its CPU backend.
    unsafe {
        __real_llama_free(ctx);
        if let Some(pool) = pool {
            sys::ggml_threadpool_free(pool);
        }
    }
}

#[test]
fn one_pool_covers_both_prompt_and_reply() {
    assert!(pool_params(1, 1).is_none());
    for (prompt, reply) in [(3, 2), (2, 3), (3, 3)] {
        assert_eq!(pool_params(prompt, reply).unwrap().n_threads, 3);
    }
}
