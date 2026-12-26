use super::*;

const LEVELS: [Sensitivity; 4] = [
    Sensitivity::Off,
    Sensitivity::Careful,
    Sensitivity::Balanced,
    Sensitivity::Eager,
];

fn at(text: &str, sensitivity: Sensitivity) -> Decision {
    classify(text, sensitivity.into())
}

fn is_note(text: &str, sensitivity: Sensitivity) -> bool {
    at(text, sensitivity).capture().is_some()
}

/// Commands that every level but Off keeps, with the kind and the words that are kept.
const CLEAR: &[(&str, Kind, &str)] = &[
    (
        "Note to self, the gate code changed.",
        Kind::Note,
        "The gate code changed.",
    ),
    (
        "Note to self: call the dentist",
        Kind::Note,
        "Call the dentist",
    ),
    ("note to self. buy stamps", Kind::Note, "Buy stamps"),
    (
        "Okay, note to self, the red cable is the spare.",
        Kind::Note,
        "The red cable is the spare.",
    ),
    (
        "Um, note to self, park on level two.",
        Kind::Note,
        "Park on level two.",
    ),
    (
        "Take a note: rent goes up in May.",
        Kind::Note,
        "Rent goes up in May.",
    ),
    (
        "Take a note. The Wi-Fi is slow upstairs.",
        Kind::Note,
        "The Wi-Fi is slow upstairs.",
    ),
    (
        "Please take a note, Ana prefers mornings.",
        Kind::Note,
        "Ana prefers mornings.",
    ),
    (
        "Make a note: the invoice is wrong.",
        Kind::Note,
        "The invoice is wrong.",
    ),
    (
        "New note: ideas for the garden.",
        Kind::Note,
        "Ideas for the garden.",
    ),
    (
        "New note. Ideas for the garden.",
        Kind::Note,
        "Ideas for the garden.",
    ),
    (
        "New voice note: the talk starts at nine.",
        Kind::Note,
        "The talk starts at nine.",
    ),
    (
        "Save this as a note: the filter is size B.",
        Kind::Note,
        "The filter is size B.",
    ),
    (
        "New to-do: book the flights.",
        Kind::Todo,
        "Book the flights.",
    ),
    (
        "New todo, book the flights.",
        Kind::Todo,
        "Book the flights.",
    ),
    (
        "New to do: book the flights.",
        Kind::Todo,
        "Book the flights.",
    ),
    (
        "New task: send the contract.",
        Kind::Todo,
        "Send the contract.",
    ),
    ("Add oat milk to my to-do list.", Kind::Todo, "Oat milk"),
    ("Add $50 to my to-do list.", Kind::Todo, "$50"),
    ("Add learn C++ to my todo list.", Kind::Todo, "Learn C++"),
    ("Add #billing to my to do list.", Kind::Todo, "#billing"),
    (
        "Add call the bank to my to do list",
        Kind::Todo,
        "Call the bank",
    ),
    (
        "New reminder: water the plants.",
        Kind::Reminder,
        "Water the plants.",
    ),
    (
        "Hushpen, remind me to call Ana.",
        Kind::Reminder,
        "Call Ana.",
    ),
    (
        "Hey Hushpen, take a note that the shop shuts at six.",
        Kind::Note,
        "The shop shuts at six.",
    ),
    (
        "Hush pen, please take a note of the door code.",
        Kind::Note,
        "The door code.",
    ),
];

/// Ordinary text. None of it may leave the cursor, at any level.
const PROSE: &[&str] = &[
    // The words of a command, used as prose.
    "Take a note of the exits before the lights go out.",
    "Take note of the exits.",
    "Take note that the office is closed on Friday.",
    "Take notes in the meeting and send them to me.",
    "Taking a note is faster than typing it.",
    "Note to self is a funny name for a band.",
    "Note to readers: this chapter is long.",
    "Note that the deadline moved to Monday.",
    "Note the exits.",
    "Notes: the budget is fine.",
    "Note: the budget is fine.",
    "New notes are in the shared folder.",
    "New note from the doctor, please read it.",
    "New note taking apps come out every week.",
    "New note cards are on the table.",
    "New task for you is in the tracker.",
    "New tasks: none.",
    "New reminder from the school about the trip.",
    "New reminders will be sent on Monday.",
    "New to the team? Welcome!",
    "New to do this kind of work, so be patient.",
    "Add a note to the invoice before you send it.",
    "Add a note about parking to the invitation.",
    "Add a task for Ben in the tracker, please.",
    "Add a to-do for the design team.",
    "Add me to your to-do list.",
    "Add milk to the shopping list.",
    "Add this to my list of complaints.",
    "Make a note of it and move on.",
    "Create a note in the shared folder.",
    "Save a note for later in the drawer.",
    "Take a note, will you?",
    "Could you take a note: rent goes up in May?",
    "Can you remind me to call Ana tomorrow?",
    // The command is not at the start.
    "I wrote a note to self, the gate code changed.",
    "She said, take a note: rent goes up in May.",
    "He told me to make a note, so I did.",
    "Hi Ana, note to self, never travel in August.",
    "The file is called new note.",
    "My to-do list is long.",
    "Please add a reminder to the calendar entry.",
    "In your reply, remind me to send the file.",
    "Take the dog out. Make a note: he hates rain.",
    // Reminders between people.
    "Remind the team to submit their hours.",
    "Remind him about the meeting.",
    "Reminder: the office is closed on Friday.",
    "Just a reminder that rent is due.",
    "Friendly reminder, please fill in the form.",
    // To-do words in normal text and code.
    "To do this right we need two weeks.",
    "To-do: none.",
    "Todo lists do not work for me.",
    "TODO: fix the parser before the release.",
    "I need to call the bank.",
    "Don't forget to lock the door.",
    // The name of the app without a command.
    "Hushpen is a dictation app.",
    "Hushpen takes notes for you.",
    "Hush, the pen is on the table.",
    // Messages, documents, and commands to other tools.
    "Hey, are we still on for lunch?",
    "Thanks for the note, I will reply tomorrow.",
    "Dear Mr. Weber, thank you for your letter.",
    "git commit dash m new note",
    "Select all from notes where id equals four.",
    "The quick brown fox jumps over the lazy dog.",
    "Yes.",
    "Okay.",
    "Um.",
];

/// Requests people also write to each other: only Eager keeps them.
const REQUESTS: &[&str] = &[
    "Remind me to send you the file tomorrow.",
    "Remind me to call Ana.",
    "Set a reminder to water the plants.",
    "Set a reminder: water the plants.",
    "Add a reminder to call the bank.",
    "Make a note that the office is closed.",
];

#[test]
fn a_clear_command_is_a_note_and_leaves_its_words() {
    for (text, kind, body) in CLEAR {
        for level in &LEVELS[1..] {
            let capture = at(text, *level)
                .capture()
                .unwrap_or_else(|| panic!("{level:?} missed {text:?}"));
            assert_eq!(
                (capture.kind, capture.body.as_str()),
                (*kind, *body),
                "{text:?}"
            );
        }
    }
}

#[test]
fn ordinary_text_always_goes_to_the_cursor() {
    let taken: Vec<_> = PROSE
        .iter()
        .flat_map(|text| LEVELS.map(|level| (text, level)))
        .filter(|(text, level)| is_note(text, *level))
        .collect();
    assert!(taken.is_empty(), "{taken:#?}");
}

#[test]
fn a_request_between_people_needs_the_eager_level() {
    for text in REQUESTS {
        assert!(!is_note(text, Sensitivity::Careful), "{text:?}");
        assert!(!is_note(text, Sensitivity::Balanced), "{text:?}");
        assert!(is_note(text, Sensitivity::Eager), "{text:?}");
    }
}

#[test]
fn a_command_without_a_pause_needs_the_balanced_level() {
    for text in ["Take a note buy milk", "Note to self call the dentist"] {
        assert!(!is_note(text, Sensitivity::Careful), "{text:?}");
        assert!(is_note(text, Sensitivity::Balanced), "{text:?}");
    }
}

#[test]
fn a_command_with_no_words_after_it_stays_text() {
    for text in [
        "Take a note.",
        "Note to self",
        "New note:",
        "New to-do.",
        "Add to my to-do list.",
        "Hushpen, take a note.",
        "Note to self, ...",
        "",
        "   ",
        "...",
    ] {
        for level in LEVELS {
            assert!(!is_note(text, level), "{level:?} took {text:?}");
        }
    }
}

#[test]
fn off_takes_nothing_and_asks_nothing() {
    for (text, ..) in CLEAR {
        assert_eq!(
            at(text, Sensitivity::Off),
            Decision::Dictation { unsure: None },
            "{text:?}"
        );
    }
}

/// Every text of the cleanup golden set is a normal dictation.
#[test]
fn the_golden_dictations_go_to_the_cursor() {
    let file: serde_json::Value =
        serde_json::from_str(include_str!("../../../../../tests/golden/rules.json")).unwrap();
    let cases = file["cases"].as_array().unwrap();
    assert!(cases.len() >= 50);
    for case in cases {
        for key in ["input", "expected"] {
            let text = case[key].as_str().unwrap();
            assert!(!is_note(text, Sensitivity::Eager), "{text:?}");
        }
    }
}

/// A small fixed generator, so a failure shows up the same way on every machine.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len())]
    }
}

/// Words that include every part of a command, so chance builds near misses.
const VOCABULARY: &[&str] = &[
    "note", "notes", "self", "to", "a", "take", "make", "new", "my", "to-do", "do", "list", "task",
    "remind", "me", "reminder", "set", "add", "save", "as", "this", "the", "budget", "Ana", "is",
    "we", "meeting", "tomorrow", "please", "okay", "of", "for", "hello", "report", "send",
];

/// Openings of real messages. None of them starts a command.
const OPENINGS: &[&str] = &[
    "Hi",
    "Hello",
    "Thanks",
    "The",
    "We",
    "I",
    "They",
    "Yesterday",
    "Our",
    "When",
    "If",
    "Could",
    "Dear",
    "Yes",
    "No",
    "It",
    "This",
    "My",
    "Your",
    "Tomorrow",
    "Because",
    "Let's",
];

#[test]
fn no_text_with_a_normal_opening_is_ever_taken() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for _ in 0..20_000 {
        let mut text = random.pick(OPENINGS).to_owned();
        for _ in 0..1 + random.below(14) {
            text.push_str(random.pick(&[" ", " ", " ", ", ", ". ", ": "]));
            text.push_str(random.pick(VOCABULARY));
        }
        assert!(!is_note(&text, Sensitivity::Eager), "{text:?}");
    }
}

#[test]
fn a_command_in_the_middle_never_counts() {
    let mut random = Random(42);
    for _ in 0..5_000 {
        let command = CLEAR[random.below(CLEAR.len())].0;
        let text = format!(
            "{} {} {}{}",
            random.pick(OPENINGS),
            random.pick(VOCABULARY),
            random.pick(&["said", "wrote", "and", "it. ", "then: ", "so, "]),
            command
        );
        assert!(!is_note(&text, Sensitivity::Eager), "{text:?}");
    }
}

/// Whatever the words are: no panic, a confidence from 0 to 1, a body that is part of the text,
/// and a stricter level never keeps what a looser one lets go.
#[test]
fn any_text_keeps_the_rules_of_the_classifier() {
    let mut random = Random(7);
    let marks = [
        " ", " ", " ", ", ", ". ", ": ", "\n", " - ", "… ", "’", "'", "é", "好", "  ", "!", "?",
        "-",
    ];
    for _ in 0..30_000 {
        let mut text = String::new();
        for _ in 0..random.below(12) {
            text.push_str(random.pick(VOCABULARY));
            text.push_str(random.pick(&marks));
        }
        let taken = LEVELS.map(|level| is_note(&text, level));
        assert!(!taken[0], "{text:?}");
        assert!(taken[1] <= taken[2] && taken[2] <= taken[3], "{text:?}");
        if let Some(capture) = at(&text, Sensitivity::Eager).capture() {
            assert!((0.0..=1.0).contains(&capture.confidence), "{text:?}");
            let tail: String = capture.body.chars().skip(1).collect();
            assert!(text.contains(&tail), "{text:?} gave {:?}", capture.body);
            assert!(capture.body.chars().any(char::is_alphanumeric), "{text:?}");
        }
    }
}

#[test]
fn an_unsure_command_is_typed_and_known_as_unsure() {
    let Decision::Dictation { unsure: Some(kept) } =
        at("Remind me to call Ana.", Sensitivity::Careful)
    else {
        panic!("the command is not unsure");
    };
    assert_eq!(
        (kept.kind, kept.body.as_str()),
        (Kind::Reminder, "Call Ana.")
    );
    let off = at("Remind me to call Ana.", Sensitivity::Off);
    assert_eq!(off, Decision::Dictation { unsure: None });
}

#[test]
fn only_one_plain_word_from_the_model_counts() {
    for answer in ["NOTE", " note.\n", "**NOTE**"] {
        assert_eq!(Verdict::parse(answer), Some(Verdict::Note), "{answer:?}");
    }
    for answer in ["TEXT", "text."] {
        let verdict = Verdict::parse(answer);
        assert_eq!(verdict, Some(Verdict::Dictation), "{answer:?}");
    }
    for answer in ["", "Not a note", "NOTE or TEXT", "I think NOTE", "NOTES"] {
        assert_eq!(Verdict::parse(answer), None, "{answer:?}");
    }
}

#[test]
fn the_stored_names_round_trip() {
    for kind in Kind::ALL {
        assert_eq!(Kind::from_key(kind.key()), Some(kind));
    }
    assert_eq!(Kind::from_key("dictation"), None);
    for (key, level) in Sensitivity::KEYS.iter().zip(LEVELS) {
        assert_eq!(Sensitivity::from_key(key), level);
    }
    assert_eq!(Sensitivity::from_key("garbage"), Sensitivity::Careful);
}

/// 1,000 sentences from the Common Voice collection (CC0), among them every short one that
/// starts like a command.
#[test]
fn a_thousand_ordinary_sentences_go_to_the_cursor() {
    let sentences = include_str!("../../../../../tests/golden/note_ordinary.txt");
    assert_eq!(sentences.lines().count(), 1_000);
    for level in LEVELS {
        let taken: Vec<_> = sentences
            .lines()
            .filter(|text| is_note(text, level))
            .collect();
        assert!(taken.is_empty(), "{level:?} took {taken:#?}");
    }
}

#[test]
fn every_clear_command_is_caught_with_its_words() {
    let openings = [
        ("Note to self, ", Kind::Note),
        ("Note to self: ", Kind::Note),
        ("note to self. ", Kind::Note),
        ("Take a note: ", Kind::Note),
        ("Take a voice note, ", Kind::Note),
        ("Make a note. ", Kind::Note),
        ("Create a note: ", Kind::Note),
        ("Okay, new note: ", Kind::Note),
        ("Save this as a note: ", Kind::Note),
        ("New to-do: ", Kind::Todo),
        ("Um, new to do, ", Kind::Todo),
        ("New task. ", Kind::Todo),
        ("Add a todo: ", Kind::Todo),
        ("New reminder: ", Kind::Reminder),
        ("Hushpen, remind me to ", Kind::Reminder),
        ("Hey Hushpen, take a note ", Kind::Note),
    ];
    let bodies = [
        "Call the dentist before noon.",
        "Rent goes up in May",
        "The code is 4471, and the door sticks.",
        "Buy milk, eggs, and bread.",
        "Is the red cable a spare?",
        "Send Ana the contract. She needs it by Friday.",
        "Remind the team about the offsite.",
        "Notes from the review go in the shared folder.",
        "¿Dónde está la llave?",
        "Version 2.7 ships at 5.30 pm.",
        "$500 is the limit.",
        "\"Later\" means Monday.",
        "To be fair, the first plan was better.",
        "New task lists need an owner.",
        "It is about the exits.",
    ];
    assert!(openings.len() * bodies.len() >= 200);
    for (opening, kind) in openings {
        for body in bodies {
            let text = format!("{opening}{body}");
            let capture = at(&text, Sensitivity::Careful).capture();
            // A question may be meant for somebody, so it needs the name.
            if body.ends_with('?') && !opening.contains("Hushpen") {
                assert_eq!(capture, None, "{text:?}");
                continue;
            }
            let capture = capture.unwrap_or_else(|| panic!("missed {text:?}"));
            assert_eq!(
                (capture.kind, capture.body.as_str()),
                (kind, body),
                "{text:?}"
            );
        }
    }
}

#[test]
fn only_english_has_commands() {
    for code in ["en", "en-US", "EN"] {
        assert!(has_commands(code), "{code}");
    }
    for code in ["de", "es", "auto", "", "enm"] {
        assert!(!has_commands(code), "{code}");
    }
}
