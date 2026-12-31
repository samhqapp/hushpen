//! Count missed English and wrongly accepted other languages on the same inputs.
use hushpen_core::language::reads_as_english;

fn main() {
    let final_score = std::env::args().any(|arg| arg == "--final");
    let prompts: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/prompt-eval.json")).unwrap();
    let mut inputs: Vec<_> = ["cleanup", "transform"]
        .into_iter()
        .flat_map(|kind| prompts[kind].as_array().unwrap())
        .filter(|item| item["kind"] != "hinglish")
        .map(|item| item["text"].as_str().unwrap())
        .collect();
    assert_eq!(inputs.len(), 42);
    inputs.extend([
        "what time is the uh standup tomorrow",
        "so basically the embeddings are uh precomputed and we don't recompute them",
        "Fix the login bug.",
    ]);
    let missed: Vec<_> = inputs
        .iter()
        .filter(|text| !reads_as_english(text))
        .collect();
    println!(
        "prompt and login errors={}/{} {missed:?}",
        missed.len(),
        inputs.len()
    );
    let mut sets = include_str!("language_samples.txt").split("\n\n");
    for split in ["development", "held out"] {
        if split == "held out" && !final_score {
            break;
        }
        for english in [true, false] {
            let lines = sets.next().unwrap().lines();
            let total = lines.clone().count();
            let errors = lines
                .filter(|text| {
                    let wrong = reads_as_english(text) != english;
                    if wrong && !final_score {
                        println!("{text}");
                    }
                    wrong
                })
                .count();
            println!("{split} english={english} errors={errors}/{total}");
        }
    }
}
