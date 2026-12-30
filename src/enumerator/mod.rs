//! Candidate enumerator trait and implementations.

mod same_timing;

pub use same_timing::SameTiming;

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::{sync::Arc, vec, vec::Vec};

use display_types::cea861::HdmiForumFrl;
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorFormat, DscConfig, FrlRate, LinkMode, VideoMode,
};
#[cfg(any(feature = "alloc", feature = "std"))]
use display_types::{
    DetailOrder, GroupSlot, MatchKind, ModeMatch, ModeOrder, OrderKind, group_modes,
};

#[cfg(any(feature = "alloc", feature = "std"))]
use crate::types::SinkModes;
use crate::types::{CandidateConfig, Declarations, Inputs};

/// Generates all candidate configurations from the intersection of capabilities.
///
/// Completely policy-free: produces candidates without pre-filtering based on
/// perceived usefulness. No candidate is dropped at enumeration time — rejection
/// happens only in the constraint engine. Equivalent candidates are deduplicated
/// by the pipeline before ranking.
///
/// Custom enumerators can restrict or expand the candidate set (e.g. to limit
/// enumeration to a specific resolution list on embedded targets) without altering
/// constraint or ranking logic.
pub trait CandidateEnumerator {
    /// Iterator type yielding candidate configurations.
    type Iter<'a>: Iterator<Item = CandidateConfig<'a>>
    where
        Self: 'a;

    /// Enumerates all candidate configurations from the given inputs.
    fn enumerate<'a>(&'a self, inputs: Inputs<'a>) -> Self::Iter<'a>;

    /// The rule and order this enumerator groups a sink's declarations by, for the trace;
    /// `None`, the default, for an enumerator that does not group.
    #[cfg(any(feature = "alloc", feature = "std"))]
    fn grouping(&self) -> Option<(MatchKind, OrderKind)> {
        None
    }
}

/// What the iterator's mode dimension walks.
#[derive(Debug)]
enum Modes<'a> {
    /// Each entry of a list, declared once.
    Slice(&'a [VideoMode]),
    /// Each group of a list: its representative and its declarations.
    #[cfg(any(feature = "alloc", feature = "std"))]
    Grouped(Vec<(&'a VideoMode, Declarations<'a>)>),
}

impl<'a> Modes<'a> {
    fn len(&self) -> usize {
        match self {
            Self::Slice(modes) => modes.len(),
            #[cfg(any(feature = "alloc", feature = "std"))]
            Self::Grouped(groups) => groups.len(),
        }
    }

    /// The mode at `index`, which is below [`len`][Self::len], with its declarations.
    fn get(&self, index: usize) -> (&'a VideoMode, Declarations<'a>) {
        match self {
            Self::Slice(modes) => (&modes[index], Declarations::of(&modes[index])),
            #[cfg(any(feature = "alloc", feature = "std"))]
            Self::Grouped(groups) => groups[index].clone(),
        }
    }
}

/// The most links a candidate can be sent on: each FRL rate uncompressed and compressed,
/// and TMDS.
const LINKS: usize = 13;

/// Lazy iterator over the Cartesian product of modes × encodings × depths × links.
///
/// Advances like an odometer: the rightmost (innermost) dimension changes fastest.
/// All state is stored inline — no heap allocation.
#[derive(Debug)]
pub struct EnumeratorIter<'a> {
    modes: Modes<'a>,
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
        if self.mode_idx >= self.modes.len() {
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
        let mode_rem = (self.modes.len() - self.mode_idx - 1) * per_mode;
        link_rem + dep_rem + enc_rem + mode_rem
    }
}

impl<'a> Iterator for EnumeratorIter<'a> {
    type Item = CandidateConfig<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.mode_idx >= self.modes.len() {
            return None;
        }

        let (mode, declarations) = self.modes.get(self.mode_idx);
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
    let mode_idx = if enc_len == 0 { modes.len() } else { 0 };

    EnumeratorIter {
        modes,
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

    fn enumerate<'a>(&'a self, inputs: Inputs<'a>) -> Self::Iter<'a> {
        build_iter(Modes::Slice(self.modes), inputs)
    }
}

/// Default candidate enumerator.
///
/// Groups the sink's declarations into modes and generates the full Cartesian product of
/// those modes, color encodings, bit depths, and FRL tiers implied by the inputs.
///
/// A sink's list holds one entry per declaration, so one timing can be in it several times.
/// Entries the rule `M` calls the same mode are one candidate mode: the entry that comes
/// first by the order `O` is the one driven, and the candidate carries them all
/// ([`CandidateConfig::declarations`]). The defaults are [`SameTiming`] and
/// [`DetailOrder`], which drives the entry with the most timing detail; a rule that never
/// matches gives one candidate per declaration.
/// [`ExactTiming`][display_types::ExactTiming] keeps apart what `SameTiming` joins: a mode
/// listed in both its forms, and two that differ in nothing but the stated rate.
///
/// Available in `alloc` and `std` tiers only. For bare `no_std` targets use
/// [`SliceEnumerator`] with an explicit mode slice.
#[cfg(any(feature = "alloc", feature = "std"))]
#[derive(Debug, Clone)]
pub struct DefaultEnumerator<M = SameTiming, O = DetailOrder> {
    rule: M,
    order: O,
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl Default for DefaultEnumerator {
    fn default() -> Self {
        Self::new(SameTiming, DetailOrder)
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl<M: ModeMatch, O: ModeOrder> DefaultEnumerator<M, O> {
    /// Creates an enumerator that groups by `rule` and drives each group's first entry by
    /// `order`.
    pub fn new(rule: M, order: O) -> Self {
        Self { rule, order }
    }

    /// The groups of `modes`, in the order of their first entries.
    fn group<'a>(&self, modes: SinkModes<'a>) -> Vec<(&'a VideoMode, Declarations<'a>)> {
        let mut slots = vec![GroupSlot::EMPTY; modes.len()];
        let groups = group_modes(modes.iter(), &self.rule, slots.as_mut_slice());
        let grouped = modes.len() - groups.ungrouped();
        groups
            .iter()
            .map(|group| {
                let members: Arc<[&'a VideoMode]> = group.members().collect::<Vec<_>>().into();
                let representative = group.representative(&self.order);
                let declarations =
                    Declarations::group(members).expect("a group has at least its leader");
                (representative, declarations)
            })
            // A list longer than a group slot can index: the rest stay one candidate each.
            .chain(
                modes
                    .iter()
                    .skip(grouped)
                    .map(|mode| (mode, Declarations::of(mode))),
            )
            .collect()
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl<M: ModeMatch, O: ModeOrder> CandidateEnumerator for DefaultEnumerator<M, O> {
    type Iter<'a>
        = EnumeratorIter<'a>
    where
        Self: 'a;

    fn enumerate<'a>(&'a self, inputs: Inputs<'a>) -> Self::Iter<'a> {
        let groups = self.group(inputs.sink.modes);
        build_iter(Modes::Grouped(groups), inputs)
    }

    fn grouping(&self) -> Option<(MatchKind, OrderKind)> {
        Some((self.rule.kind(), self.order.kind()))
    }
}

#[cfg(all(test, any(feature = "alloc", feature = "std")))]
mod tests;
