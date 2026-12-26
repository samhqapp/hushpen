//! Whether a word is in the system spelling dictionary, such as "cloud" but not "Zorvonto".

/// Whether the system spell checker knows `word`. Without a spell checker every word counts as
/// known, which is the safe side: AI cleanup then decides from the sentence. Call it on the main
/// thread.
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

/// Asks the user's own language, then English. `check` gives `None` when a language has no
/// dictionary.
#[cfg(not(target_os = "macos"))]
fn known_in(own: &str, english: &str, check: impl Fn(&str) -> Option<bool>) -> bool {
    match check(own) {
        Some(true) => true,
        Some(false) => own != english && check(english) == Some(true),
        None => check(english).unwrap_or(true),
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod imp {
    use crate::insert::windows::Com;
    use windows::Win32::Foundation::S_OK;
    use windows::Win32::Globalization::{
        GetUserDefaultLocaleName, ISpellCheckerFactory, SpellCheckerFactory,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::core::HSTRING;

    pub(super) fn known(word: &str) -> bool {
        let Some(_com) = Com::start() else {
            return true;
        };
        // SAFETY: COM is initialized on this thread and the factory does not outlive it.
        let factory: windows::core::Result<ISpellCheckerFactory> =
            unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) };
        let Ok(factory) = factory else {
            return true;
        };
        super::known_in(&own_language(), "en-US", |tag| check(&factory, tag, word))
    }

    fn own_language() -> String {
        // LOCALE_NAME_MAX_LENGTH
        let mut name = [0u16; 85];
        // SAFETY: The call writes at most the length of the buffer, with the final zero.
        let length = unsafe { GetUserDefaultLocaleName(&mut name) };
        let length = usize::try_from(length).unwrap_or(0).saturating_sub(1);
        String::from_utf16_lossy(&name[..length])
    }

    fn check(factory: &ISpellCheckerFactory, tag: &str, word: &str) -> Option<bool> {
        let tag = HSTRING::from(tag);
        // SAFETY: The strings outlive the calls, and `error` is a valid output.
        unsafe {
            if !factory.IsSupported(&tag).ok()?.as_bool() {
                return None;
            }
            let checker = factory.CreateSpellChecker(&tag).ok()?;
            let mut error = None;
            let found = checker.Check(&HSTRING::from(word)).ok()?.Next(&mut error);
            Some(found != S_OK)
        }
    }
}

/// Enchant is the spell checker library that GNOME and most Linux editors use. It is opened only
/// when it is there, so Hushpen does not need it.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod imp {
    use libloading::{Library, Symbol};
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::sync::OnceLock;

    type Object = *mut c_void;

    /// Never closed: the library brings GLib with it, which cannot be unloaded safely.
    static ENCHANT: OnceLock<Option<Library>> = OnceLock::new();

    pub(super) fn known(word: &str) -> bool {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
            .unwrap_or_else(|| "en_US".into());
        // "de_DE.UTF-8" is the dictionary "de_DE".
        let own = locale.split(['.', '@']).next().unwrap_or_default();
        super::known_in(own, "en_US", |tag| check(tag, word))
    }

    fn check(tag: &str, word: &str) -> Option<bool> {
        let (tag, word) = (CString::new(tag).ok()?, CString::new(word).ok()?);
        // SAFETY: The types are those of enchant.h, the strings end in a zero and outlive the
        // calls, and each object is freed once.
        unsafe {
            let enchant = ENCHANT
                .get_or_init(|| Library::new("libenchant-2.so.2").ok())
                .as_ref()?;
            let init: Symbol<unsafe extern "C" fn() -> Object> =
                enchant.get(b"enchant_broker_init\0").ok()?;
            let free: Symbol<unsafe extern "C" fn(Object)> =
                enchant.get(b"enchant_broker_free\0").ok()?;
            let open: Symbol<unsafe extern "C" fn(Object, *const c_char) -> Object> =
                enchant.get(b"enchant_broker_request_dict\0").ok()?;
            let close: Symbol<unsafe extern "C" fn(Object, Object)> =
                enchant.get(b"enchant_broker_free_dict\0").ok()?;
            let check: Symbol<unsafe extern "C" fn(Object, *const c_char, isize) -> c_int> =
                enchant.get(b"enchant_dict_check\0").ok()?;
            let broker = init();
            if broker.is_null() {
                return None;
            }
            let dictionary = open(broker, tag.as_ptr());
            // 0 is a known word, 1 an unknown one, and less an error.
            let answer = (!dictionary.is_null()).then(|| {
                let answer = check(dictionary, word.as_ptr(), -1);
                close(broker, dictionary);
                answer
            });
            free(broker);
            answer
                .filter(|answer| *answer >= 0)
                .map(|answer| answer == 0)
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    #[cfg_attr(
        target_os = "linux",
        ignore = "needs Enchant with its en_US dictionary"
    )]
    fn real_words_are_known_and_made_up_ones_are_not() {
        assert!(super::known("cloud"));
        assert!(!super::known("Zorvonto"));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn one_dictionary_with_the_word_is_enough_and_none_at_all_counts_as_known() {
        let known = |german, english| {
            super::known_in("de_DE", "en_US", |tag| {
                if tag == "de_DE" { german } else { english }
            })
        };
        assert!(known(Some(false), Some(true)));
        assert!(known(Some(true), None));
        assert!(!known(Some(false), Some(false)));
        assert!(!known(None, Some(false)));
        assert!(known(None, None));
    }
}
