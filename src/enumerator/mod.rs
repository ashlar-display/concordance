//! Candidate enumerator trait and implementations.

mod same_timing;

pub use same_timing::SameTiming;

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::{sync::Arc, vec::Vec};

use display_types::cea861::HdmiForumFrl;
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorFormat, DetailOrder, DscConfig, FrlRate, LinkMode,
    MatchKind, ModeGroups, ModeMatch, ModeMatchExt, ModeOrder, OrderKind, VideoMode,
};

use crate::types::slot::{Filled, fill};
use crate::types::{CandidateConfig, Declarations, Inputs, ModeSlot, SinkModes, SlotsTooSmall};

/// Generates all candidate configurations from the intersection of capabilities.
///
/// Completely policy-free: produces candidates without pre-filtering based on
/// perceived usefulness. No candidate is dropped at enumeration time — rejection
/// happens only in the constraint engine. Equivalent candidates are deduplicated
/// by the pipeline before ranking.
///
/// A sink's list holds one entry per declaration, so one timing can be in it several times.
/// The enumerator says which entries are one mode, and works on storage the caller lends: one
/// [`ModeSlot`] for each entry of the list. [`group`][Self::group] fills the slots, and
/// [`enumerate`][Self::enumerate] reads them.
///
/// Custom enumerators can restrict or expand the candidate set (e.g. to limit
/// enumeration to a specific resolution list on embedded targets) without altering
/// constraint or ranking logic.
pub trait CandidateEnumerator {
    /// Iterator type yielding candidate configurations, those of one mode together.
    type Iter<'a>: Iterator<Item = CandidateConfig<'a>> + Clone
    where
        Self: 'a;

    /// Fills `slots`, one for each of `modes`, in their order. The default leaves every entry
    /// by itself.
    ///
    /// # Errors
    ///
    /// [`SlotsTooSmall`] where there are fewer slots than modes, and only then. Nothing is
    /// written.
    fn group(&self, modes: SinkModes<'_>, slots: &mut [ModeSlot]) -> Result<(), SlotsTooSmall> {
        fill(modes, slots, &|_: &VideoMode, _: &VideoMode| Some(()))
    }

    /// The rule and order this enumerator groups a sink's declarations by, for the trace;
    /// `None`, the default, for an enumerator that does not group.
    fn grouping(&self) -> Option<(MatchKind, OrderKind)> {
        None
    }

    /// Whether `a` and `b` are one mode: the grouping rule. The default is [`SameTiming`].
    fn one_mode(&self, a: &VideoMode, b: &VideoMode) -> bool {
        SameTiming.same(a, b)
    }

    /// Enumerates all candidate configurations from the given inputs.
    ///
    /// `slots` are those [`group`][Self::group] filled for `inputs.sink.modes`. Slots filled
    /// for another list, or never filled, give wrong groups or none, and never a panic.
    fn enumerate<'a>(&'a self, inputs: Inputs<'a>, slots: &'a [ModeSlot]) -> Self::Iter<'a>;
}

/// What the iterator's mode dimension walks.
#[derive(Debug, Clone)]
enum Modes<'a> {
    /// Each entry of a list, declared once.
    Slice(&'a [VideoMode]),
    /// Each group of a sink's list: the entry that is driven, with the group's declarations.
    Grouped(Grouped<'a>),
}

/// The groups of a sink's list, read from the slots that hold them.
#[derive(Clone, Copy)]
struct Grouped<'a> {
    modes: SinkModes<'a>,
    slots: &'a [ModeSlot],
    order: &'a dyn ModeOrder,
    /// What `group_modes` recorded.
    rule: MatchKind,
    /// Whether a stereo entry may be driven where its group has one that is not.
    stereo: bool,
}

impl core::fmt::Debug for Grouped<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Grouped")
            .field("modes", &self.modes)
            .field("slots", &self.slots)
            .field("order", &self.order.kind())
            .field("rule", &self.rule)
            .field("stereo", &self.stereo)
            .finish()
    }
}

impl<'a> Grouped<'a> {
    fn groups(
        &self,
    ) -> ModeGroups<impl Iterator<Item = &'a VideoMode> + Clone + use<'a>, Filled<'a>> {
        ModeGroups::from_filled(self.modes.iter(), Filled(self.slots), self.rule)
    }

    /// The number of groups. A list longer than the slots, or than a group slot can index,
    /// has each entry past them for a group of its own.
    fn len(&self) -> usize {
        let groups = self.groups();
        groups.len() + groups.ungrouped()
    }

    /// The group at `index`, if there is one: the entry to drive and the declarations.
    fn get(&self, index: usize) -> Option<(&'a VideoMode, Declarations<'a>)> {
        let groups = self.groups();
        if let Some(group) = groups.iter().nth(index) {
            let driven = self.driven(group.members())?;
            return Some((driven, declarations(driven, group.members())));
        }
        let past = index - groups.len();
        let mode = self.modes.iter().nth(groups.grouped() + past)?;
        Some((mode, Declarations::of(mode)))
    }

    /// The first of `members` by the order; for a source that does not signal 3D, the first
    /// of those that are not stereo, if there is one.
    fn driven(
        &self,
        members: impl Iterator<Item = &'a VideoMode> + Clone,
    ) -> Option<&'a VideoMode> {
        let plain = !self.stereo && members.clone().any(|mode| !mode.is_stereo());
        members
            .filter(|mode| !plain || !mode.is_stereo())
            // `min_by` keeps the first of those the order ranks alike.
            .min_by(|a, b| self.order.cmp(a, b))
    }
}

/// The declarations of one group.
#[cfg(any(feature = "alloc", feature = "std"))]
fn declarations<'a>(
    driven: &'a VideoMode,
    members: impl Iterator<Item = &'a VideoMode>,
) -> Declarations<'a> {
    let members: Arc<[&'a VideoMode]> = members.collect::<Vec<_>>().into();
    Declarations::group(members).unwrap_or_else(|| Declarations::of(driven))
}

#[cfg(not(any(feature = "alloc", feature = "std")))]
fn declarations<'a>(
    driven: &'a VideoMode,
    _: impl Iterator<Item = &'a VideoMode>,
) -> Declarations<'a> {
    Declarations::of(driven)
}

impl<'a> Modes<'a> {
    fn len(&self) -> usize {
        match self {
            Self::Slice(modes) => modes.len(),
            Self::Grouped(groups) => groups.len(),
        }
    }

    /// The mode at `index`, with its declarations.
    fn get(&self, index: usize) -> Option<(&'a VideoMode, Declarations<'a>)> {
        match self {
            Self::Slice(modes) => {
                let mode = modes.get(index)?;
                Some((mode, Declarations::of(mode)))
            }
            Self::Grouped(groups) => groups.get(index),
        }
    }
}

/// The most links a candidate can be sent on: each FRL rate uncompressed and compressed,
/// and TMDS.
const LINKS: usize = 13;

/// Lazy iterator over the Cartesian product of modes × encodings × depths × links.
///
/// Advances like an odometer: the rightmost (innermost) dimension changes fastest.
/// The state is held inline, and the groups are read from the caller's slots.
#[derive(Debug, Clone)]
pub struct EnumeratorIter<'a> {
    modes: Modes<'a>,
    mode_count: usize,
    /// The mode at `mode_idx`, with its declarations.
    current: Option<(&'a VideoMode, Declarations<'a>)>,
    encodings: [ColorFormat; 4],
    enc_len: usize,
    depths: [[ColorBitDepth; 4]; 4],
    dep_lens: [usize; 4],
    links: [LinkMode; LINKS],
    link_len: usize,

    mode_idx: usize,
    enc_idx: usize,
    dep_idx: usize,
    link_idx: usize,
}

impl<'a> EnumeratorIter<'a> {
    /// Returns the number of candidates not yet yielded.
    fn remaining(&self) -> usize {
        if self.mode_idx >= self.mode_count {
            return 0;
        }
        let link_rem = self.link_len - self.link_idx;
        let dep_rem = (self.dep_lens[self.enc_idx] - self.dep_idx - 1) * self.link_len;
        let enc_rem: usize = (self.enc_idx + 1..self.enc_len)
            .map(|e| self.dep_lens[e] * self.link_len)
            .sum();
        let per_mode: usize = (0..self.enc_len)
            .map(|e| self.dep_lens[e] * self.link_len)
            .sum();
        let mode_rem = (self.mode_count - self.mode_idx - 1) * per_mode;
        link_rem + dep_rem + enc_rem + mode_rem
    }
}

impl<'a> Iterator for EnumeratorIter<'a> {
    type Item = CandidateConfig<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.mode_idx >= self.mode_count {
            return None;
        }

        let (mode, declarations) = self.current.clone()?;
        let candidate = CandidateConfig {
            mode,
            declarations,
            color_encoding: self.encodings[self.enc_idx],
            bit_depth: self.depths[self.enc_idx][self.dep_idx],
            link: self.links[self.link_idx],
        };

        // Advance odometer, innermost (link) first.
        self.link_idx += 1;
        if self.link_idx < self.link_len {
            return Some(candidate);
        }
        self.link_idx = 0;

        self.dep_idx += 1;
        if self.dep_idx < self.dep_lens[self.enc_idx] {
            return Some(candidate);
        }
        self.dep_idx = 0;

        self.enc_idx += 1;
        if self.enc_idx < self.enc_len {
            return Some(candidate);
        }
        self.enc_idx = 0;

        self.mode_idx += 1;
        self.current = self.modes.get(self.mode_idx);
        Some(candidate)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.remaining();
        (n, Some(n))
    }
}

impl ExactSizeIterator for EnumeratorIter<'_> {}

/// Constructs an [`EnumeratorIter`] from the modes to walk and the inputs.
fn build_iter<'a>(modes: Modes<'a>, inputs: Inputs<'_>) -> EnumeratorIter<'a> {
    let Inputs {
        sink,
        source,
        cable,
        ..
    } = inputs;

    const ALL_FORMATS: [ColorFormat; 4] = [
        ColorFormat::Rgb444,
        ColorFormat::YCbCr444,
        ColorFormat::YCbCr422,
        ColorFormat::YCbCr420,
    ];
    const ALL_DEPTHS: [ColorBitDepth; 4] = [
        ColorBitDepth::Depth8,
        ColorBitDepth::Depth10,
        ColorBitDepth::Depth12,
        ColorBitDepth::Depth16,
    ];
    const ALL_FRL_DESC: [FrlRate; 6] = [
        FrlRate::Rate12Gbps4Lanes,
        FrlRate::Rate10Gbps4Lanes,
        FrlRate::Rate8Gbps4Lanes,
        FrlRate::Rate6Gbps4Lanes,
        FrlRate::Rate6Gbps3Lanes,
        FrlRate::Rate3Gbps3Lanes,
    ];

    // Color encodings: include those that have at least one depth in ALL_DEPTHS.
    let mut encodings = [ColorFormat::Rgb444; 4];
    let mut enc_len = 0usize;
    for &fmt in &ALL_FORMATS {
        let supported = sink.color_capabilities.for_format(fmt);
        if ALL_DEPTHS.iter().any(|&d| supported.supports(d)) {
            encodings[enc_len] = fmt;
            enc_len += 1;
        }
    }

    // Bit depths per encoding.
    let mut depths = [[ColorBitDepth::Depth8; 4]; 4];
    let mut dep_lens = [0usize; 4];
    for i in 0..enc_len {
        // How deep a sink takes 4:2:2 is for the engine to say: every depth it can have is
        // offered.
        let supported = if encodings[i] == ColorFormat::YCbCr422 {
            ColorBitDepths::BPC_8
                .with(ColorBitDepth::Depth10)
                .with(ColorBitDepth::Depth12)
        } else {
            sink.color_capabilities.for_format(encodings[i])
        };
        let mut d = 0usize;
        for &depth in &ALL_DEPTHS {
            if supported.supports(depth) {
                depths[i][d] = depth;
                d += 1;
            }
        }
        dep_lens[i] = d;
    }

    // DSC: compressed links only when the sink supports DSC 1.2 and the source does, or its
    // DSC is unknown.
    let dsc_supported = source.may_compress()
        && sink
            .forum
            .as_ref()
            .is_some_and(|hf| hf.dsc.as_ref().is_some_and(|d| d.dsc_1p2));

    // Links: FRL at the highest qualifying rate first, each uncompressed and then
    // compressed; TMDS last and always.
    let sink_frl_ceil = sink
        .forum
        .as_ref()
        .map_or(HdmiForumFrl::NotSupported, |hf| hf.max_frl_rate);
    let mut effective_ceil = sink_frl_ceil.min(cable.max_frl_rate);
    if let Some(source_ceil) = source.max_frl_rate.known() {
        effective_ceil = effective_ceil.min(source_ceil);
    }
    let mut links = [LinkMode::Tmds; LINKS];
    let mut link_len = 0usize;
    for &rate in &ALL_FRL_DESC {
        if HdmiForumFrl::from(rate) <= effective_ceil {
            links[link_len] = LinkMode::Frl { rate, dsc: None };
            link_len += 1;
            if dsc_supported {
                links[link_len] = LinkMode::Frl {
                    rate,
                    dsc: Some(DscConfig::new()),
                };
                link_len += 1;
            }
        }
    }
    // TMDS, which `links` holds from the start.
    link_len += 1;

    // If no usable encoding exists, set the exhausted sentinel immediately.
    let mode_count = modes.len();
    let mode_idx = if enc_len == 0 { mode_count } else { 0 };
    let current = modes.get(mode_idx);

    EnumeratorIter {
        modes,
        mode_count,
        current,
        encodings,
        enc_len,
        depths,
        dep_lens,
        links,
        link_len,
        mode_idx,
        enc_idx: 0,
        dep_idx: 0,
        link_idx: 0,
    }
}

/// Candidate enumerator backed by a caller-supplied mode slice.
///
/// Each entry of the slice is a candidate mode: nothing is grouped, and no slot is read.
///
/// The caller provides the mode list at construction time. This is the right
/// choice for embedded targets and for tests that want a controlled mode set.
///
/// ```
/// # use concordance::enumerator::SliceEnumerator;
/// # use display_types::VideoMode;
/// # let modes: &[VideoMode] = &[];
/// let enumerator = SliceEnumerator::new(modes);
/// ```
#[derive(Debug)]
pub struct SliceEnumerator<'modes> {
    modes: &'modes [VideoMode],
}

impl<'modes> SliceEnumerator<'modes> {
    /// Creates a new enumerator over the given mode slice.
    pub fn new(modes: &'modes [VideoMode]) -> Self {
        Self { modes }
    }
}

impl<'modes> CandidateEnumerator for SliceEnumerator<'modes> {
    type Iter<'a>
        = EnumeratorIter<'a>
    where
        Self: 'a;

    fn enumerate<'a>(&'a self, inputs: Inputs<'a>, _: &'a [ModeSlot]) -> Self::Iter<'a> {
        build_iter(Modes::Slice(self.modes), inputs)
    }
}

/// Default candidate enumerator.
///
/// Groups the sink's declarations into modes and generates the full Cartesian product of
/// those modes, color encodings, bit depths, and FRL tiers implied by the inputs.
///
/// Entries the rule `M` calls the same mode are one candidate mode: the entry that comes
/// first by the order `O` is the one driven. For a source whose
/// [`stereo`][crate::SourceCapabilities::stereo] is `false`, it is the first by that order
/// among the entries that are not stereo, if there is one. The defaults are [`SameTiming`]
/// and [`DetailOrder`], which drives the entry with the most timing detail; a rule that never
/// matches gives one candidate per declaration.
/// [`ExactTiming`][display_types::ExactTiming] keeps apart what `SameTiming` joins: a mode
/// listed in both its forms, and two that differ in nothing but the stated rate.
///
/// It holds no list of modes: [`group`][CandidateEnumerator::group] leaves the groups in the
/// caller's slots, and the iterator reads them there. A list longer than
/// [`GroupSlot::MAX_CAPACITY`][display_types::GroupSlot::MAX_CAPACITY] has the entries past
/// it for one candidate each.
///
/// ```
/// use concordance::enumerator::{CandidateEnumerator, DefaultEnumerator};
/// use concordance::{CableCapabilities, Inputs, ModeSlot, SinkCapabilities, SinkModes};
/// use concordance::{SlotsTooSmall, SourceCapabilities};
/// use display_types::cea861::vic_to_mode;
/// use display_types::{ColorCapabilities, ColorBitDepths, SinkInterface};
///
/// let listed = [vic_to_mode(16), vic_to_mode(16), vic_to_mode(4)];
/// let mut colors = ColorCapabilities::new();
/// colors.rgb444 = ColorBitDepths::BPC_8;
/// let sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::slots(&listed))
///     .with_color_capabilities(colors);
/// let source = SourceCapabilities::unknown();
/// let cable = CableCapabilities::unconstrained();
///
/// let enumerator = DefaultEnumerator::default();
/// let mut slots = [ModeSlot::EMPTY; 32];
/// enumerator.group(sink.modes, &mut slots)?;
/// let inputs = Inputs::new(&sink, &source, &cable);
/// // Two modes, each in RGB at 8 bits on TMDS.
/// assert_eq!(enumerator.enumerate(inputs, &slots).count(), 2);
/// # Ok::<(), SlotsTooSmall>(())
/// ```
#[derive(Debug, Clone)]
pub struct DefaultEnumerator<M = SameTiming, O = DetailOrder> {
    rule: M,
    order: O,
}

impl Default for DefaultEnumerator {
    fn default() -> Self {
        Self::new(SameTiming, DetailOrder)
    }
}

impl<M: ModeMatch, O: ModeOrder> DefaultEnumerator<M, O> {
    /// Creates an enumerator that groups by `rule` and drives each group's first entry by
    /// `order`.
    pub fn new(rule: M, order: O) -> Self {
        Self { rule, order }
    }
}

impl<M: ModeMatch, O: ModeOrder> CandidateEnumerator for DefaultEnumerator<M, O> {
    type Iter<'a>
        = EnumeratorIter<'a>
    where
        Self: 'a;

    fn group(&self, modes: SinkModes<'_>, slots: &mut [ModeSlot]) -> Result<(), SlotsTooSmall> {
        fill(modes, slots, &self.rule)
    }

    fn grouping(&self) -> Option<(MatchKind, OrderKind)> {
        Some((self.rule.kind(), self.order.kind()))
    }

    fn one_mode(&self, a: &VideoMode, b: &VideoMode) -> bool {
        self.rule.same(a, b)
    }

    fn enumerate<'a>(&'a self, inputs: Inputs<'a>, slots: &'a [ModeSlot]) -> Self::Iter<'a> {
        let groups = Grouped {
            modes: inputs.sink.modes,
            slots,
            order: &self.order,
            rule: self.rule.kind(),
            stereo: inputs.source.stereo,
        };
        build_iter(Modes::Grouped(groups), inputs)
    }
}

#[cfg(test)]
mod tests;
