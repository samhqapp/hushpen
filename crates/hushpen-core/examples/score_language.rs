//! Count missed English and wrongly accepted other languages on the same inputs.
use hushpen_core::language::reads_as_english;

fn main() {
    if let Some(label @ ("--English" | "--other")) = std::env::args().nth(1).as_deref() {
        let rows = std::io::read_to_string(std::io::stdin()).unwrap();
        compare("review", label == "--English", rows.lines(), false);
        return;
    }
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
    compare("prompt and login", true, inputs.into_iter(), final_score);
    let mut sets = include_str!("language_samples.txt")
        .split("\n\n")
        .chain(include_str!("language_extra.txt").split("\n\n"));
    for split in ["development", "held out", "extra"] {
        if split != "development" && !final_score {
            break;
        }
        for english in [true, false] {
            let lines = sets.next().unwrap().lines();
            if split == "extra" {
                assert_eq!(lines.clone().count(), 60);
            }
            compare(split, english, lines, final_score);
        }
    }
}

fn compare<'a>(split: &str, english: bool, lines: impl Iterator<Item = &'a str>, quiet: bool) {
    let (mut total, mut before, mut after, mut lost) = (0, 0, 0, 0);
    for line in lines {
        let text = line.replace("\\n", "\n");
        // Phone Auto with Kirinki Edit on master at d7cb254a (LocalCleanup::english_text).
        let old = !text.chars().any(|c| !c.is_ascii() && c.is_alphabetic());
        let new = reads_as_english(&text);
        total += 1;
        before += usize::from(old != english);
        after += usize::from(new != english);
        lost += usize::from(old == english && new != english);
        if !quiet && new != english {
            println!("{text}");
        }
    }
    println!(
        "{split} english={english} errors master={before}/{total} branch={after}/{total} regressions={lost}"
    );
}
