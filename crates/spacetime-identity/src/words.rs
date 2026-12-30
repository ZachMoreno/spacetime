//! The recovery code: twelve words that are the master key.

use crate::PersonId;
use anyhow::{Result, anyhow, ensure};
use bip39::{Error, Language, Mnemonic};
use iroh::SecretKey;

const MASTER_KEY: &str = "spacetime 2026-12 identity master key v1";
const COUNT: usize = 12;

/// Whoever has these is the person. Deliberately neither `Debug` nor
/// `Serialize`, so they don't end up in a log or a file.
pub struct RecoveryWords(Mnemonic);

impl RecoveryWords {
    /// New words, for someone new. They are nobody until [`Identity::recover`] is
    /// given them, so there is time to write them down first.
    ///
    /// [`Identity::recover`]: crate::Identity::recover
    pub fn generate() -> Result<Self> {
        let mut entropy = [0; 16];
        getrandom::fill(&mut entropy).map_err(|e| anyhow!("no randomness: {e}"))?;
        Ok(Self(Mnemonic::from_entropy_in(
            Language::English,
            &entropy,
        )?))
    }

    /// Read words someone typed, forgiving capitals, commas and numbering.
    ///
    /// One mistyped list in sixteen still passes for a real one, and belongs to
    /// nobody. Compare [`person`](Self::person) with the one you expect if you can.
    pub fn parse(typed: &str) -> Result<Self> {
        let typed = typed.to_lowercase();
        let words: Vec<&str> = typed
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
            .collect();
        ensure!(
            words.len() == COUNT,
            "a recovery code is {COUNT} words, and this is {}",
            words.len()
        );
        Mnemonic::parse_in_normalized(Language::English, &words.join(" "))
            .map(Self)
            .map_err(|e| match e {
                Error::UnknownWord(i) => {
                    anyhow!("word {} isn't one that recovery codes use", i + 1)
                }
                _ => anyhow!("those words don't go together: check them and their order"),
            })
    }

    pub fn words(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.words()
    }

    pub(crate) fn master_key(&self) -> SecretKey {
        SecretKey::from_bytes(&blake3::derive_key(MASTER_KEY, &self.0.to_seed("")))
    }

    /// Who these words belong to.
    pub fn person(&self) -> PersonId {
        PersonId(self.master_key().public())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: &str =
        "legal winner thank year wave sausage worth useful legal winner thank yellow";

    fn refusal(typed: &str) -> String {
        RecoveryWords::parse(typed).err().unwrap().to_string()
    }

    /// If this fails, everybody's words have stopped working.
    #[test]
    fn the_same_words_are_always_the_same_person() {
        assert_eq!(
            RecoveryWords::parse(KNOWN).unwrap().person().to_string(),
            "59eeb398f7d8f3e75192a48e62fc286e4031f980e2575e2e18f6dd433cb7c0aa"
        );
    }

    #[test]
    fn words_are_read_however_they_are_written_down() {
        let written = "1. Legal 2. Winner 3. THANK 4. year, 5. wave\n6. sausage 7. worth 8. useful 9. legal 10. winner 11. thank 12. yellow";
        assert!(
            RecoveryWords::parse(written).unwrap().person()
                == RecoveryWords::parse(KNOWN).unwrap().person()
        );
        assert!(refusal("legal winner").contains("this is 2"));
        assert!(refusal(&KNOWN.replace("year", "yeer")).contains("word 4"));
        assert!(refusal(&KNOWN.replace("yellow", "zoo")).contains("order"));
    }

    #[test]
    fn new_words_are_new() {
        let (a, b) = (
            RecoveryWords::generate().unwrap(),
            RecoveryWords::generate().unwrap(),
        );
        assert_eq!(a.words().count(), 12);
        assert!(a.person() != b.person());
        let again = RecoveryWords::parse(&a.words().collect::<Vec<_>>().join(" ")).unwrap();
        assert!(a.person() == again.person());
    }
}
