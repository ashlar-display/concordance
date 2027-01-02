//! A pixel clock of 0 states none: a mode with `Some(0)` is judged, ranked and completed as
//! the same mode with `None`.

use alloc::format;
use alloc::string::String;

use display_types::cea861::vic_to_mode;
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorFormat, LinkMode, ModeMatchExt, ModeSource, Vic, VideoMode,
};

use super::Driven;
use crate::engine::checks::{ColorEncodingCheck, PixelClockCheck, TmdsClockCheck};
use crate::engine::rule::ConstraintRule;
use crate::engine::{ConstraintEngine, DefaultConstraintEngine};
use crate::enumerator::{SameTiming, SliceEnumerator};
use crate::output::warning::{Violation, Warning};
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{
    CableCapabilities, CandidateConfig, Declarations, Inputs, Limit, ModeSlot, SinkCapabilities,
    SinkModes, SourceCapabilities,
};
use crate::{NegotiatorBuilder, is_config_viable, resolve};

/// 1920x1080 at 60 Hz stating `clock`.
fn mode(clock: Option<u32>) -> VideoMode {
    let mut mode = VideoMode::new(1920, 1080, 60u32, false);
    mode.pixel_clock_khz = clock;
    mode
}

/// `mode`, declared by the SVD at `index`.
fn declared(mut mode: VideoMode, index: u8) -> VideoMode {
    mode.source = Some(ModeSource::Svd {
        block: 1,
        index,
        vic: Vic::new(16),
    });
    mode
}

fn sink<'a>(listed: &'a [VideoMode], preferred: Option<&'a VideoMode>) -> SinkCapabilities<'a> {
    let mut sink = hdmi_sink();
    sink.modes = SinkModes::listed(listed);
    sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8;
    sink.preference.preferred = preferred;
    sink
}

/// A source that sends up to `khz` on TMDS.
fn source(khz: u32) -> SourceCapabilities {
    let mut source = tmds_only_source();
    source.max_tmds_clock_khz = Limit::Known(khz);
    source
}

fn candidate(mode: &VideoMode) -> CandidateConfig<'_> {
    CandidateConfig::new(
        mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    )
}

/// What every call says of `driven` for a sink listing `listed`, through a negotiation of
/// the sink's list and through the calls for one mode. `driven` is also the sink's preferred
/// mode.
fn calls(listed: &[VideoMode], driven: &VideoMode, khz: u32) -> String {
    let sink = sink(listed, Some(driven));
    let source = source(khz);
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    let one = candidate(driven);
    let mut said = format!(
        "{:?}\n{:?}\n",
        is_config_viable(inputs, &one),
        resolve(inputs, &one)
    );

    // The list the sink states, and `driven` alone, whether the sink lists it or not.
    let of_sink = NegotiatorBuilder::default();
    let alone = core::slice::from_ref(driven);
    let of_driven = NegotiatorBuilder::default().with_enumerator(SliceEnumerator::new(alone));
    macro_rules! negotiation {
        ($builder:expr) => {{
            let mut slots = [ModeSlot::EMPTY; 4];
            let mut best = [None, None, None];
            let summary = $builder.rank_into(inputs, &mut slots, &mut best);
            said += &format!("{summary:?}\n{best:?}\n");
            let mut cursor = None;
            loop {
                let step = $builder
                    .best_after(inputs, &mut slots, cursor.as_ref())
                    .expect("enough slots");
                said += &format!("{:?}\n", step.summary);
                let Some((config, next)) = step.next else {
                    break;
                };
                said += &format!("{config:?}\n");
                cursor = Some(next);
            }
            #[cfg(any(feature = "alloc", feature = "std"))]
            {
                let all = $builder.negotiate(inputs);
                said += &format!("{:?}\n{:?}\n", all.summary, all.configs);
            }
        }};
    }
    negotiation!(of_sink);
    negotiation!(of_driven);
    said
}

#[test]
fn a_clock_of_zero_is_judged_as_no_clock_in_every_call() {
    let zero = mode(Some(0));
    let none = mode(None);
    let listed_zero = [declared(zero.clone(), 0)];
    let listed_none = [declared(none.clone(), 0)];
    // The one with a clock is listed first: `DetailOrder` is display-types' and ranks a
    // `Some(0)` as a timing, so listed second it would not lead the group.
    let timed = declared(mode(Some(148_500)), 0);
    let both_zero = [timed.clone(), declared(zero.clone(), 1)];
    let both_none = [timed, declared(none.clone(), 1)];
    // 100 MHz is below the estimate, about 130 MHz, and 140 MHz below the stated clock.
    for khz in [100_000, 140_000, 165_000] {
        // Listed.
        assert_eq!(
            calls(&listed_zero, &zero, khz),
            calls(&listed_none, &none, khz)
        );
        // Unlisted.
        assert_eq!(calls(&[], &zero, khz), calls(&[], &none, khz));
        // Beside the same mode with a clock, each of the two driven.
        assert_eq!(calls(&both_zero, &zero, khz), calls(&both_none, &none, khz));
        assert_eq!(
            calls(&both_zero, &both_zero[0], khz),
            calls(&both_none, &both_none[0], khz)
        );
    }
}

/// A 165 MHz source is not offered 4K60 for a mode whose clock is 0.
#[test]
fn a_clock_of_zero_passes_no_rate_limit() {
    let mut uhd = VideoMode::new(3840, 2160, 60u32, false);
    uhd.pixel_clock_khz = Some(0);
    let listed = [uhd.clone()];
    let sink = sink(&listed, None);
    let source = source(165_000);
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    let refused = is_config_viable(inputs, &candidate(&uhd));
    assert_eq!(
        refused.expect_err("above the source's limit").first().rule,
        "tmds_clock_ceiling"
    );
}

#[test]
fn a_rule_called_alone_reads_a_clock_of_zero_as_none() {
    let zero = mode(Some(0));
    let listed = [zero.clone()];
    let mut sink = sink(&listed, None);
    sink.max_pixel_clock_mhz = Some(100);
    let source = source(100_000);
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(&sink, &source, &cable);
    // An unlisted mode, so that the sink's maximum bounds it.
    let mut unlisted = candidate(&zero);
    unlisted.declarations =
        Declarations::matching(SinkModes::listed(&[]), None, &zero, &|_, _| false);

    let mut warned = None;
    ConstraintRule::<Violation>::warnings(&PixelClockCheck, inputs, &unlisted, &mut |warning| {
        warned = Some(warning);
    });
    assert!(matches!(warned, Some(Warning::TimingEstimated)));
    let pixel: Option<Violation> = PixelClockCheck.check(inputs, &unlisted);
    assert!(matches!(pixel, Some(Violation::PixelClockExceeded { .. })));
    let tmds: Option<Violation> = TmdsClockCheck.check(inputs, &unlisted);
    assert!(matches!(tmds, Some(Violation::TmdsClockExceeded { .. })));

    let none = mode(None);
    let engine = DefaultConstraintEngine::default();
    assert_eq!(
        format!("{:?}", engine.check(inputs, &candidate(&zero))),
        format!("{:?}", engine.check(inputs, &candidate(&none)))
    );
}

/// A declaration with a clock of 0 has no timing to tell it from a VIC's by.
#[test]
fn a_declaration_with_a_clock_of_zero_matches_a_vic_by_size_and_rate() {
    let mut uhd = VideoMode::new(3840, 2160, 60u32, false);
    uhd.pixel_clock_khz = Some(0);
    let listed = [uhd.clone()];
    let mut sink = sink(&listed, None);
    sink.ycbcr420_only = [97].into_iter().collect();
    let source = tmds_only_source();
    let cable = CableCapabilities::unconstrained();
    let refused: Option<Violation> =
        ColorEncodingCheck.check(Inputs::new(&sink, &source, &cable), &candidate(&uhd));
    assert!(matches!(
        refused,
        Some(Violation::EncodingRestrictedToYCbCr420 { .. })
    ));
}

#[test]
fn a_declaration_with_a_clock_of_zero_says_nothing_of_a_driven_timing() {
    let timed = mode(Some(148_500));
    let zero = declared(mode(Some(0)), 0);
    let other = declared(mode(Some(148_500)), 1);
    let listed = [zero, other.clone()];
    let mut one = candidate(&timed);
    one.declarations =
        Declarations::matching(SinkModes::listed(&listed), None, &timed, &|_, _| true);
    assert!(one.deciding().eq([&other]));
}

#[test]
fn the_driven_mode_states_no_clock_of_zero_and_takes_none_from_a_declaration() {
    let driven = |mode: &VideoMode, listed: &[VideoMode]| {
        let one_mode = |a: &VideoMode, b: &VideoMode| SameTiming.same(a, b);
        let driven = Driven::of(SinkModes::listed(listed), None, mode, &one_mode);
        driven.mode(mode).pixel_clock_khz
    };
    let zero = mode(Some(0));
    assert_eq!(driven(&zero, &[]), None);
    assert_eq!(driven(&zero, core::slice::from_ref(&zero)), None);
    assert_eq!(driven(&mode(None), core::slice::from_ref(&zero)), None);
    assert_eq!(driven(&zero, &[mode(Some(148_500))]), Some(148_500));
    // A pixel-repeated mode, widened as the link carries it.
    let mut narrow = vic_to_mode(6).expect("VIC 6");
    narrow.width = 720;
    narrow.pixel_clock_khz = Some(0);
    assert_eq!(driven(&narrow, &[]), None);
}

#[test]
fn a_clock_of_zero_is_one_mode_with_a_stated_one() {
    assert!(SameTiming.same(&mode(Some(0)), &mode(Some(148_500))));
    assert!(SameTiming.same(&mode(Some(148_500)), &mode(Some(0))));
    assert!(SameTiming.same(&mode(Some(0)), &mode(Some(0))));
}
