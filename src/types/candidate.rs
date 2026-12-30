//! Candidate configuration type used as input to the constraint engine.

use core::fmt;

use display_types::{ColorBitDepth, ColorFormat, LinkMode, PixelRepetition, VideoMode};

use crate::types::slot::VicPair;
use crate::types::{ModeSlot, SinkModes};

/// How many matching entries [`Declarations`] holds the places of.
const HELD: usize = 8;

/// How many of the matching entries can be counted as permitting a configuration: the bits of
/// the mask that says which do.
const PERMITTING_CAPACITY: u32 = u128::BITS;

/// The declarations that speak for a candidate: the entries of the sink's mode list that are
/// the mode it drives. Never empty, except as the permitting set below.
///
/// A sink can declare one mode several times (a detailed timing descriptor, a Short Video
/// Descriptor, the YCbCr 4:2:0 Video Data Block), each entry with its own
/// [`ModeSource`][display_types::ModeSource]. [`matching`][Self::matching] says which
/// entries they are. Where no entry is, the value holds the driven mode itself and
/// [`is_listed`][Self::is_listed] is `false`.
///
/// What permits a configuration is derived from the *permitting* set, which this type also
/// holds: those of the matching entries that each permit the configuration on their own. It is
/// empty where the candidate passes only with several of them together. Of the matching
/// entries, only the first 128 can be in it.
///
/// It borrows the list, and allocates nothing.
#[derive(Clone, Copy)]
pub struct Declarations<'a> {
    mode: &'a VideoMode,
    set: Set<'a>,
    /// Which of the set's entries are in this value, by their order: all, or those whose bit
    /// is set.
    only: Option<u128>,
}

#[derive(Clone, Copy)]
enum Set<'a> {
    /// The mode by itself: declared once, or not listed.
    Own { listed: bool },
    /// The entries of a list that match.
    Matching(Matching<'a>),
}

#[derive(Clone, Copy)]
struct Matching<'a> {
    modes: SinkModes<'a>,
    slots: Option<&'a [ModeSlot]>,
    one_mode: &'a (dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    /// The VICs of the driven mode.
    vics: VicPair,
    /// The places of the matching entries, in the list's order, where there are at most
    /// [`HELD`].
    held: [usize; HELD],
    /// How many entries match; with more than [`HELD`], the list is scanned again.
    count: usize,
}

impl Matching<'_> {
    /// Whether `entry`, at `position` in the list, is the driven mode `mode`.
    fn matches(&self, mode: &VideoMode, position: usize, entry: &VideoMode) -> bool {
        let same_vic = || {
            let slot = self.slots.and_then(|slots| slots.get(position));
            entry.is_stereo() == mode.is_stereo() && VicPair::of_slot(slot, entry).meets(self.vics)
        };
        entry == mode || same_vic() || (self.one_mode)(entry, mode)
    }
}

impl<'a> Declarations<'a> {
    /// A mode declared once: listed.
    pub fn of(mode: &'a VideoMode) -> Self {
        Self {
            mode,
            set: Set::Own { listed: true },
            only: None,
        }
    }

    /// The entries of `modes` that are `mode`, in the list's order: those equal to it, those
    /// `one_mode` calls one mode with it, and those of the same VIC with the same stereo
    /// signalling. Two modes are of the same VIC where their VICs or the other members of
    /// their aspect pairs meet, so a mode that states no aspect is listed by a 16:9 entry.
    ///
    /// `slots` are those an enumerator's
    /// [`group`][crate::enumerator::CandidateEnumerator::group] filled for `modes`, which
    /// hold each entry's VIC; without them each is looked up. Slots of another list give
    /// wrong entries and never a panic.
    ///
    /// ```
    /// use concordance::{Declarations, SinkModes};
    /// use display_types::cea861::vic_to_mode;
    ///
    /// let listed = [vic_to_mode(16).unwrap()];
    /// let driven = vic_to_mode(4).unwrap();
    /// let same = |a: &_, b: &_| a == b;
    /// let found = Declarations::matching(SinkModes::listed(&listed), None, &driven, &same);
    /// assert!(!found.is_listed());
    /// assert!(found.iter().eq([&driven]));
    /// ```
    pub fn matching(
        modes: SinkModes<'a>,
        slots: Option<&'a [ModeSlot]>,
        mode: &'a VideoMode,
        one_mode: &'a (dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    ) -> Self {
        let mut matching = Matching {
            modes,
            slots,
            one_mode,
            vics: VicPair::of(mode),
            held: [0; HELD],
            count: 0,
        };
        for (position, entry) in modes.iter().enumerate() {
            if matching.matches(mode, position, entry) {
                if let Some(held) = matching.held.get_mut(matching.count) {
                    *held = position;
                }
                matching.count += 1;
            }
        }
        let set = if matching.count == 0 {
            Set::Own { listed: false }
        } else {
            Set::Matching(matching)
        };
        Self {
            mode,
            set,
            only: None,
        }
    }

    // The negotiator needs `alloc`, and builds the set.
    #[cfg(any(feature = "alloc", feature = "std", test))]
    /// The permitting form of this set: the entries whose bit in `mask` is set, the lowest
    /// bit being the first entry. Listed or not as this one is.
    pub(crate) fn restricted(mut self, mask: u128) -> Self {
        self.only = Some(mask);
        self
    }

    /// The bit of the permitting mask that stands for the entry at `position` in the set, if
    /// there is one.
    pub(crate) fn mask_bit(position: usize) -> Option<u128> {
        let position = u32::try_from(position).ok()?;
        (position < PERMITTING_CAPACITY).then(|| 1 << position)
    }

    /// The declarations, in the sink's list order; the mode itself where the sink does not
    /// list it.
    pub fn iter(&self) -> impl Iterator<Item = &'a VideoMode> + Clone + '_ {
        let mode: &'a VideoMode = self.mode;
        let only = self.only;
        let (own, matching) = match &self.set {
            Set::Own { .. } => (Some(mode), None),
            Set::Matching(matching) => (None, Some(matching)),
        };
        own.into_iter()
            .chain(matching.into_iter().flat_map(move |matching| {
                let held = matching.held.get(..matching.count);
                // Nothing matches past the last entry held.
                let end = held
                    .and_then(<[usize]>::last)
                    .map_or(usize::MAX, |&last| last + 1);
                matching
                    .modes
                    .iter()
                    .enumerate()
                    .take(end)
                    .filter(move |&(position, entry)| match held {
                        Some(held) => held.contains(&position),
                        None => matching.matches(mode, position, entry),
                    })
                    .map(|(_, entry)| entry)
            }))
            .enumerate()
            .filter(move |&(at, _)| {
                only.is_none_or(|mask| Self::mask_bit(at).is_some_and(|bit| mask & bit != 0))
            })
            .map(|(_, entry)| entry)
    }

    /// Whether the sink lists the mode.
    pub fn is_listed(&self) -> bool {
        !matches!(self.set, Set::Own { listed: false })
    }
}

/// The same entries in the same order, listed or not alike.
impl PartialEq for Declarations<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.is_listed() == other.is_listed() && self.iter().eq(other.iter())
    }
}

impl fmt::Debug for Declarations<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.is_listed() {
            f.write_str("unlisted ")?;
        }
        f.debug_list().entries(self.iter()).finish()
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Declarations<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

/// A specific configuration candidate to be evaluated by the constraint engine.
///
/// Produced by the [`CandidateEnumerator`][crate::enumerator::CandidateEnumerator] during
/// full pipeline runs, or supplied directly by the caller to [`is_config_viable`][crate::is_config_viable].
///
/// Borrows the [`VideoMode`] from the sink's mode list rather than owning a copy —
/// most candidates are rejected, so deferring the copy to acceptance time (in
#[cfg_attr(
    any(feature = "alloc", feature = "std"),
    doc = " [`NegotiatedConfig`][crate::output::config::NegotiatedConfig]) avoids redundant"
)]
#[cfg_attr(
    not(any(feature = "alloc", feature = "std")),
    doc = " `NegotiatedConfig`) avoids redundant"
)]
/// allocation. Pixel clock information is accessed via `config.mode.pixel_clock_khz`.
///
/// # Serde
///
/// Only `Serialize` is derived (behind the `serde` feature flag). Deserialization is not
/// supported for borrowed types; construct `CandidateConfig` programmatically.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateConfig<'a> {
    /// The video mode being evaluated: the timing that would be driven.
    pub mode: &'a VideoMode,

    /// What the sink declared, being judged: every entry of its list that is
    /// [`mode`][Self::mode] ([`Declarations::matching`]). The negotiator and
    /// [`is_config_viable`][crate::is_config_viable] set it, whatever an enumerator or a
    /// caller put here; a caller of an engine alone sets it itself. While the pipeline
    /// works out which of them permit an accepted configuration, it checks each alone:
    /// `declarations` then holds that one, and `mode` is still the timing to be driven. A
    /// rule reads `mode` for what is sent on the link and `declarations` for what the
    /// display said.
    pub declarations: Declarations<'a>,

    /// Color encoding format.
    pub color_encoding: ColorFormat,

    /// Color bit depth per channel.
    pub bit_depth: ColorBitDepth,

    /// The link: TMDS, or FRL at a rate, with or without compression.
    pub link: LinkMode,

    /// The extra copies of each pixel that widening [`mode`][Self::mode] to the form the link
    /// carries added, which the mode does not show afterwards; `None` for a mode that was not
    /// widened.
    ///
    /// Where the negotiator, its `check` and `resolve`, or
    /// [`is_config_viable`][crate::is_config_viable] widen a mode, they set it on their own
    /// copy of the candidate, for the engine and the resolver to read; a candidate the caller
    /// holds is not changed. A caller fills it in where it widened the mode itself before the
    /// call: nothing else then knows the number. Where no repetition is asked for, the
    /// configuration of [`DefaultResolver`][crate::DefaultResolver] states this many where
    /// that is more than the fewest the mode's VIC allows; a requested repetition takes its
    /// place.
    pub widened_repetition: Option<PixelRepetition>,
}

impl<'a> CandidateConfig<'a> {
    /// Constructs a `CandidateConfig` for a mode declared once:
    /// [`declarations`][Self::declarations] is [`Declarations::of`] the mode.
    /// [`is_config_viable`][crate::is_config_viable] replaces it with the sink's entries. For
    /// an engine checking on its own, set it to [`Declarations::matching`] the sink's list.
    pub fn new(
        mode: &'a VideoMode,
        color_encoding: ColorFormat,
        bit_depth: ColorBitDepth,
        link: LinkMode,
    ) -> Self {
        Self {
            mode,
            declarations: Declarations::of(mode),
            color_encoding,
            bit_depth,
            link,
            widened_repetition: None,
        }
    }

    /// Whether `declaration` says anything about the signal [`mode`][Self::mode] drives:
    /// one without a timing says nothing about a driven timing.
    pub(crate) fn describes_signal(&self, declaration: &VideoMode) -> bool {
        self.mode.pixel_clock_khz.is_none() || declaration.pixel_clock_khz.is_some()
    }

    /// The declarations that decide what the sink takes: those describing the signal the
    /// candidate drives, or all of them if none does.
    pub(crate) fn deciding(&self) -> impl Iterator<Item = &'a VideoMode> + Clone + '_ {
        let any = self
            .declarations
            .iter()
            .any(|declaration| self.describes_signal(declaration));
        self.declarations
            .iter()
            .filter(move |&declaration| !any || self.describes_signal(declaration))
    }
}

#[cfg(test)]
#[path = "candidate_tests.rs"]
mod tests;
