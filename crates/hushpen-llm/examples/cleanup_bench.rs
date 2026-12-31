//! Scores one cleanup model on a word set, the way the app cleans a dictation: the rules, the
//! model, the output guard. Prints one JSON line for each item, then the times.
//!
//! `cargo run --release -p hushpen-llm --example cleanup_bench -- <model> <set.json> [runs] [styling]`
//!
//! The set is `{"cleanup": [{"id", "text", ...}]}`, such as `tests/fixtures/names_eval.json`.

use hushpen_core::cancel::CancelFlag;
use hushpen_core::cleanup::{Options, clean, guard};
use hushpen_core::idle::IdleAction;
use hushpen_core::llm_prompt::{
    Profile, PromptFamily, Styling, Target, Tuned, clean_output, cleanup_prompt, finish_cleanup,
};
use hushpen_llm::backend::{Backend, JobKind, JobSpec, LoadSpec, SessionEnd};
use hushpen_llm::kirinki::{self, Editor};
use hushpen_llm::llama::LlamaRuntime;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

const THREADS: usize = 4;

/// Cleans every item `runs` times with `model`, which gets the rule text.
fn score(items: &[Value], runs: usize, model: &mut dyn FnMut(&str) -> String) {
    let mut times = Vec::new();
    for run in 0..runs {
        for item in items {
            let raw = item["text"].as_str().expect("an item has a text");
            let rule = clean(raw, &Options::default());
            let start = Instant::now();
            let answer = model(&rule);
            times.push(start.elapsed().as_secs_f64() * 1e3);
            let checked = guard::check_keeping(&rule, &answer, &[]);
            let rejected = checked.as_ref().err().map(|why| why.key());
            println!(
                "{}",
                json!({"id": item["id"], "run": run, "rule": rule, "model": answer,
                    "rejected": rejected, "final": checked.unwrap_or(rule)})
            );
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{}",
        json!({"median_ms": times[times.len() / 2], "p95_ms": times[times.len() * 95 / 100]})
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(args.next().expect("a model file"));
    let set = std::fs::read_to_string(args.next().expect("a word set")).expect("the word set");
    let runs = args.next().map_or(1, |n| n.parse().expect("a run count"));
    let set: Value = serde_json::from_str(&set).expect("JSON");
    let items = set["cleanup"].as_array().expect("cleanup items");
    let mut tuned = Tuned::built_in(Profile::General);
    if let Some(styling) = args.next() {
        tuned.controls.styling = Styling::parse(&styling).expect("a styling");
    }
    let cancel = CancelFlag::new();
    if kirinki::is_model(&path) {
        let editor = Editor::load(&path, THREADS).expect("the model loads");
        return score(items, runs, &mut |rule| {
            editor.edit(rule, &cancel).expect("an edit").text
        });
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let family = PromptFamily::from_model_name(&name).expect("a known model family");
    let system = cleanup_prompt(Target::Local(family), &tuned, &[]).job_system();
    let runtime = LlamaRuntime::init().expect("the runtime starts");
    let spec = LoadSpec {
        path,
        family,
        gpu: true,
        threads: THREADS,
        idle: None,
        idle_action: IdleAction::Unload,
    };
    runtime
        .with_session(&spec, &mut |session, _| {
            score(items, runs, &mut |rule| {
                let job = JobSpec {
                    kind: JobKind::Cleanup,
                    system: system.clone(),
                    user: rule.to_owned(),
                    max_tokens: 256,
                };
                let answer = session.run(&job, &cancel).expect("a cleanup").text;
                finish_cleanup(&system, rule, clean_output(&answer))
            });
            SessionEnd::Quit
        })
        .expect("the model loads");
}
