//! The registry. Adding a source = one `mod` line + one entry in `all()`.
//! See CONTRIBUTING.md for the full walkthrough.

use std::sync::Arc;

use crate::source::Source;

mod djinni;
mod dou;
mod himalayas;
mod remoteok;
mod remotive;

/// Every built-in source, in the order they appear in the UI.
/// Keep it alphabetical by id to avoid merge conflicts between PRs.
pub fn all() -> Vec<Arc<dyn Source>> {
    vec![
        Arc::new(djinni::Djinni),
        Arc::new(dou::Dou),
        Arc::new(himalayas::Himalayas),
        Arc::new(remoteok::RemoteOk),
        Arc::new(remotive::Remotive),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_and_lowercase() {
        let mut seen = HashSet::new();
        for s in super::all() {
            let id = s.info().id;
            assert!(seen.insert(id), "duplicate source id {id}");
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "source id {id:?} must be lowercase ascii"
            );
        }
    }

    #[test]
    fn registry_is_sorted() {
        let ids: Vec<_> = super::all().iter().map(|s| s.info().id).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted, "keep sources::all() sorted by id");
    }
}

/// Compile and test the contributor template so it never rots.
#[cfg(test)]
#[path = "../../docs/source-template.rs"]
#[allow(dead_code)]
mod template;
