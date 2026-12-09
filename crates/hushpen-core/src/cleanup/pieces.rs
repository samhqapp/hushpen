//! Where a text may be cut for an AI cleanup: pieces of a long text, and whether an eager part
//! must be cleaned together with the one before it.

/// Words that start a self-correction of what came just before ("ten, no wait, eleven").
const CORRECTIONS: [&str; 5] = ["no wait", "scratch that", "i mean", "sorry", "actually"];

/// `text` in pieces of at most `max` characters, each with the white space that followed it.
/// A piece ends after a sentence end or a line break in its second half, else at a space.
pub fn pieces(text: &str, max: usize) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while rest.chars().count() > max {
        let limit = rest
            .char_indices()
            .nth(max)
            .map_or(rest.len(), |(at, _)| at);
        let head = &rest[..limit];
        let cut = head
            .rmatch_indices(['.', '?', '!', '\n'])
            .map(|(at, mark)| if mark == "\n" { at } else { at + mark.len() })
            .find(|&at| at > limit / 2 && rest[at..].starts_with(char::is_whitespace))
            .or_else(|| head.rfind(char::is_whitespace).filter(|&at| at > 0))
            .unwrap_or(limit);
        let piece = rest[..cut].trim_end();
        let next = rest[cut..].trim_start();
        out.push((piece, &rest[piece.len()..rest.len() - next.len()]));
        rest = next;
    }
    if !rest.is_empty() {
        out.push((rest, ""));
    }
    out
}

/// Whether the eager part `next` must be cleaned together with `before`, the text just before
/// it: the cut is not at a sentence end, or `next` corrects what `before` said. Cleaned apart, a
/// model puts a period and a capital in the middle of a sentence, or keeps the corrected words.
pub fn joins_next(before: &str, next: &str) -> bool {
    let ends_sentence = before
        .trim_end()
        .trim_end_matches(['"', '\'', ')', '\u{201d}'])
        .ends_with(['.', '?', '!']);
    let next = next.trim_start();
    let continues = next.chars().next().is_some_and(char::is_lowercase);
    let start: String = next
        .split_whitespace()
        .take(2)
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect::<Vec<_>>()
        .join(" ");
    let corrects = CORRECTIONS
        .iter()
        .any(|words| start == *words || start.starts_with(&format!("{words} ")));
    !ends_sentence || continues || corrects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_keep_the_text_and_its_line_breaks() {
        let first = "One two. ".repeat(20);
        let text = format!("{}\n\n{}", first.trim(), "Three four. ".repeat(20));
        let parts = pieces(&text, 180);
        let joined: String = parts
            .iter()
            .map(|(piece, gap)| format!("{piece}{gap}"))
            .collect();
        assert_eq!(joined, text.trim());
        assert_eq!(parts[0], (first.trim(), "\n\n"));
        assert!(parts.iter().all(|(piece, _)| piece.chars().count() <= 180));
        assert_eq!(pieces("no stop at all in this text", 10)[0].0, "no stop");
        assert_eq!(pieces("short", 10), [("short", "")]);
    }

    #[test]
    fn a_new_sentence_is_cleaned_on_its_own() {
        assert!(!joins_next("We met on Friday.", "The deal is done."));
        assert!(!joins_next("Is it done?", "\"Yes,\" she said."));
        assert!(!joins_next("He said \"stop.\"", "Then he left."));
        assert!(!joins_next("We said sorry.", "Sorrel grows here."));
    }

    #[test]
    fn a_cut_inside_a_sentence_joins() {
        assert!(joins_next("please buy milk eggs", "Bread and coffee."));
        assert!(joins_next(
            "The next evolution of CAPTCHAS.",
            "is a project we call Recapture."
        ));
    }

    #[test]
    fn a_correction_joins_the_part_it_corrects() {
        for next in [
            "No wait, eleven thirty.",
            "no wait eleven thirty",
            "Scratch that, send it to Lena.",
            "I mean Monday.",
            "Sorry, six chairs.",
            "Actually, three PM.",
        ] {
            assert!(joins_next("Book the room for ten.", next), "{next}");
        }
    }
}
