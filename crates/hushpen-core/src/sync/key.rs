//! The sync key: 16 random bytes that a person copies from one device to the next
//! as a 32-character code. The page key and the relay token both come from it by a
//! one-way hash, so a relay that holds the token cannot open a page.

use super::Error;
use sha2::{Digest, Sha256};

/// Crockford base32: no I, L, O or U, so a code read aloud or typed has fewer mix-ups.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const SEED: usize = 16;
const CHECK: usize = 4;
/// Characters in a code, without the hyphens.
const LENGTH: usize = (SEED + CHECK) * 8 / 5;

#[derive(Clone, PartialEq, Eq)]
pub struct GroupKey([u8; SEED]);

/// Never prints the key, so it cannot reach a log.
impl std::fmt::Debug for GroupKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GroupKey(..)")
    }
}

impl GroupKey {
    pub fn generate() -> Result<Self, Error> {
        let mut seed = [0; SEED];
        getrandom::fill(&mut seed).map_err(|_| Error::Randomness)?;
        Ok(Self(seed))
    }

    /// Reads a code a person typed or pasted: any case, with or without hyphens and
    /// spaces, with O for 0 and I or L for 1. `None` when a character is wrong.
    pub fn parse(code: &str) -> Option<Self> {
        let mut bytes = [0_u8; SEED + CHECK];
        let (mut bits, mut held, mut filled, mut count) = (0_u32, 0_u32, 0, 0);
        for letter in code.chars() {
            let letter = match letter.to_ascii_uppercase() {
                '-' | ' ' | '\t' | '\r' | '\n' => continue,
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            let value = ALPHABET.iter().position(|&known| known as char == letter)?;
            count += 1;
            if count > LENGTH {
                return None;
            }
            held = held << 5 | value as u32;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                bytes[filled] = (held >> bits) as u8;
                filled += 1;
            }
        }
        let (seed, check) = bytes.split_at(SEED);
        (count == LENGTH && check == &derive(b"Hushpen sync code v1", seed)[..CHECK])
            .then(|| Self(seed.try_into().expect("the seed length is fixed")))
    }

    /// Eight groups of four characters, such as `7K2M-QX0D-...`.
    pub fn code(&self) -> String {
        let mut bytes = self.0.to_vec();
        bytes.extend_from_slice(&derive(b"Hushpen sync code v1", &self.0)[..CHECK]);
        let mut code = String::with_capacity(LENGTH + LENGTH / 4);
        let (mut bits, mut held) = (0_u32, 0_u32);
        for byte in bytes {
            held = held << 8 | u32::from(byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                if code.len() % 5 == 4 {
                    code.push('-');
                }
                code.push(ALPHABET[(held >> bits) as usize & 31] as char);
            }
        }
        code
    }

    /// The key that seals and opens pages. It never leaves the devices.
    pub fn secret(&self) -> [u8; 32] {
        derive(b"Hushpen sync page key v1", &self.0)
    }

    /// What a device shows a relay to read and write its group's pages: 64 hex characters.
    pub fn access(&self) -> String {
        hex(&derive(b"Hushpen sync relay access v1", &self.0))
    }
}

/// The folder a relay keeps a group's pages in. `None` unless `access` is 64
/// lowercase hex characters, so the name is always safe as a path.
pub fn group(access: &str) -> Option<String> {
    let valid = access.len() == 64
        && access
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    valid.then(|| hex(&derive(b"Hushpen sync group v1", access.as_bytes())[..16]))
}

fn derive(label: &[u8], input: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update((label.len() as u64).to_be_bytes());
    hash.update(label);
    hash.update(input);
    hash.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_survives_the_ways_people_type_it() {
        let key = GroupKey::generate().unwrap();
        let code = key.code();
        assert_eq!(code.len(), 39);
        assert!(code.split('-').all(|group| group.len() == 4));
        assert_eq!(GroupKey::parse(&code), Some(key.clone()));
        let typed = code.to_lowercase().replace('-', " ");
        assert_eq!(
            GroupKey::parse(&format!("  {typed}\r\n")),
            Some(key.clone())
        );
        let confused = code.replace('0', "o").replace('1', "L");
        assert_eq!(GroupKey::parse(&confused), Some(key));
    }

    #[test]
    fn a_wrong_character_or_length_is_refused() {
        let code = GroupKey([7; SEED]).code();
        for position in 0..code.len() {
            let mut changed: Vec<char> = code.chars().collect();
            if changed[position] == '-' {
                continue;
            }
            changed[position] = if changed[position] == 'Z' { 'Y' } else { 'Z' };
            let changed: String = changed.into_iter().collect();
            assert_eq!(GroupKey::parse(&changed), None, "{changed}");
        }
        assert_eq!(GroupKey::parse(&code[..code.len() - 1]), None);
        assert_eq!(GroupKey::parse(&format!("{code}0")), None);
        assert_eq!(GroupKey::parse(&code.replacen('7', "U", 1)), None);
        assert_eq!(GroupKey::parse(""), None);
    }

    #[test]
    fn the_page_key_and_the_relay_token_differ_and_stay_the_same() {
        let key = GroupKey([7; SEED]);
        assert_eq!(key.code(), "0W3G-E1R7-0W3G-E1R7-0W3G-E1R7-0YN3-1XXH");
        assert_eq!(key.secret(), GroupKey::parse(&key.code()).unwrap().secret());
        assert_ne!(hex(&key.secret()), key.access());
        assert_ne!(key.secret(), GroupKey([8; SEED]).secret());
        assert!(!format!("{key:?}").contains('7'));
        let folder = group(&key.access()).unwrap();
        assert_eq!(folder.len(), 32);
        assert_ne!(folder, key.access()[..32]);
        assert_ne!(group(&GroupKey([8; SEED]).access()).unwrap(), folder);
    }

    #[test]
    fn a_relay_token_that_is_not_hex_names_no_folder() {
        let access = GroupKey([7; SEED]).access();
        assert!(group(&access).is_some());
        assert!(group(&"a".repeat(64)).is_some());
        assert!(group(&"A".repeat(64)).is_none());
        assert!(group(&access[..63]).is_none());
        assert!(group(&format!("{}/", &access[..63])).is_none());
        assert!(group(&format!("..{}", &access[..62])).is_none());
    }
}
