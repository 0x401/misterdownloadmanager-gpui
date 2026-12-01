//! Whole-file checksums: verify a finished download against a hash the
//! person pasted. Built on the same engine code the ordinary download path
//! uses when a task already carries a checksum.

use std::path::Path;

/// What a verification found, in the interface's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The file's digest equals the published hash.
    Match,
    /// The digest differs. Carries the file's own hash, so it can be copied.
    Mismatch(String),
    /// The hash text isn't one we understand.
    BadHash,
    /// The file could not be read.
    Unreadable(String),
}

/// Whether `text` names a hash the engine can check.
pub fn hash_valid(text: &str) -> bool {
    mdm_engine::verify::Hash::parse(text).is_some()
}

/// Check `path` against a hash typed as `sha256:…` (or bare hex; the engine
/// decides the algorithm by length).
pub fn verify_file(path: &Path, text: &str) -> Verdict {
    let Some(hash) = mdm_engine::verify::Hash::parse(text) else {
        return Verdict::BadHash;
    };
    match mdm_engine::verify::digest(path, hash.algo) {
        Ok(got) if got == hash.value => Verdict::Match,
        Ok(got) => Verdict::Mismatch(
            mdm_engine::verify::Hash {
                algo: hash.algo,
                value: got,
                origin: hash.origin,
            }
            .display(),
        ),
        Err(why) => Verdict::Unreadable(why.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_hash_that_is_not_a_hash() {
        assert_eq!(verify_file(Path::new("/no/such/file"), "not-a-hash"), Verdict::BadHash);
    }
}
