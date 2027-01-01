//! The storage of the lists a configuration holds: a `Vec` with alloc, an array of `N`
//! without, where what does not fit is counted.

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::vec::Vec;

use core::fmt;

/// Up to any number of entries with alloc, up to `N` without, in the order they were pushed.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Bounded<T, const N: usize> {
    #[cfg(any(feature = "alloc", feature = "std"))]
    items: Vec<T>,
    #[cfg(not(any(feature = "alloc", feature = "std")))]
    items: [Option<T>; N],
    #[cfg(not(any(feature = "alloc", feature = "std")))]
    len: usize,
    dropped: u16,
}

impl<T, const N: usize> Bounded<T, N> {
    pub(crate) fn new() -> Self {
        Self {
            #[cfg(any(feature = "alloc", feature = "std"))]
            items: Vec::new(),
            #[cfg(not(any(feature = "alloc", feature = "std")))]
            items: core::array::from_fn(|_| None),
            #[cfg(not(any(feature = "alloc", feature = "std")))]
            len: 0,
            dropped: 0,
        }
    }

    pub(crate) fn push(&mut self, item: T) {
        #[cfg(any(feature = "alloc", feature = "std"))]
        self.items.push(item);
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        match self.items.get_mut(self.len) {
            Some(free) => {
                *free = Some(item);
                self.len += 1;
            }
            None => self.add_dropped(1),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        #[cfg(any(feature = "alloc", feature = "std"))]
        return self.items.iter();
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        self.items[..self.len].iter().flatten()
    }

    pub(crate) fn len(&self) -> usize {
        #[cfg(any(feature = "alloc", feature = "std"))]
        return self.items.len();
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        self.len
    }

    /// Whether no entry is stored and none was dropped.
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0 && self.dropped == 0
    }

    pub(crate) fn dropped(&self) -> u16 {
        self.dropped
    }

    /// Counts `more` entries as dropped, saturating.
    // With alloc only reading a serialized list drops anything.
    #[cfg(any(not(any(feature = "alloc", feature = "std")), feature = "serde"))]
    pub(crate) fn add_dropped(&mut self, more: u16) {
        self.dropped = self.dropped.saturating_add(more);
    }

    /// The stored entries, by value.
    // Reading a serialized rejection takes them.
    #[cfg(feature = "serde")]
    pub(crate) fn into_items(self) -> impl Iterator<Item = T> {
        #[cfg(any(feature = "alloc", feature = "std"))]
        return self.items.into_iter();
        #[cfg(not(any(feature = "alloc", feature = "std")))]
        self.items.into_iter().flatten()
    }

    #[cfg(any(feature = "alloc", feature = "std"))]
    pub(crate) fn into_vec(self) -> Vec<T> {
        self.items
    }
}

impl<T: fmt::Debug, const N: usize> fmt::Debug for Bounded<T, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()?;
        match self.dropped {
            0 => Ok(()),
            dropped => write!(f, " and {dropped} dropped"),
        }
    }
}

/// The entries alone, as a sequence: the owner writes [`Bounded::dropped`] beside them.
#[cfg(feature = "serde")]
impl<T: serde::Serialize, const N: usize> serde::Serialize for Bounded<T, N> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq as _;

        let mut seq = serializer.serialize_seq(Some(self.len()))?;
        for item in self.iter() {
            seq.serialize_element(item)?;
        }
        seq.end()
    }
}

/// A sequence of any length: what does not fit is counted as dropped.
#[cfg(feature = "serde")]
impl<'de, T: serde::Deserialize<'de>, const N: usize> serde::Deserialize<'de> for Bounded<T, N> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries<T, const N: usize>(core::marker::PhantomData<T>);

        impl<'de, T: serde::Deserialize<'de>, const N: usize> serde::de::Visitor<'de> for Entries<T, N> {
            type Value = Bounded<T, N>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a sequence")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut read = Bounded::new();
                while let Some(item) = seq.next_element()? {
                    read.push(item);
                }
                Ok(read)
            }
        }

        deserializer.deserialize_seq(Entries::<T, N>(core::marker::PhantomData))
    }
}

#[cfg(test)]
#[path = "bounded_tests.rs"]
mod tests;
