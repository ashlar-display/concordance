use super::*;
use crate::audio::AudioUnsupported;
use crate::frl::{Assumptions, AudioLoad, FrlShortfall, FrlUnverified};
use crate::output::warning::{HdrMissing, UnknownLimits, VrrObstacle, Warning};
use display_types::{FrlRate, PictureAspect, PixelRepetition};

#[test]
fn each_warning_gives_its_facts() {
    let rate = FrlRate::Rate6Gbps4Lanes;
    let load = AudioLoad::BASIC;
    let cases = [
        (Warning::CableBandwidthMarginal, RankFacts::empty()),
        (
            Warning::FrlCapacityMarginal {
                rate,
                deciding: Assumptions::MARGIN_TOLERANCE,
                shortfall: FrlShortfall::Borrow,
            },
            RankFacts::FRL_MARGINAL,
        ),
        (
            Warning::AudioExceedsLink { rate, fits: None },
            RankFacts::AUDIO_EXCEEDS_LINK,
        ),
        (
            Warning::AudioReduced { load, unmet: true },
            RankFacts::AUDIO_NOT_MET,
        ),
        (
            Warning::AudioReduced { load, unmet: false },
            RankFacts::empty(),
        ),
        (
            Warning::AudioNotDeclared {
                why: AudioUnsupported::NotDeclared,
            },
            RankFacts::AUDIO_NOT_MET,
        ),
        (
            Warning::FrlCapacityUnverified {
                rate,
                reason: FrlUnverified::NoBlanking,
            },
            RankFacts::FRL_UNVERIFIED,
        ),
        (
            Warning::SourceUnknown {
                limits: UnknownLimits::DSC,
            },
            RankFacts::empty(),
        ),
        (
            Warning::RefreshRateRangeInverted {
                min_hz: 2,
                max_hz: 1,
            },
            RankFacts::empty(),
        ),
        (Warning::RangeNotSignallable, RankFacts::empty()),
        (
            Warning::RepetitionNotAllowed {
                repetition: PixelRepetition::new(1).unwrap(),
            },
            RankFacts::empty(),
        ),
        (
            Warning::AspectNotListed {
                aspect: PictureAspect::R4_3,
            },
            RankFacts::empty(),
        ),
        (Warning::TimingEstimated, RankFacts::TIMING_ESTIMATED),
        (Warning::TimingUnknown, RankFacts::TIMING_ESTIMATED),
        (Warning::RefreshRateUnknown, RankFacts::empty()),
        (
            Warning::HdrNotPermitted {
                missing: HdrMissing::EOTF,
            },
            RankFacts::HDR_NOT_MET,
        ),
        (Warning::ColorimetryRefused, RankFacts::COLORIMETRY_NOT_MET),
        (Warning::ColorimetryUndeclared, RankFacts::empty()),
        (
            Warning::ColorimetryNotOfFormat,
            RankFacts::COLORIMETRY_NOT_MET,
        ),
        (Warning::ColorimetryNotSignallable, RankFacts::empty()),
        (Warning::AllmNotDeclared, RankFacts::ALLM_NOT_MET),
        (
            Warning::VrrNotPossible {
                why: VrrObstacle::Dvi,
            },
            RankFacts::VRR_NOT_MET,
        ),
    ];
    for (warning, facts) in cases {
        assert_eq!(warning.facts(), facts, "{warning:?}");
    }
}

#[test]
fn each_request_not_met_counts_once() {
    let requests = [
        RankFacts::COLORIMETRY_NOT_MET,
        RankFacts::HDR_NOT_MET,
        RankFacts::ALLM_NOT_MET,
        RankFacts::VRR_NOT_MET,
        RankFacts::AUDIO_NOT_MET,
    ];
    let mut all = RankFacts::empty();
    for (count, request) in (1..).zip(requests) {
        assert_eq!(request.requests_not_met(), 1, "{request:?}");
        all |= request;
        assert_eq!(all.requests_not_met(), count);
    }
    let others = RankFacts::all().difference(all);
    assert_eq!(others.requests_not_met(), 0);
    // Two colorimetry warnings are one request.
    assert_eq!(
        (Warning::ColorimetryRefused.facts() | Warning::ColorimetryNotOfFormat.facts())
            .requests_not_met(),
        1
    );
}

#[test]
fn the_custom_bits_are_the_top_eight() {
    assert_eq!(RankFacts::CUSTOM.bits(), 0xff00_0000);
    assert!(RankFacts::all().difference(RankFacts::CUSTOM).bits() < 1 << 24);
    // Every one of them survives.
    assert_eq!(RankFacts::from_bits_truncate(1 << 31).bits(), 1 << 31);
}

#[cfg(feature = "serde")]
#[test]
fn facts_round_trip() {
    let facts = RankFacts::HDR_NOT_MET | RankFacts::from_bits_retain(1 << 24);
    let json = serde_json::to_string(&facts).unwrap();
    assert_eq!(serde_json::from_str::<RankFacts>(&json).unwrap(), facts);
}
