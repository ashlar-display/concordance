//! The result of a constraint check: [`Warnings`] for an accepted candidate, [`Violations`]
//! for a rejected one.
//!
//! Both keep their storage private and offer the same API in every build: with `alloc`
//! they hold everything in a `Vec`; without it, [`Warnings`] holds up to [`MAX_WARNINGS`] and
//! counts the rest, and [`Violations`] holds the first violation and counts any later one.
//! `alloc` only adds methods (`into_vec`).

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::vec::Vec;

use super::MAX_WARNINGS;
use crate::bounded::Bounded;
use crate::diagnostic::{ConfigWarning, RankFacts};

/// Warnings for a candidate the engine accepted, and for the configuration made of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Warnings<W> {
    items: Bounded<W, MAX_WARNINGS>,
    facts: RankFacts,
}

impl<W> Default for Warnings<W> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W> Warnings<W> {
    /// No warnings.
    pub fn new() -> Self {
        Self {
            items: Bounded::new(),
            facts: RankFacts::empty(),
        }
    }

    /// The stored warnings, in the order they were added.
    pub fn iter(&self) -> impl Iterator<Item = &W> {
        self.items.iter()
    }

    /// The number of stored warnings.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether no warning is stored (and none was dropped).
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The number of warnings that did not fit (saturating at `u16::MAX`). Always 0 with
    /// alloc, except as read from a serialized value that states it.
    pub fn dropped(&self) -> u16 {
        self.items.dropped()
    }

    /// What ranking knows of every warning pushed, the ones that did not fit included.
    pub fn facts(&self) -> RankFacts {
        self.facts
    }

    /// The warnings as a `Vec`.
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub fn into_vec(self) -> Vec<W> {
        self.items.into_vec()
    }
}

impl<W: ConfigWarning> Warnings<W> {
    /// Adds a warning. Without alloc, a warning beyond [`MAX_WARNINGS`] is not stored but
    /// counted in [`dropped`][Self::dropped].
    pub fn push(&mut self, w: W) {
        self.facts |= w.facts();
        self.items.push(w);
    }
}

/// Violations for a candidate the engine rejected; never empty.
#[derive(Debug, Clone, PartialEq)]
pub struct Violations<V> {
    #[cfg(any(feature = "alloc", feature = "std"))]
    items: Vec<V>,
    #[cfg(not(any(feature = "alloc", feature = "std")))]
    first: V,
    dropped: u16,
    complete: bool,
}

impl<V> Violations<V> {
    /// A rejection with its first violation.
    pub fn new(first: V) -> Self {
        Self {
            #[cfg(any(feature = "alloc", feature = "std"))]
            items: alloc::vec![first],
            #[cfg(not(any(feature = "alloc", feature = "std")))]
            first,
            dropped: 0,
            complete: true,
        }
    }

    /// Adds a further violation. Without alloc only the first is stored; later ones are
    /// counted in [`dropped`][Self::dropped].
    pub fn push(&mut self, v: V) {
        #[cfg(any(feature = "alloc", feature = "std"))]
        self.items.push(v);
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        {
            let _ = v;
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    /// Marks that the engine stopped at this violation without running the remaining
    /// rules, so other violations may exist ([`is_complete`][Self::is_complete] is then
    /// `false`).
    pub fn stopped_early(mut self) -> Self {
        self.complete = false;
        self
    }

    /// The first violation.
    pub fn first(&self) -> &V {
        #[cfg(any(feature = "alloc", feature = "std"))]
        return &self.items[0];
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        &self.first
    }

    /// The first violation, by value.
    // The negotiation's summary takes it.
    #[cfg_attr(not(any(feature = "alloc", feature = "std")), allow(unused_mut))]
    pub(crate) fn into_first(mut self) -> V {
        #[cfg(any(feature = "alloc", feature = "std"))]
        return self.items.swap_remove(0);
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        self.first
    }

    /// The stored violations, in the order they were found.
    pub fn iter(&self) -> impl Iterator<Item = &V> {
        #[cfg(any(feature = "alloc", feature = "std"))]
        return self.items.iter();
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        core::iter::once(&self.first)
    }

    /// The number of stored violations (at least 1).
    pub fn len(&self) -> usize {
        #[cfg(any(feature = "alloc", feature = "std"))]
        return self.items.len();
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        1
    }

    /// Always `false`: a rejection has at least one violation.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The number of violations found but not stored (saturating). Always 0 with alloc.
    pub fn dropped(&self) -> u16 {
        self.dropped
    }

    /// Whether every rule ran, so the stored and dropped violations are all there are.
    /// `false` when the engine stopped at the first violation (the default engine without
    /// alloc does).
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// The violations as a `Vec`.
    #[cfg(any(feature = "alloc", feature = "std"))]
    pub fn into_vec(self) -> Vec<V> {
        self.items
    }
}

#[cfg(feature = "serde")]
mod wire {
    //! The wire forms `{ "warnings": [..], "dropped": n, "facts": f }` and
    //! `{ "violations": [..], "dropped": n, "complete": c }`.

    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{Violations, Warnings};
    use crate::bounded::Bounded;
    use crate::diagnostic::RankFacts;
    use crate::engine::MAX_WARNINGS;

    #[derive(Serialize)]
    #[serde(rename = "Warnings")]
    struct WarningsOut<'a, W> {
        warnings: &'a Bounded<W, MAX_WARNINGS>,
        dropped: u16,
        facts: RankFacts,
    }

    #[derive(Deserialize)]
    #[serde(rename = "Warnings")]
    struct WarningsIn<W> {
        warnings: Bounded<W, MAX_WARNINGS>,
        #[serde(default)]
        dropped: u16,
        facts: RankFacts,
    }

    impl<W: Serialize> Serialize for Warnings<W> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            WarningsOut {
                warnings: &self.items,
                dropped: self.dropped(),
                facts: self.facts,
            }
            .serialize(serializer)
        }
    }

    /// The facts are taken as written: they are those of every warning, also of the ones
    /// that are not in the list.
    impl<'de, W: Deserialize<'de>> Deserialize<'de> for Warnings<W> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let WarningsIn {
                mut warnings,
                dropped,
                facts,
            } = WarningsIn::<W>::deserialize(deserializer)?;
            warnings.add_dropped(dropped);
            Ok(Self {
                items: warnings,
                facts,
            })
        }
    }

    /// The stored violations, without a `Vec`.
    struct Stored<'a, V>(&'a Violations<V>);

    impl<V: Serialize> Serialize for Stored<'_, V> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.collect_seq(self.0.iter())
        }
    }

    #[derive(Serialize)]
    #[serde(rename = "Violations")]
    struct ViolationsOut<'a, V> {
        violations: Stored<'a, V>,
        dropped: u16,
        complete: bool,
    }

    #[derive(Deserialize)]
    #[serde(rename = "Violations")]
    struct ViolationsIn<V> {
        /// Without alloc one is stored, as the type itself does.
        violations: Bounded<V, 1>,
        #[serde(default)]
        dropped: u16,
        complete: bool,
    }

    impl<V: Serialize> Serialize for Violations<V> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            ViolationsOut {
                violations: Stored(self),
                dropped: self.dropped,
                complete: self.complete,
            }
            .serialize(serializer)
        }
    }

    impl<'de, V: Deserialize<'de>> Deserialize<'de> for Violations<V> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let ViolationsIn {
                violations,
                dropped,
                complete,
            } = ViolationsIn::<V>::deserialize(deserializer)?;
            let dropped = dropped.saturating_add(violations.dropped());
            let mut entries = violations.into_items();
            let first = entries
                .next()
                .ok_or_else(|| D::Error::custom("a rejection has at least one violation"))?;
            let mut read = Violations::new(first);
            entries.for_each(|violation| read.push(violation));
            read.dropped = read.dropped.saturating_add(dropped);
            read.complete = complete;
            Ok(read)
        }
    }
}

#[cfg(test)]
#[path = "result_tests.rs"]
mod tests;
