//! The spelling of a casual S1-mini answer. Its casual and semi-casual stylings write like a text
//! message: lower case, no apostrophes, few marks ("im in the border of course"). The words the
//! model kept, dropped or changed are the casual voice and stay. Each word it kept takes back
//! the form it has in the rule text ("I'm", "Safety Engine"), with the mark after it where the
//! next word is still the rule's next word, and every sentence starts with a capital.

/// One word of a text: the marks before it, the word, the marks after it, the space after it.
struct Word<'a> {
    lead: &'a str,
    core: &'a str,
    tail: &'a str,
    space: &'a str,
}

impl Word<'_> {
    fn key(&self) -> String {
        self.core
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    }

    /// Whether a sentence ends after this word: a stop mark, not an ellipsis, or a line break.
    fn ends_sentence(&self) -> bool {
        let marks = if self.core.is_empty() {
            self.lead
        } else {
            self.tail
        };
        let stop = marks.trim_end_matches(['"', '\'', ')', '\u{201d}']);
        (stop.ends_with(['.', '?', '!']) && !stop.ends_with("..")) || self.space.contains('\n')
    }
}

fn split(text: &str) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (chunk, after) = rest.split_at(end);
        let next = after.trim_start();
        let space = &after[..after.len() - next.len()];
        let start = chunk.find(char::is_alphanumeric).unwrap_or(chunk.len());
        let stop = chunk.rfind(char::is_alphanumeric).map_or(start, |at| {
            at + chunk[at..].chars().next().map_or(0, char::len_utf8)
        });
        words.push(Word {
            lead: &chunk[..start],
            core: &chunk[start..stop.max(start)],
            tail: &chunk[stop.max(start)..],
            space,
        });
        rest = next;
    }
    words
}

/// For each word of `b`, the word of `a` it matches in the longest common run of keys.
fn align(a: &[String], b: &[String]) -> Vec<Option<usize>> {
    let (n, m) = (a.len(), b.len());
    let mut kept = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            kept[i][j] = if a[i] == b[j] && !a[i].is_empty() {
                kept[i + 1][j + 1] + 1
            } else {
                kept[i + 1][j].max(kept[i][j + 1])
            };
        }
    }
    let mut pairs = vec![None; m];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] && !a[i].is_empty() {
            pairs[j] = Some(i);
            (i, j) = (i + 1, j + 1);
        } else if kept[i + 1][j] >= kept[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

fn is_i_word(core: &str) -> bool {
    matches!(
        core.replace('\u{2019}', "'").to_lowercase().as_str(),
        "i" | "i'm" | "i'll" | "i've" | "i'd"
    )
}

fn capitalized(core: &str) -> String {
    if core.contains(['@', '/']) {
        return core.to_owned();
    }
    let mut chars = core.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `model`, the casual answer for `rule`, in the rule text's spelling, capitals and marks.
pub fn restore_form(rule: &str, model: &str) -> String {
    let source = split(rule);
    let words = split(model);
    let keys = |words: &[Word]| words.iter().map(Word::key).collect::<Vec<_>>();
    let pairs = align(&keys(&source), &keys(&words));
    let mut out = String::with_capacity(model.len() + 16);
    let mut capital = true;
    for (j, word) in words.iter().enumerate() {
        let mut core = word.core.to_owned();
        let mut tail = word.tail;
        if let Some(i) = pairs[j] {
            let from = &source[i];
            core = from.core.to_owned();
            let next_kept = j + 1 == words.len() || pairs[j + 1] == Some(i + 1);
            if tail.is_empty() && next_kept {
                tail = from.tail;
            }
            // A rule sentence start that the model joined to the sentence before.
            let started = i == 0 || source[i - 1].ends_sentence();
            if started
                && !capital
                && !is_i_word(&core)
                && !core.chars().skip(1).any(char::is_uppercase)
            {
                core = core.to_lowercase();
            }
        }
        if is_i_word(&core) || (capital && !core.is_empty()) {
            core = capitalized(&core);
        }
        let shown = Word {
            lead: word.lead,
            core: &core,
            tail,
            space: word.space,
        };
        out.push_str(shown.lead);
        out.push_str(shown.core);
        out.push_str(shown.tail);
        out.push_str(shown.space);
        if !shown.core.is_empty() || shown.ends_sentence() {
            capital = shown.ends_sentence();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::restore_form;

    #[test]
    fn kept_words_take_back_their_spelling_and_capitals() {
        assert_eq!(
            restore_form(
                "I'm sure the Paper Lantern doesn't, you know, need it.",
                "im sure the paper lantern doesnt need it"
            ),
            "I'm sure the Paper Lantern doesn't need it."
        );
    }

    #[test]
    fn the_casual_words_stay() {
        // The model dropped "like" and wrote a number; those changes are its to make.
        assert_eq!(
            restore_form(
                "So I'm gonna, like, buy three. Then we're done.",
                "so im gonna buy 3. then were done"
            ),
            "So I'm gonna buy 3. Then we're done."
        );
    }

    #[test]
    fn a_mark_comes_back_only_where_the_next_word_follows_as_before() {
        assert_eq!(
            restore_form(
                "Also, after the call, I mean, send it.",
                "also after the call send it"
            ),
            "Also, after the call send it."
        );
        assert_eq!(
            restore_form("Is it ready? We can go.", "is it ready we can go"),
            "Is it ready? We can go."
        );
    }

    #[test]
    fn a_joined_sentence_loses_its_capital_and_new_words_get_one_at_a_start() {
        assert_eq!(
            restore_form("It works. Mostly it does.", "it works and mostly it does"),
            "It works and mostly it does."
        );
        assert_eq!(
            restore_form("It works and it does.", "it works. wow it does"),
            "It works. Wow it does."
        );
    }

    #[test]
    fn line_breaks_and_odd_text_survive() {
        assert_eq!(
            restore_form("Hi Sam,\n\nSee you.", "hi sam\n\nsee you"),
            "Hi Sam,\n\nSee you."
        );
        assert_eq!(restore_form("", ""), "");
        assert_eq!(restore_form("Hello.", "… 🙂 ok"), "… 🙂 Ok");
    }
}
