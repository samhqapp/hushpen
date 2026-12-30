//! Kirinki with the real weights. Off by default: set `HUSHPEN_KIRINKI_MODEL` to the
//! `kirinki-edit-14m.safetensors` file and build with `--features heavy`.
#![cfg(feature = "heavy")]

use hushpen_llm::backend::CancelFlag;
use hushpen_llm::kirinki::Editor;
use std::path::PathBuf;

fn editor() -> Editor {
    let path =
        PathBuf::from(std::env::var_os("HUSHPEN_KIRINKI_MODEL").expect("HUSHPEN_KIRINKI_MODEL"));
    Editor::load(&path, 4).expect("load")
}

#[test]
fn the_real_model_cleans_dictation_and_only_uses_spoken_words() {
    let editor = editor();
    let edit = |text: &str| editor.edit(text, &CancelFlag::new()).expect("edit").text;
    // Exactly what the publisher's weights and edit rules give with their reference runtime.
    for (spoken, published) in [
        (
            "um so I think we should uh meet on tuesday no wait wednesday at like three pm to go \
             over the the budget you know",
            "so I think we should meet on wednesday at like three pm to go over the budget",
        ),
        (
            "what time is the uh standup tomorrow",
            "what time is the standup tomorrow",
        ),
        (
            "so basically the embeddings are uh precomputed and we don't recompute them",
            "so basically the embeddings are precomputed and we don't recompute them",
        ),
    ] {
        assert_eq!(edit(spoken), published);
    }
    // Here the reference drops the correction ("can you uh send the report to Dana by Friday").
    // The guard keeps it. The "uh" stays in both.
    assert_eq!(
        edit("Um, can you uh send the the report to Dana by Friday, no wait, Thursday?"),
        "can you uh send the report to Dana by Friday no wait, Thursday?"
    );
    // A clean sentence stays. A text far past one model input is cleaned to its end.
    let clean = "The meeting is on Wednesday at three.";
    assert_eq!(edit(clean), clean);
    let long = ["um the meeting is on Wednesday at three."; 60].join(" ");
    let edited = edit(&long);
    println!(
        "long: {} of {} words kept, {} um left, ends {:?}",
        edited.split_whitespace().count(),
        long.split_whitespace().count(),
        edited
            .split_whitespace()
            .filter(|word| word.eq_ignore_ascii_case("um"))
            .count(),
        &edited[edited.len().saturating_sub(60)..]
    );
    assert!(edited.split_whitespace().count() > 200, "{edited}");
}

#[test]
fn a_cancelled_edit_stops() {
    let cancel = CancelFlag::new();
    cancel.cancel();
    assert!(editor().edit("um so we meet", &cancel).is_err());
}
