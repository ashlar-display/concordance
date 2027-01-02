//! The [`Summary`] of a negotiation: the counts and what became of the preferred mode.

#[cfg(any(feature = "alloc", feature = "std"))]
use core::cmp::Ordering;

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::vec::Vec;

use display_types::cea861::{HdmiDscMaxSlices, HdmiForumDsc, HdmiForumFrl, vic_to_mode};
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorFormat, DetailOrder, ExactTiming, FrlRate, LinkMode,
    MatchKind, OrderKind, PictureAspect, VideoMode,
};

#[cfg(any(feature = "alloc", feature = "std"))]
use crate::ReasoningTrace;
use crate::builder::NegotiatorBuilder;
use crate::engine::checks::Ycbcr422Depth;
use crate::engine::{CheckResult, ConstraintEngine, Violations, Warnings};
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::enumerator::EnumeratorIter;
use crate::enumerator::{CandidateEnumerator, DefaultEnumerator, SliceEnumerator};
use crate::output::summary::{PreferredMode, Summary};
use crate::output::warning::Warning;
use crate::ranker::ConfigRanker;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::ranker::DefaultRanker;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::ranker::{Ranked, RankingContext};
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::types::SlotsTooSmall;
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{
    CableCapabilities, CandidateConfig, Inputs, ModeSlot, RuleOptions, SinkCapabilities, SinkModes,
    SourceCapabilities,
};

/// What [`Refuse`] says of the candidate it refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Refused {
    encoding: ColorFormat,
    depth: ColorBitDepth,
    link: LinkMode,
    aspect: Option<PictureAspect>,
}

impl core::fmt::Display for Refused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

/// An engine that refuses every candidate and says which.
struct Refuse;

impl ConstraintEngine for Refuse {
    type Warning = Warning;
    type Violation = Refused;

    fn check(&self, _: Inputs<'_>, config: &CandidateConfig<'_>) -> CheckResult<Warning, Refused> {
        Err(Violations::new(Refused {
            encoding: config.color_encoding,
            depth: config.bit_depth,
            link: config.link,
            aspect: config.mode.picture_aspect,
        }))
    }
}

/// An engine that accepts every candidate.
struct Accept;

impl ConstraintEngine for Accept {
    type Warning = Warning;
    type Violation = Refused;

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> CheckResult<Warning, Refused> {
        Ok(Warnings::new())
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
/// The default enumerator with each mode's candidates the other way round.
#[derive(Default)]
struct Backwards(DefaultEnumerator);

#[cfg(any(feature = "alloc", feature = "std"))]
impl CandidateEnumerator for Backwards {
    type Iter<'a> = alloc::vec::IntoIter<CandidateConfig<'a>>;

    fn group(&self, modes: SinkModes<'_>, slots: &mut [ModeSlot]) -> Result<(), SlotsTooSmall> {
        self.0.group(modes, slots)
    }

    fn enumerate<'a>(&'a self, inputs: Inputs<'a>, slots: &'a [ModeSlot]) -> Self::Iter<'a> {
        let mut all: Vec<_> = EnumeratorIter::collect::<Vec<_>>(self.0.enumerate(inputs, slots));
        all.reverse();
        all.into_iter()
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
/// The default order the other way round.
struct Reversed;

#[cfg(any(feature = "alloc", feature = "std"))]
impl ConfigRanker for Reversed {
    fn compare(&self, a: &Ranked<'_>, b: &Ranked<'_>, context: &RankingContext<'_>) -> Ordering {
        DefaultRanker.compare(b, a, context)
    }

    fn explain<V>(&self, _: &Ranked<'_>, _: &RankingContext<'_>, _: &mut ReasoningTrace<V>) {}
}

fn mode() -> VideoMode {
    vic_to_mode(16).unwrap()
}

/// A sink of `listed` that prefers the first of them and takes RGB at 8 and 10 bits.
fn sink(listed: &[VideoMode]) -> SinkCapabilities<'_> {
    let mut sink = hdmi_sink();
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    sink.hdmi_vsdb = true;
    sink.modes = SinkModes::listed(listed);
    sink.preference.preferred = listed.first();
    sink
}

/// The summary of `inputs`, which `negotiate` gives too.
fn summary<E, En, R>(
    builder: &NegotiatorBuilder<E, En, R>,
    inputs: Inputs<'_>,
) -> Summary<E::Violation>
where
    E: ConstraintEngine<Warning = Warning>,
    En: CandidateEnumerator + Sync,
    R: ConfigRanker,
{
    let mut slots = [ModeSlot::EMPTY; 4];
    let summary = builder.rank_into(inputs, &mut slots, &mut []).unwrap();
    #[cfg(any(feature = "alloc", feature = "std"))]
    assert_eq!(
        alloc::format!("{:?}", builder.negotiate(inputs).summary),
        alloc::format!("{summary:?}")
    );
    summary
}

/// The candidate that stands for the preferred mode where every one is refused.
fn least(sink: &SinkCapabilities<'_>, source: &SourceCapabilities, rules: &RuleOptions) -> Refused {
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(sink, source, &cable).with_rules(rules);
    let forwards = summary(&NegotiatorBuilder::default().with_engine(Refuse), inputs);
    #[cfg(any(feature = "alloc", feature = "std"))]
    {
        let backwards = summary(
            &NegotiatorBuilder::default()
                .with_engine(Refuse)
                .with_ranker(Reversed)
                .with_enumerator(Backwards::default()),
            inputs,
        );
        assert_eq!(forwards, backwards);
    }
    assert_eq!(forwards.accepted, 0);
    match forwards.preferred {
        PreferredMode::Rejected { violation } => violation,
        other => panic!("{other:?}"),
    }
}

fn frl(rate: FrlRate) -> LinkMode {
    LinkMode::Frl { rate, dsc: None }
}

#[test]
fn a_sink_without_a_preferred_mode_has_none_declared() {
    let listed = [mode()];
    let mut sink = sink(&listed);
    sink.preference.preferred = None;
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let refused = summary(&NegotiatorBuilder::default().with_engine(Refuse), inputs);
    assert_eq!(refused.preferred, PreferredMode::NotDeclared);
    // RGB at 8 and 10 bits on TMDS.
    assert_eq!((refused.accepted, refused.rejected), (0, 2));
    let accepted = summary(&NegotiatorBuilder::default().with_engine(Accept), inputs);
    assert_eq!(accepted.preferred, PreferredMode::NotDeclared);
    assert_eq!((accepted.accepted, accepted.rejected), (2, 0));
}

#[test]
fn a_preferred_mode_with_an_accepted_candidate_is_accepted() {
    let listed = [mode()];
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    // 10 bits needs more than this source sends, so one candidate of it is rejected.
    let mut source = source;
    source.max_tmds_clock_khz = crate::Limit::Known(150_000);
    let inputs = Inputs::new(&sink, &source, &cable);
    let summary = summary(&NegotiatorBuilder::default(), inputs);
    assert!(matches!(summary.preferred, PreferredMode::Accepted));
    assert_eq!((summary.accepted, summary.rejected), (1, 1));
}

#[test]
fn a_preferred_mode_the_enumerator_does_not_offer_is_not_offered() {
    let listed = [mode()];
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let other = [vic_to_mode(4).unwrap()];
    let builder = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(&other));
    let summary = summary(&builder, inputs);
    assert!(matches!(summary.preferred, PreferredMode::NotOffered));
    assert!(summary.accepted > 0);
}

/// A mode the sink lists, of which the enumerator makes no candidate.
#[test]
fn a_listed_preferred_mode_with_no_candidate_is_not_offered() {
    let listed = [mode()];
    let mut sink = sink(&listed);
    sink.color_capabilities = Default::default();
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let summary = summary(
        &NegotiatorBuilder::default(),
        Inputs::new(&sink, &source, &cable),
    );
    assert!(matches!(summary.preferred, PreferredMode::NotOffered));
    assert_eq!((summary.accepted, summary.rejected), (0, 0));
}

/// Accepted candidates that give one configuration are each counted.
#[test]
fn the_counts_are_of_candidates() {
    let twice = [mode(), mode()];
    let mut sink = sink(&twice[..1]);
    sink.preference.preferred = None;
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default()
        .with_engine(Accept)
        .with_enumerator(SliceEnumerator::new(&twice));
    assert_eq!(summary(&builder, inputs).accepted, 4);
}

/// The preferred mode is compared as it would be driven: 480i listed 720 wide is sent 1440
/// wide, which a rule that compares the widths tells apart.
#[test]
fn the_preferred_mode_is_taken_as_driven() {
    let mut narrow = vic_to_mode(6).unwrap();
    narrow.width = 720;
    narrow.h_front_porch = 19;
    narrow.h_sync_width = 62;
    narrow.h_blank = Some(138);
    narrow.pixel_clock_khz = Some(13_500);
    let listed = [narrow];
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default()
        .with_engine(Accept)
        .with_enumerator(DefaultEnumerator::new(ExactTiming, DetailOrder));
    assert_eq!(summary(&builder, inputs).preferred, PreferredMode::Accepted);
}

/// A rule that never matches, so that only a mode equal to the preferred one is it.
struct NoneAlike;

impl display_types::ModeMatch for NoneAlike {
    type Difference = ();

    fn differences(&self, _: &VideoMode, _: &VideoMode) -> Option<()> {
        Some(())
    }

    fn kind(&self) -> MatchKind {
        MatchKind::Custom(None)
    }
}

#[test]
fn a_mode_equal_to_the_preferred_one_is_it_under_any_rule() {
    let listed = [mode()];
    let sink = sink(&listed);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let enumerator = DefaultEnumerator::new(NoneAlike, DetailOrder);
    assert_eq!(
        enumerator.grouping(),
        Some((MatchKind::Custom(None), OrderKind::Detail))
    );
    let builder = NegotiatorBuilder::default()
        .with_engine(Accept)
        .with_enumerator(enumerator);
    assert_eq!(summary(&builder, inputs).preferred, PreferredMode::Accepted);
}

/// Of the candidates the sink takes, the one that sends the fewest bits per pixel.
#[test]
fn the_violation_is_of_the_least_demanding_candidate() {
    let listed = [mode()];
    let mut sink = sink(&listed);
    let source = tmds_only_source();
    let rules = RuleOptions::new();
    let rgb8 = Refused {
        encoding: ColorFormat::Rgb444,
        depth: ColorBitDepth::Depth8,
        link: LinkMode::Tmds,
        aspect: Some(PictureAspect::R16_9),
    };
    // RGB, 4:4:4 and 4:2:2 at 8 bits all send 24 bits: RGB first.
    sink.color_capabilities.ycbcr444 = ColorBitDepths::BPC_8;
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    assert_eq!(least(&sink, &source, &rules), rgb8);

    // Depths alone mark no mode for 4:2:0.
    sink.color_capabilities.ycbcr420 = ColorBitDepths::BPC_8;
    assert_eq!(least(&sink, &source, &rules), rgb8);

    // 4:2:0 at 8 bits sends 12.
    sink.ycbcr420_capable.insert(16);
    let ycbcr420 = Refused {
        encoding: ColorFormat::YCbCr420,
        ..rgb8
    };
    assert_eq!(least(&sink, &source, &rules), ycbcr420);

    // Not where the sink takes it for another mode alone.
    sink.ycbcr420_capable = [97].into_iter().collect();
    assert_eq!(least(&sink, &source, &rules), rgb8);
}

/// With nothing the sink takes, every candidate counts.
#[test]
fn the_violation_is_of_any_candidate_where_the_sink_takes_none() {
    let listed = [mode()];
    let mut sink = sink(&listed);
    sink.color_capabilities.rgb444 = ColorBitDepths::NONE;
    sink.color_capabilities.ycbcr420 = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
    sink.ycbcr420_capable.insert(97);
    let refused = least(&sink, &tmds_only_source(), &RuleOptions::new());
    assert_eq!(
        (refused.encoding, refused.depth),
        (ColorFormat::YCbCr420, ColorBitDepth::Depth8)
    );
}

/// 4:2:2 takes the same on the link at every depth: the lower depth first.
#[test]
fn the_lower_depth_of_equal_bits_is_less_demanding() {
    let listed = [mode()];
    let mut sink = sink(&listed);
    sink.color_capabilities.rgb444 = ColorBitDepths::NONE;
    sink.color_capabilities.ycbcr422 = ColorBitDepths::BPC_8;
    let rules = RuleOptions::new().with_ycbcr422_depth(Ycbcr422Depth::Twelve);
    let refused = least(&sink, &tmds_only_source(), &rules);
    assert_eq!(
        (refused.encoding, refused.depth),
        (ColorFormat::YCbCr422, ColorBitDepth::Depth8)
    );
}

/// The higher FRL rate, uncompressed, before TMDS.
#[test]
fn the_highest_rate_uncompressed_is_less_demanding() {
    let listed = [mode()];
    let mut sink = sink(&listed);
    let mut forum = crate::ForumFacts::new();
    forum.max_frl_rate = HdmiForumFrl::Rate6Gbps4Lanes;
    forum.dsc = Some(HdmiForumDsc::new(
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        HdmiForumFrl::Rate6Gbps4Lanes,
        HdmiDscMaxSlices::Slices1,
        0,
    ));
    sink.forum = Some(forum);
    let refused = least(&sink, &SourceCapabilities::unknown(), &RuleOptions::new());
    assert_eq!(refused.link, frl(FrlRate::Rate6Gbps4Lanes));
    assert_eq!(refused.depth, ColorBitDepth::Depth8);
}

/// Of candidates alike in all that is compared, the first enumerated stands.
#[test]
fn of_equal_candidates_the_first_enumerated_stands() {
    let mut second = mode();
    second.picture_aspect = Some(PictureAspect::R4_3);
    let modes = [mode(), second];
    let sink = sink(&modes[..1]);
    let (source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let builder = NegotiatorBuilder::default()
        .with_engine(Refuse)
        .with_enumerator(SliceEnumerator::new(&modes));
    let PreferredMode::Rejected { violation } = summary(&builder, inputs).preferred else {
        panic!("rejected");
    };
    assert_eq!(violation.aspect, Some(PictureAspect::R16_9));
}

#[cfg(all(feature = "serde", any(feature = "alloc", feature = "std")))]
#[test]
fn a_negotiation_reads_back() {
    use crate::{Negotiation, TaggedViolation, Violation};

    let listed = [mode()];
    let sink = sink(&listed);
    let (mut source, cable) = (tmds_only_source(), CableCapabilities::unconstrained());
    source.max_tmds_clock_khz = crate::Limit::Known(1_000);
    let inputs = Inputs::new(&sink, &source, &cable);
    let negotiation = NegotiatorBuilder::default().negotiate(inputs);
    let json = serde_json::to_string(&negotiation).unwrap();
    let read: Negotiation<Warning, TaggedViolation<Violation>> =
        serde_json::from_str(&json).unwrap();
    assert!(read.configs.is_empty());
    assert_eq!((read.summary.accepted, read.summary.rejected), (0, 2));
    assert!(matches!(
        read.summary.preferred,
        PreferredMode::Rejected { .. }
    ));
}
