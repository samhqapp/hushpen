//! Whether a word is in the system spelling dictionary, such as "cloud" but not "Zorvonto".

/// Whether the system spell checker knows `word`. Call it on the main thread.
pub fn known(word: &str) -> bool {
    imp::known(word)
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::NSString;

    pub(super) fn known(word: &str) -> bool {
        let range = NSSpellChecker::sharedSpellChecker()
            .checkSpellingOfString_startingAt(&NSString::from_str(word), 0);
        range.length == 0
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn real_words_are_known_and_made_up_ones_are_not() {
        assert!(super::known("cloud"));
        assert!(!super::known("Zorvonto"));
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    // shortcut: no spell checker off macOS, so every word counts as real (the safe side: AI
    // cleanup decides). Upgrade when Linux and Windows get a field watch.
    pub(super) fn known(_word: &str) -> bool {
        true
    }
}
