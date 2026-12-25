//! The search of the voice picker: free words and filter tokens, all of which a voice must pass.
//!
//! - A word matches the name, id, language, accent, gender, or traits of a voice.
//! - `@a` keeps the A family (A+, A, A-); `@b-` keeps exactly B-. A bare grade with a sign, such
//!   as `b-` or `c+`, does the same. A bare letter is a word, unless no voice holds it.
//! - `>=b` keeps B- and better; `>=b+` keeps B+ and better.
//! - `@female`, `@male`, `@us`, `@uk`, `@en-gb` and the other tags keep the voices that have one
//!   starting with the token, so `@fe` already means female. A grade letter after `@` is a grade:
//!   `@b` is the B family, `@uk` or `@british` the accent.
//! - A lone `@` or `>=`, or `>=` before something that is not a grade, is ignored while typing.

use super::{KokoroVoice, VOICES};

/// The line under the search field, about the letter behind each voice.
pub const HINT: &str = "A is the best quality, F the worst.";
pub const PLACEHOLDER: &str = "Name, accent or gender";

/// A grade as a number: the letter times three plus the sign, so `F-` is 0, `B-` 9, `A` 13.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Grade(u8);

impl Grade {
    /// `A`, `b-`, `C+`. There is no `E`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        let letter = match chars.next()?.to_ascii_lowercase() {
            'f' => 0,
            'd' => 1,
            'c' => 2,
            'b' => 3,
            'a' => 4,
            _ => return None,
        };
        let sign = match chars.as_str() {
            "-" => 0,
            "" => 1,
            "+" => 2,
            _ => return None,
        };
        Some(Self(letter * 3 + sign))
    }

    fn family(self) -> u8 {
        self.0 / 3
    }
}

impl KokoroVoice {
    /// The Overall Grade, or `None` where VOICES.md gives none.
    pub fn grade(&self) -> Option<Grade> {
        Grade::parse(self.grade)
    }

    pub fn female(&self) -> bool {
        self.id.as_bytes().get(1) == Some(&b'f')
    }

    /// The tags `@` matches: the gender, then the accent in its short and long names.
    fn tags(&self) -> [&'static str; 6] {
        let gender = if self.female() { "female" } else { "male" };
        if self.language() == "en-GB" {
            [gender, "uk", "gb", "british", "en-gb", "english"]
        } else {
            [gender, "us", "usa", "american", "en-us", "english"]
        }
    }

    /// What a word is looked for in, lowercase.
    fn text(&self) -> String {
        format!(
            "{} {} {} {} {}",
            self.name(),
            self.id,
            self.language(),
            self.group(),
            self.traits
        )
        .to_lowercase()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Test {
    /// `@a`: the letter, any sign.
    Family(Grade),
    /// `@a-` or `a-`.
    Exact(Grade),
    /// `>=b`: a bare letter takes its whole family, so this is B- and up.
    AtLeast(Grade),
    /// `@female`: a tag that starts with this.
    Tag(String),
    /// Free text.
    Word(String),
}

/// A parsed search: every test must pass.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query(Vec<Test>);

impl Query {
    pub fn parse(query: &str) -> Self {
        let mut tests = Vec::new();
        for token in query.split_whitespace() {
            let token = token.to_lowercase();
            if let Some(rest) = token.strip_prefix(">=") {
                // A bare letter stands for its lowest member, so `>=b` keeps B-.
                if let Some(grade) = Grade::parse(rest) {
                    let floor = if rest.len() == 1 {
                        Grade(grade.family() * 3)
                    } else {
                        grade
                    };
                    tests.push(Test::AtLeast(floor));
                }
            } else if let Some(rest) = token.strip_prefix('@') {
                if rest.is_empty() {
                    continue;
                }
                tests.push(match Grade::parse(rest) {
                    Some(grade) if rest.len() == 1 => Test::Family(grade),
                    Some(grade) => Test::Exact(grade),
                    None => Test::Tag(rest.to_owned()),
                });
            } else if token == "male" {
                // As a word it would also match every "female".
                tests.push(Test::Tag(token));
            } else {
                match Grade::parse(&token) {
                    // A bare grade that no voice spells, such as `b-` or `f`.
                    Some(grade) if !VOICES.iter().any(|voice| voice.text().contains(&token)) => {
                        tests.push(if token.len() == 1 {
                            Test::Family(grade)
                        } else {
                            Test::Exact(grade)
                        });
                    }
                    _ => tests.push(Test::Word(token)),
                }
            }
        }
        Self(tests)
    }

    pub fn matches(&self, voice: &KokoroVoice) -> bool {
        let grade = voice.grade();
        let text = voice.text();
        self.0.iter().all(|test| match test {
            Test::Family(want) => grade.is_some_and(|have| have.family() == want.family()),
            Test::Exact(want) => grade == Some(*want),
            Test::AtLeast(floor) => grade.is_some_and(|have| have >= *floor),
            Test::Tag(tag) => voice
                .tags()
                .iter()
                .any(|each| each.starts_with(tag.as_str())),
            Test::Word(word) => text.contains(word.as_str()),
        })
    }
}

/// The order of the picker: US voices then British, best grade first in each, a voice with no
/// grade last, and the table order between equal grades.
pub fn by_grade<'a>(voices: impl IntoIterator<Item = &'a KokoroVoice>) -> Vec<&'a KokoroVoice> {
    let mut list: Vec<_> = voices.into_iter().collect();
    list.sort_by_key(|voice| {
        (
            voice.language() != "en-US",
            std::cmp::Reverse(voice.grade()),
        )
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(query: &str) -> Vec<&'static str> {
        let query = Query::parse(query);
        VOICES
            .iter()
            .filter(|voice| query.matches(voice))
            .map(|voice| voice.id)
            .collect()
    }

    #[test]
    fn grades_order_by_letter_then_sign() {
        let order = [
            "f", "f+", "d-", "d", "d+", "c-", "c", "c+", "b-", "b", "b+", "a-", "a", "a+",
        ];
        for pair in order.windows(2) {
            assert!(Grade::parse(pair[0]) < Grade::parse(pair[1]), "{pair:?}");
        }
        for bad in ["e", "a++", "aa", "", "-", "+a"] {
            assert_eq!(Grade::parse(bad), None, "{bad}");
        }
        assert_eq!(Grade::parse("A-"), Grade::parse("a-"));
    }

    #[test]
    fn every_voice_has_a_grade() {
        for voice in VOICES {
            assert!(voice.grade().is_some(), "{}", voice.id);
        }
    }

    #[test]
    fn an_at_letter_is_the_whole_family_and_a_sign_is_exact() {
        assert_eq!(ids("@a"), ["af_bella", "af_heart"]);
        assert_eq!(ids("@A-"), ["af_bella"]);
        assert_eq!(ids("@b"), ["af_nicole", "bf_emma"]);
        assert_eq!(ids("@d+"), ["bm_lewis"]);
        assert!(ids("@a+").is_empty());
    }

    #[test]
    fn at_least_takes_a_bare_letter_from_its_lowest_member() {
        assert_eq!(ids(">=b"), ["af_bella", "af_heart", "af_nicole", "bf_emma"]);
        assert_eq!(ids(">=a"), ["af_bella", "af_heart"]);
        assert_eq!(ids(">=a-"), ids(">=a"));
        assert_eq!(ids(">=A"), ["af_bella", "af_heart"]);
        assert!(ids(">=b+").contains(&"af_bella"));
        assert!(!ids(">=b+").contains(&"af_nicole"));
        // Every voice is F+ or better.
        assert_eq!(ids(">=f").len(), VOICES.len());
    }

    #[test]
    fn tags_match_their_start_and_female_is_not_male() {
        let female = ids("@female");
        assert_eq!(female.len(), 15);
        assert!(female.iter().all(|id| id.as_bytes()[1] == b'f'));
        assert_eq!(ids("@male").len(), 13);
        assert_eq!(ids("@fe"), female);
        assert_eq!(ids("@uk").len(), 8);
        assert_eq!(ids("@british"), ids("@uk"));
        assert_eq!(ids("@en-gb"), ids("@gb"));
        assert_eq!(ids("@us").len(), 20);
        assert_eq!(ids("@en").len(), VOICES.len());
        assert!(ids("@klingon").is_empty());
    }

    #[test]
    fn tokens_combine_with_each_other_and_with_words() {
        assert_eq!(ids("@uk >=c @female"), ["bf_emma", "bf_isabella"]);
        assert_eq!(ids("@male @c+"), ["am_fenrir", "am_michael", "am_puck"]);
        assert_eq!(ids(">=b emma"), ["bf_emma"]);
        assert_eq!(ids("@us bella"), ["af_bella"]);
        assert!(ids("@a @b").is_empty());
    }

    #[test]
    fn a_bare_grade_filters_only_when_no_voice_spells_it() {
        // No name holds a sign, so these are grades.
        assert_eq!(ids("a-"), ["af_bella"]);
        assert_eq!(ids("b-"), ids("@b-"));
        assert_eq!(ids("c+ @uk"), Vec::<&str>::new());
        assert_eq!(ids("f+"), ["am_adam"]);
        // Letters are parts of names: `a` is a word, so Adam (an F+) matches it.
        let a = ids("a");
        assert!(a.contains(&"am_adam") && a != ids("@a"));
        assert_eq!(ids("d"), ids("D"));
        assert!(ids("d").contains(&"bm_daniel"));
    }

    #[test]
    fn half_typed_tokens_keep_every_voice() {
        for query in ["", "@", ">=", ">=x", "  @  >= "] {
            assert_eq!(ids(query).len(), VOICES.len(), "{query:?}");
        }
    }

    #[test]
    fn words_match_the_name_accent_and_gender() {
        assert_eq!(ids("george"), ["bm_george"]);
        assert_eq!(ids("british").len(), 8);
        // "female" holds "male", but the word finds the male voices only.
        assert_eq!(ids("british male").len(), 4);
        assert_eq!(ids("british female").len(), 4);
        assert_eq!(ids("@uk @male").len(), 4);
        assert_eq!(ids("en-gb").len(), 8);
    }

    #[test]
    fn the_picker_lists_us_then_british_best_first() {
        let order: Vec<_> = by_grade(&VOICES).iter().map(|voice| voice.id).collect();
        assert_eq!(
            &order[..4],
            ["af_heart", "af_bella", "af_nicole", "af_aoede"]
        );
        assert_eq!(order[19], "am_adam");
        assert_eq!(&order[20..22], ["bf_emma", "bf_isabella"]);
        assert_eq!(order[27], "bm_daniel");
        assert_eq!(order.len(), VOICES.len());
    }
}
