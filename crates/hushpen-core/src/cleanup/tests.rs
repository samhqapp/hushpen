use super::{Options, clean};

fn on(raw: &str) -> String {
    clean(raw, &Options::default())
}

fn without_spoken_punctuation(raw: &str) -> String {
    clean(
        raw,
        &Options {
            spoken_punctuation: false,
        },
    )
}

#[test]
fn fillers_go_but_like_stays_when_it_carries_meaning() {
    assert_eq!(on("um I think uh we should go"), "I think we should go.");
    assert_eq!(on("er, you know, it works"), "It works.");
    assert_eq!(on("I like apples"), "I like apples.");
    assert_eq!(on("it was, like, huge"), "It was huge.");
}

#[test]
fn a_you_know_that_asks_stays_so_a_statement_keeps_its_meaning() {
    assert_eq!(on("it is fast, you know?"), "It is fast, you know?");
    assert_eq!(on("it is fast, you know. ok"), "It is fast. Ok.");
    assert_eq!(on("it is fast, like?"), "It is fast, like?");
}

#[test]
fn a_trailing_accent_is_neither_a_pause_nor_a_duplicate() {
    assert_eq!(on("cafe cafe\u{301}"), "Cafe cafe\u{301}.");
    assert_eq!(on("um\u{301}"), "Um\u{301}.");
    assert_eq!(on("café cafe\u{301}"), "Café.");
    assert_eq!(on("hello ❤\u{fe0f}"), "Hello ❤\u{fe0f}");
    assert_eq!(on("“um,” hello"), "Hello.");
}

#[test]
fn mixed_case_and_symbol_suffixes_survive_cleanup() {
    assert_eq!(
        on("iPhone supports C C++ C# today"),
        "iPhone supports C C++ C# today."
    );
}

#[test]
fn repeated_words_collapse_except_allowed_doubles() {
    assert_eq!(on("the the cat sat"), "The cat sat.");
    assert_eq!(
        on("I think that that is fine"),
        "I think that that is fine."
    );
    assert_eq!(on("she had had enough"), "She had had enough.");
}

#[test]
fn a_number_said_digit_by_digit_keeps_every_digit() {
    assert_eq!(on("call nine one one"), "Call nine one one.");
    assert_eq!(on("room two oh oh seven"), "Room two oh oh seven.");
}

#[test]
fn spoken_punctuation_becomes_punctuation() {
    assert_eq!(on("hello comma world period"), "Hello, world.");
    assert_eq!(on("is it ready question mark"), "Is it ready?");
    assert_eq!(on("first new line second"), "First\nSecond");
    assert_eq!(on("first new paragraph second"), "First\n\nSecond");
}

#[test]
fn the_spoken_punctuation_setting_keeps_the_words() {
    assert_eq!(
        without_spoken_punctuation("hello comma world"),
        "Hello comma world."
    );
}

#[test]
fn scratch_that_and_the_narrow_self_correction() {
    assert_eq!(
        on("Send it today. Scratch that. Send it tomorrow."),
        "Send it tomorrow."
    );
    assert_eq!(on("Scratch that. Hello."), "Hello.");
    assert_eq!(on("meet at 3, no wait, 4"), "Meet at 4.");
    assert_eq!(on("I could not wait for it"), "I could not wait for it.");
    assert_eq!(on("no wait time is needed"), "No wait time is needed.");
}

#[test]
fn capitalization_spacing_and_empty_input() {
    assert_eq!(on("  hello   world . next"), "Hello world. Next.");
    assert_eq!(on("hello , world"), "Hello, world.");
    assert_eq!(on(""), "");
    assert_eq!(on("um uh er"), "");
    assert_eq!(on(" , . "), "");
}

#[test]
fn the_pass_is_stable_on_its_own_output() {
    for raw in [
        "um so the the report is due on friday comma no wait comma monday period",
        "Send it today. Scratch that. Send it tomorrow.",
    ] {
        let once = on(raw);
        assert_eq!(on(&once), once, "second pass changed {once:?}");
    }
}

#[test]
fn odd_input_never_panics() {
    for raw in [
        "\u{0}",
        "…",
        "....",
        ",,,",
        "?!",
        "comma",
        "new line",
        "scratch that",
        "no wait",
        ", no wait,",
        "a, no wait, b c d e",
        "🙂 🙂",
        "um, um, um,",
        "\"",
        "I",
        "ß",
    ] {
        let _ = on(raw);
        let _ = without_spoken_punctuation(raw);
    }
}

#[test]
fn a_microphone_test_keeps_the_word_mic() {
    for (heard, want) in [
        ("Mike testing one two three", "Mic testing one two three."),
        (
            "Hello, Mike Testing 321, 123321.",
            "Hello, mic Testing 321, 123321.",
        ),
        (
            "Hello, this is testing Mike Mike.",
            "Hello, this is testing mic.",
        ),
        ("Hello, like testing 321.", "Hello, mic testing 321."),
        ("My testing one two three", "Mic testing one two three."),
        ("mic testing one two three", "Mic testing one two three."),
    ] {
        assert_eq!(on(heard), want);
    }
}

#[test]
fn a_person_named_mike_keeps_the_name() {
    for text in [
        "I saw Mike testing the new build.",
        "Hello Mike, just testing.",
        "Hello, this is Mike testing one two three.",
        "Hello, Mike.",
        "Mike tests one build a day.",
        "My testing is done.",
        "I like testing.",
    ] {
        assert_eq!(on(text), text);
    }
}

#[test]
fn a_name_after_the_same_word_and_a_kind_of_period_stay() {
    assert_eq!(on("will Will be there"), "Will Will be there.");
    assert_eq!(on("I hope Hope gets the job"), "I hope Hope gets the job.");
    assert_eq!(on("did Mark mark the papers"), "Did Mark mark the papers.");
    assert_eq!(on("Will will be there"), "Will will be there.");
    assert_eq!(on("I use the The sixteen"), "I use the sixteen.");
    assert_eq!(
        on("grace period ends on Monday"),
        "Grace period ends on Monday."
    );
    assert_eq!(on("we have time period"), "We have time.");
}

#[test]
fn a_name_spoken_after_something_stays_and_a_stutter_goes() {
    for (heard, want) in [
        (
            "uh Will will send the NASA paperwork",
            "Will will send the NASA paperwork.",
        ),
        ("Um, May may join us.", "May may join us."),
        (
            "Done. Uh Mark mark the papers",
            "Done. Mark mark the papers.",
        ),
        ("Hey, Mark mark the papers", "Hey, Mark mark the papers."),
        ("Mark mark the papers", "Mark mark the papers."),
        ("Done. May may join us.", "Done. May may join us."),
        // Before "I" or "you" it is a question that began twice, not a name.
        ("Will will you stay?", "Will you stay?"),
        ("May may I leave?", "May I leave?"),
        ("I will will do it", "I will do it."),
        ("uh will will do it", "Will do it."),
        ("the the report", "The report."),
        ("The the report", "The report."),
        ("uh The the report", "The report."),
        ("I said Stop stop", "I said Stop."),
    ] {
        assert_eq!(on(heard), want);
    }
}

#[test]
fn a_name_kept_in_one_place_does_not_keep_a_stutter_in_another() {
    assert_eq!(
        on("Will will you stay? I think Will will come."),
        "Will you stay? I think Will will come."
    );
    assert_eq!(
        on("I think Will will come new line Will will you stay?"),
        "I think Will will come\nWill you stay?"
    );
}

#[test]
fn a_name_or_number_taken_back_without_a_pause_is_replaced() {
    assert_eq!(
        on("we leave on Monday no wait Tuesday"),
        "We leave on Tuesday."
    );
    assert_eq!(
        on("send it to Priya I mean Pooja today"),
        "Send it to Pooja today."
    );
    assert_eq!(on("it costs 40 no wait 45 dollars"), "It costs 45 dollars.");
    for text in [
        "I love Paris I mean it.",
        "Priya I mean Pooja.",
        "I told Priya no wait for the bus.",
        "You know Priya I mean I like her.",
    ] {
        assert_eq!(on(text), text);
    }
}
