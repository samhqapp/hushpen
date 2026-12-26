//! Turns the words of a note into a title, tags, and action items, by rules only. The words
//! themselves are kept as spoken; only spoken tags at the end leave the text.

use super::intent::Kind;

/// The longest title, in characters.
pub const TITLE_CHARS: usize = 60;
/// More tags than this are speech that only looks like tags.
const MAX_TAGS: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActionItem {
    pub text: String,
    pub done: bool,
}

/// What a new note holds before it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    /// Lower case, without `#`, each one once, in the order they were said.
    pub tags: Vec<String>,
    pub items: Vec<ActionItem>,
}

/// Openings that make a sentence something to do. The words after them are the item.
const ACTIONS: &[&str] = &[
    "action item",
    "to-do",
    "to do",
    "todo",
    "i need to",
    "we need to",
    "i have to",
    "we have to",
    "i must",
    "we must",
    "i should",
    "we should",
    "remember to",
    "don't forget to",
    "do not forget to",
    "make sure to",
    "remind me to",
];

/// Words before an opening that do not change it: "And I need to …".
const JOINERS: &[&str] = &["and", "also", "then", "so", "but", "okay", "ok"];

/// Verbs that start the next thing of a spoken list: "buy milk, call Ana, and send the
/// invoice". Verbs that go on with the thing before, such as "ask" in "call Ana and ask", are
/// left out.
const VERBS: &[&str] = &[
    "add", "book", "bring", "buy", "call", "cancel", "clean", "collect", "cook", "draft", "email",
    "feed", "file", "finish", "fix", "install", "invite", "mail", "message", "order", "pack",
    "pay", "pick", "plan", "post", "prepare", "print", "publish", "renew", "repair", "reply",
    "return", "review", "schedule", "send", "ship", "sign", "submit", "text", "update", "visit",
    "wash", "water", "write",
];

pub fn structure(kind: Kind, text: &str) -> Draft {
    let (body, tags) = take_tags(text.trim());
    let sentences = sentences(&body);
    let items = sentences
        .iter()
        .flat_map(|sentence| {
            // Everything said in a to-do or a reminder is something to do.
            let item = action_in(sentence)
                .or_else(|| (kind != Kind::Note).then(|| item_text(sentence))?);
            // A reminder has one time for all its words, so it stays whole.
            match item {
                Some(item) if kind != Kind::Reminder => things(&item),
                item => item.into_iter().collect(),
            }
        })
        .map(|text| ActionItem { text, done: false })
        .collect();
    Draft {
        kind,
        title: title(sentences.first().copied().unwrap_or_default()),
        tags,
        items,
        body,
    }
}

/// The first sentence, cut at a word when it is long.
pub fn title(sentence: &str) -> String {
    let sentence = sentence.trim().trim_end_matches(['.', ',', ';', ':']);
    if sentence.chars().count() <= TITLE_CHARS {
        return sentence.to_owned();
    }
    let end = sentence
        .char_indices()
        .nth(TITLE_CHARS - 1)
        .map_or(sentence.len(), |(at, _)| at);
    let (cut, rest) = sentence.split_at(end);
    // A language without spaces has no word to cut at.
    let cut = match cut.rfind(char::is_whitespace) {
        Some(at) if at > 0 && !rest.starts_with(char::is_whitespace) => &cut[..at],
        _ => cut,
    };
    format!("{}…", cut.trim_end_matches([',', ';', ':', '.', ' ']))
}

/// The sentences and lines of `text`. A dot inside a word, such as `3.5` or `hushpen.app`,
/// ends nothing.
pub(crate) fn sentences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let ends = match c {
            '\n' | '。' | '！' | '？' => true,
            '.' | '!' | '?' => chars.peek().is_none_or(|(_, next)| next.is_whitespace()),
            _ => false,
        };
        if ends {
            let end = at + c.len_utf8();
            found.push(&text[start..end]);
            start = end;
        }
    }
    found.push(&text[start..]);
    found
        .into_iter()
        .map(str::trim)
        .filter(|sentence| sentence.chars().any(char::is_alphanumeric))
        .collect()
}

/// The things of a spoken list, or the one thing. A new one starts after a comma or an "and"
/// when a verb of [`VERBS`] follows, so "buy milk, eggs, and bread" stays one.
fn things(item: &str) -> Vec<String> {
    let starts_verb = |text: &str| VERBS.iter().any(|verb| after_prefix(text, verb).is_some());
    let mut found = Vec::new();
    let mut start = 0;
    for (at, _) in item.match_indices(' ') {
        // A space of the "and" that started this thing.
        if at < start {
            continue;
        }
        let next = &item[at + 1..];
        let joined = ["and then", "and", "then"]
            .iter()
            .find_map(|word| after_prefix(next, word))
            .map(str::trim_start);
        let before = &item[start..at];
        if !(before.ends_with([',', ';']) || joined.is_some())
            || !starts_verb(joined.unwrap_or(next))
            || !starts_verb(&item[start..])
            // "Go and buy milk" is one thing.
            || before.split_whitespace().count() < 2
        {
            continue;
        }
        found.extend(item_text(before));
        start = item.len() - joined.unwrap_or(next).len();
    }
    found.extend(item_text(&item[start..]));
    found
}

/// `text` without `prefix`, in any case, when a word ends there.
pub(crate) fn after_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    let rest = &text[prefix.len()..];
    (head.eq_ignore_ascii_case(prefix) && !rest.starts_with(|c: char| c.is_alphanumeric()))
        .then_some(rest)
}

pub(crate) fn action_in(sentence: &str) -> Option<String> {
    let mut text = sentence.trim_start_matches(['-', '*', '•', ' ']);
    if let Some(rest) = text.strip_prefix("[ ]") {
        return item_text(rest);
    }
    while let Some(rest) = JOINERS.iter().find_map(|word| after_prefix(text, word)) {
        text = rest.trim_start_matches([',', ' ']);
    }
    // Speech models write both apostrophes. They differ in bytes, so the match needs one form.
    let plain = text.replace('’', "'");
    ACTIONS
        .iter()
        .find_map(|action| after_prefix(&plain, action))
        .and_then(item_text)
}

fn item_text(text: &str) -> Option<String> {
    let text = text
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, ':' | ',' | '-' | '*' | '•'))
        .trim_end_matches(['.', ';']);
    let mut chars = text.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// True when the tag is present after this call, including a repeated tag.
fn add_tag(tags: &mut Vec<String>, word: &str) -> bool {
    let tag: String = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    if tags.contains(&tag) {
        return true;
    }
    if tag.is_empty() || tags.len() == MAX_TAGS {
        return false;
    }
    tags.push(tag);
    true
}

/// Written tags (`#work`) stay in the text. A spoken list at the end ("Tags: work, budget" or
/// "hashtag work") is an instruction, so it leaves the text.
fn take_tags(text: &str) -> (String, Vec<String>) {
    let mut tags = Vec::new();
    for word in text.split_whitespace() {
        // `#1` is a number, not a tag.
        if let Some(tag) = word.strip_prefix('#')
            && tag.starts_with(char::is_alphabetic)
        {
            add_tag(&mut tags, tag);
        }
    }
    let mut body = text.to_owned();
    if let Some(last) = sentences(text).last().copied()
        && let Some(list) = tag_list(last)
    {
        // Only remove the instruction if the whole list fits alongside the written tags.
        let written = tags.len();
        if list.len() > MAX_TAGS || !list.iter().all(|tag| add_tag(&mut tags, tag)) {
            tags.truncate(written);
            return (body, tags);
        }
        // `last` is a slice of `text`, near its end.
        let start = text.rfind(last).unwrap_or(text.len());
        let rest = text[..start].trim_end();
        // A note of nothing but tags keeps its words, or it would be empty.
        if !rest.is_empty() {
            body = rest.to_owned();
        }
    }
    (body, tags)
}

fn tag_list(sentence: &str) -> Option<Vec<String>> {
    let sentence = sentence.trim_end_matches(['.', '!']);
    if after_prefix(sentence, "hashtag").is_some() {
        let words: Vec<&str> = sentence.split_whitespace().collect();
        // "Hashtag work hashtag budget" and nothing else.
        let pairs = words.chunks(2);
        return pairs
            .map(|pair| match pair {
                [mark, tag] if after_prefix(mark, "hashtag").is_some() => Some((*tag).to_owned()),
                _ => None,
            })
            .collect();
    }
    let list = ["tags", "tag"]
        .iter()
        .find_map(|word| after_prefix(sentence, word))?
        .strip_prefix(':')?;
    let tags: Vec<String> = list
        .split(',')
        .flat_map(|part| part.split(" and "))
        .map(|part| part.trim().replace(' ', "-"))
        .filter(|part| !part.is_empty())
        .collect();
    (!tags.is_empty()).then_some(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str) -> Draft {
        structure(Kind::Note, text)
    }

    fn items(draft: &Draft) -> Vec<&str> {
        draft.items.iter().map(|item| item.text.as_str()).collect()
    }

    #[test]
    fn the_first_sentence_is_the_title() {
        let draft = note("The office closes at 5.30 today. Use the side door.");
        assert_eq!(draft.title, "The office closes at 5.30 today");
        assert_eq!(
            draft.body,
            "The office closes at 5.30 today. Use the side door."
        );
        assert!(draft.items.is_empty() && draft.tags.is_empty());
    }

    #[test]
    fn a_long_title_ends_at_a_word() {
        let long =
            "The supplier wants the signed contract and the two drawings before the end of March";
        let cut = title(long);
        assert!(cut.chars().count() <= TITLE_CHARS, "{cut}");
        assert_eq!(
            cut,
            "The supplier wants the signed contract and the two drawings…"
        );
        let chinese = title(&"好".repeat(100));
        assert_eq!(chinese.chars().count(), TITLE_CHARS);
    }

    #[test]
    fn sentences_that_ask_for_work_become_action_items() {
        let draft = note(
            "The launch went well. I need to email Ana. And don’t forget to book the room! \
             Action item: update the price list. We should all be proud.",
        );
        assert_eq!(
            items(&draft),
            [
                "Email Ana",
                "Book the room!",
                "Update the price list",
                "All be proud"
            ]
        );
    }

    #[test]
    fn an_action_opening_inside_a_word_is_no_action() {
        assert!(
            note("Todorov plays on Friday. I mustard the sandwich.")
                .items
                .is_empty()
        );
    }

    #[test]
    fn every_sentence_of_a_to_do_is_an_item() {
        let draft = structure(
            Kind::Todo,
            "Buy oat milk. I need to call the bank.\nWater the plants",
        );
        assert_eq!(
            items(&draft),
            ["Buy oat milk", "Call the bank", "Water the plants"]
        );
        assert!(draft.items.iter().all(|item| !item.done));
    }

    #[test]
    fn a_spoken_list_of_things_to_do_becomes_one_item_each() {
        for (text, want) in [
            (
                "Buy milk, call the dentist, and send the invoice.",
                &["Buy milk", "Call the dentist", "Send the invoice"][..],
            ),
            (
                "pay the rent and then book the train",
                &["Pay the rent", "Book the train"],
            ),
            ("Buy milk, eggs, and bread.", &["Buy milk, eggs, and bread"]),
            (
                "Call Ana, the new manager, about the lease.",
                &["Call Ana, the new manager, about the lease"],
            ),
            (
                "Call Ana and ask about the lease.",
                &["Call Ana and ask about the lease"],
            ),
            ("Go and buy milk.", &["Go and buy milk"]),
            ("Write and send the letter.", &["Write and send the letter"]),
            (
                "Order the bookshelf, booking comes later.",
                &["Order the bookshelf, booking comes later"],
            ),
        ] {
            let draft = structure(Kind::Todo, text);
            assert_eq!(items(&draft), want);
            assert_eq!(draft.body, text, "the words stay as spoken");
        }
        let reminder = structure(Kind::Reminder, "Buy milk and call Ana at nine.");
        assert_eq!(items(&reminder), ["Buy milk and call Ana at nine"]);
        let prose = note("We bought milk, call it a day, and send love.");
        assert!(prose.items.is_empty());
    }

    #[test]
    fn spoken_tags_at_the_end_leave_the_text() {
        let draft = note("Rent goes up in May. Tags: Home, money and long term.");
        assert_eq!(draft.body, "Rent goes up in May.");
        assert_eq!(draft.tags, ["home", "money", "long-term"]);
        let draft = note("Rent goes up in May. Hashtag home hashtag money.");
        assert_eq!(
            (draft.body.as_str(), draft.tags.len()),
            ("Rent goes up in May.", 2)
        );
    }

    #[test]
    fn a_spoken_tag_list_that_does_not_fit_stays_in_the_note() {
        let list = "a, b, c, d, e, f, g, h, i, j, k, l";
        let full = note(&format!("Rent. Tags: {list}."));
        assert_eq!(full.tags.len(), MAX_TAGS);
        assert_eq!(full.body, "Rent.");
        let too_many = format!("Rent. Tags: {list}, m.");
        let draft = note(&too_many);
        assert_eq!(draft.body, too_many);
        assert!(draft.tags.is_empty());

        let mixed = format!("Rent #home. Tags: {list}.");
        let draft = note(&mixed);
        assert_eq!(draft.body, mixed);
        assert_eq!(draft.tags, ["home"]);
        let repeated = note(&format!("Rent #a. Tags: {list}."));
        assert_eq!(repeated.body, "Rent #a.");
        assert_eq!(repeated.tags.len(), MAX_TAGS);
    }

    #[test]
    fn written_tags_stay_in_the_text_and_numbers_are_no_tags() {
        let draft = note("Fix #Billing before issue #42. #billing again");
        assert_eq!(draft.tags, ["billing"]);
        assert_eq!(draft.body, "Fix #Billing before issue #42. #billing again");
    }

    #[test]
    fn prose_about_tags_stays() {
        for text in [
            "We met. Tags are useful.",
            "We met. Hashtag culture is over.",
        ] {
            let draft = note(text);
            assert_eq!(draft.body, text);
            assert!(draft.tags.is_empty(), "{text}");
        }
    }

    #[test]
    fn odd_text_never_panics_and_keeps_its_words() {
        for text in [
            "",
            "...",
            "Tags: work",
            "é",
            "’",
            "#",
            "- [ ] ship it",
            "ñ todo",
            "\n\n",
        ] {
            for kind in Kind::ALL {
                let draft = structure(kind, text);
                assert!(!draft.body.is_empty() || text.trim().is_empty(), "{text:?}");
            }
        }
        assert_eq!(items(&note("- [ ] ship it")), ["Ship it"]);
    }
}
