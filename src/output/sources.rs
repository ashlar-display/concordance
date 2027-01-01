//! The sources of the declarations that permit a configuration.

use display_types::ModeSource;

use crate::bounded::Bounded;

/// The most sources a [`PermittingSources`] stores without alloc.
///
/// Further ones are not stored; [`PermittingSources::dropped`] counts them.
pub const MAX_PERMITTING_SOURCES: usize = 8;

/// The sources of the declarations that permit a configuration, in the sink's list order.
///
/// With alloc it holds every one. Without, the first [`MAX_PERMITTING_SOURCES`] of the list
/// order, and counts the rest. A declaration can so be missing from it: where
/// [`dropped`][Self::dropped] is above 0, an absent source does not say that its declaration
/// refuses the configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermittingSources {
    sources: Bounded<ModeSource, MAX_PERMITTING_SOURCES>,
}

impl PermittingSources {
    /// No sources.
    pub fn new() -> Self {
        Self {
            sources: Bounded::new(),
        }
    }

    /// Adds a source after those there are. Without alloc, one beyond
    /// [`MAX_PERMITTING_SOURCES`] is counted and not stored.
    pub fn push(&mut self, source: ModeSource) {
        self.sources.push(source);
    }

    /// The stored sources, in the order they were added.
    pub fn iter(&self) -> impl Iterator<Item = &ModeSource> {
        self.sources.iter()
    }

    /// The number of stored sources.
    pub fn len(&self) -> usize {
        self.sources.len()
    }

    /// Whether no source is stored (and none was dropped).
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    /// The number of sources that did not fit (saturating). Always 0 with alloc, except as
    /// read from a serialized value that states it.
    pub fn dropped(&self) -> u16 {
        self.sources.dropped()
    }
}

impl Default for PermittingSources {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "serde")]
mod wire {
    //! The wire form `{ "sources": [..], "dropped": n }`.

    use display_types::ModeSource;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{MAX_PERMITTING_SOURCES, PermittingSources};
    use crate::bounded::Bounded;

    #[derive(Serialize)]
    #[serde(rename = "PermittingSources")]
    struct Out<'a> {
        sources: &'a Bounded<ModeSource, MAX_PERMITTING_SOURCES>,
        dropped: u16,
    }

    #[derive(Deserialize)]
    #[serde(rename = "PermittingSources")]
    struct In {
        sources: Bounded<ModeSource, MAX_PERMITTING_SOURCES>,
        #[serde(default)]
        dropped: u16,
    }

    impl Serialize for PermittingSources {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            Out {
                sources: &self.sources,
                dropped: self.dropped(),
            }
            .serialize(serializer)
        }
    }

    impl<'de> Deserialize<'de> for PermittingSources {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let In {
                mut sources,
                dropped,
            } = In::deserialize(deserializer)?;
            sources.add_dropped(dropped);
            Ok(Self { sources })
        }
    }
}

#[cfg(test)]
#[path = "sources_tests.rs"]
mod tests;
