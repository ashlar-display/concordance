//! The storage a caller lends for a sink's declarations: one slot for each.

use display_types::cea861::mode_to_vic;
use display_types::{GroupSlot, GroupStorage, ModeMatch, VideoMode, group_modes};

use crate::types::SinkModes;

/// What is kept for one declaration of a sink's mode list: its group, and the VICs its timing
/// is.
///
/// A [`CandidateEnumerator`][crate::enumerator::CandidateEnumerator] fills one slot for each
/// declaration, in the list's order. The contents are private: a slot is only storage.
///
/// ```
/// use concordance::ModeSlot;
///
/// let slots = [ModeSlot::EMPTY; 64];
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeSlot {
    group: GroupSlot,
    vics: VicPair,
}

impl ModeSlot {
    /// An unused slot, to fill storage with.
    pub const EMPTY: Self = Self {
        group: GroupSlot::EMPTY,
        vics: VicPair::NONE,
    };
}

impl Default for ModeSlot {
    fn default() -> Self {
        Self::EMPTY
    }
}

/// A list of declarations has more entries than there are slots for it.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{needed} mode slots needed")]
pub struct SlotsTooSmall {
    /// How many slots the list needs: one for each of its entries.
    pub needed: usize,
}

impl SlotsTooSmall {
    /// The error of a list that needs `needed` slots, for an enumerator's own
    /// [`group`][crate::enumerator::CandidateEnumerator::group].
    pub const fn new(needed: usize) -> Self {
        Self { needed }
    }
}

/// The VIC that carries a mode's timing and the other member of its aspect pair, 0 where
/// there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VicPair {
    vic: u8,
    pair: u8,
}

impl VicPair {
    /// The pair of a mode no VIC carries.
    pub(crate) const NONE: Self = Self { vic: 0, pair: 0 };

    /// The VICs of `mode`'s timing, as it would be sent: an interlace reading that the
    /// decoder assumed is taken as it is.
    pub(crate) fn of(mode: &VideoMode) -> Self {
        let found = if mode.interlace_reading.is_some() {
            let mut as_read = mode.clone();
            as_read.interlace_reading = None;
            mode_to_vic(&as_read)
        } else {
            mode_to_vic(mode)
        };
        found.map_or(Self::NONE, |found| Self {
            vic: found.vic,
            pair: found.pair.unwrap_or(0),
        })
    }

    /// The pair of `declaration`, as its slot holds it; looked up where there is no slot or
    /// it was never filled.
    pub(crate) fn of_slot(slot: Option<&ModeSlot>, declaration: &VideoMode) -> Self {
        match slot {
            Some(slot) if *slot != ModeSlot::EMPTY => slot.vics,
            _ => Self::of(declaration),
        }
    }

    /// The VIC that carries the timing, 0 where there is none.
    pub(crate) fn vic(self) -> u8 {
        self.vic
    }

    /// The VIC and the other member of its aspect pair, 0 where there is none.
    pub(crate) fn vics(self) -> [u8; 2] {
        [self.vic, self.pair]
    }

    /// Whether the two modes are of one VIC. A VIC's pair names it back, so one side's VIC
    /// is enough to ask for.
    pub(crate) fn meets(self, other: Self) -> bool {
        self.vic != 0 && (self.vic == other.vic || self.vic == other.pair)
    }
}

/// The group slots of a list of [`ModeSlot`]s, to group into.
struct Filling<'a>(&'a mut [ModeSlot]);

impl GroupStorage for Filling<'_> {
    fn slot_count(&self) -> usize {
        self.0.len()
    }

    fn slot(&self, position: usize) -> GroupSlot {
        self.0[position].group
    }

    fn set_slot(&mut self, position: usize, slot: GroupSlot) {
        self.0[position].group = slot;
    }
}

/// The group slots of a list of [`ModeSlot`]s, to read a grouping back from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Filled<'a>(pub(crate) &'a [ModeSlot]);

impl GroupStorage for Filled<'_> {
    fn slot_count(&self) -> usize {
        self.0.len()
    }

    fn slot(&self, position: usize) -> GroupSlot {
        self.0[position].group
    }

    /// Reading a grouping back stores nothing.
    fn set_slot(&mut self, _: usize, _: GroupSlot) {}
}

/// Fills `slots` for the declarations `modes`, grouped by `rule`. With fewer slots than
/// declarations nothing is written.
pub(crate) fn fill<M: ModeMatch + ?Sized>(
    modes: SinkModes<'_>,
    slots: &mut [ModeSlot],
    rule: &M,
) -> Result<(), SlotsTooSmall> {
    let needed = modes.len();
    if slots.len() < needed {
        return Err(SlotsTooSmall { needed });
    }
    for (slot, mode) in slots.iter_mut().zip(modes.iter()) {
        slot.vics = VicPair::of(mode);
    }
    group_modes(modes.iter(), rule, Filling(slots));
    Ok(())
}

#[cfg(test)]
#[path = "slot_tests.rs"]
mod tests;
