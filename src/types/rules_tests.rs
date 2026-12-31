use super::*;
use crate::audio::{AudioLimits, CompressedFormats, PcmChannels};
use crate::engine::checks::{
    DviFrl, FrlAudioLoad, FrlAudioOverflow, InvertedRange, RangeLimitScope, RangeRateComparison,
    ScdcRequirement, TmdsRateChoice, Ycbcr422Depth, Ycbcr422SdInterlaced, Ycbcr422SinkRate,
};
use crate::resolver::{
    AspectChoice, Bt2020Gate, DviCeRange, HdrAt8Bits, HdrBt2020, HdrColorimetry, HdrEotfGate,
    HdrMetadataType1, RgbRange, YcbcrRange,
};
use crate::types::sink::hdmi_sink;
use crate::types::source::tmds_only_source;
use crate::types::{CableCapabilities, Inputs};
#[cfg(feature = "serde")]
use display_types::ColorBitDepth;
use display_types::Vic35Repetitions;

#[test]
fn inputs_carry_the_default_rules_until_given_others() {
    let sink = hdmi_sink();
    let source = tmds_only_source();
    let cable = CableCapabilities::default();
    let inputs = Inputs::new(&sink, &source, &cable);
    assert_eq!(*inputs.rules, RuleOptions::default());

    let rules = RuleOptions::new();
    let with = inputs.with_rules(&rules);
    assert!(core::ptr::eq(with.rules, &rules));
    assert!(core::ptr::eq(with.sink, &sink));
    assert!(core::ptr::eq(with.source, &source));
    assert!(core::ptr::eq(with.cable, &cable));
}

/// Each default is written once in `new` and once on its type: the two cannot drift apart.
#[test]
fn the_defaults_are_those_of_the_types() {
    let of_the_types = RuleOptions {
        refresh_rate_comparison: RangeRateComparison::default(),
        inverted_range: InvertedRange::default(),
        refresh_rate_scope: RangeLimitScope::default(),
        pixel_clock_scope: RangeLimitScope::default(),
        scdc_requirement: ScdcRequirement::default(),
        // Not a type of its own: above 340 MHz a link is scrambled.
        unstated_hdmi_tmds_mhz: Some(340),
        tmds_rate_choice: TmdsRateChoice::default(),
        ycbcr422_sink_rate: Ycbcr422SinkRate::default(),
        ycbcr422_sd_interlaced: Ycbcr422SdInterlaced::default(),
        ycbcr422_depth: Ycbcr422Depth::default(),
        dvi_frl: DviFrl::default(),
        dsc_sink_flags: DscSinkFlags::default(),
        frl_audio_load: FrlAudioLoad::default(),
        frl_audio_overflow: FrlAudioOverflow::default(),
        audio_limits: AudioLimits::default(),
        pcm_channels: PcmChannels::default(),
        compressed_formats: CompressedFormats::default(),
        aspect_choice: AspectChoice::default(),
        repetition_vic35: Vic35Repetitions::default(),
        rgb_range: RgbRange::default(),
        dvi_ce_range: DviCeRange::default(),
        ycbcr_range: YcbcrRange::default(),
        hdr_eotf_gate: HdrEotfGate::default(),
        hdr_bt2020: HdrBt2020::default(),
        hdr_metadata_type1: HdrMetadataType1::default(),
        hdr_at_8_bits: HdrAt8Bits::default(),
        bt2020_gate: Bt2020Gate::default(),
        hdr_colorimetry: HdrColorimetry::default(),
        vrr_range_values: VrrRangeValues::default(),
        vrr_on_tmds: VrrOnTmds::default(),
        vrr_interlaced: VrrInterlaced::default(),
        vrr_below_720_lines: VrrBelow720Lines::default(),
        vrr_below_50_hz: VrrBelow50Hz::default(),
        vrr_at_minimum: VrrAtMinimum::default(),
        vrr_above_maximum: VrrAboveMaximum::default(),
        vrr_margin: VrrMargin::default(),
        vrr_no_maximum: VrrNoMaximum::default(),
        vrr_minimum: VrrMinimum::default(),
        allm_follows_vrr: AllmFollowsVrr::default(),
    };
    assert_eq!(RuleOptions::new(), of_the_types);
    assert_eq!(RuleOptions::default(), of_the_types);
}

#[cfg(feature = "serde")]
#[test]
fn a_field_absent_from_the_data_is_its_default() {
    let rules: RuleOptions = serde_json::from_str(r#"{"inverted_range":"SixtyHz"}"#).unwrap();
    assert_eq!(
        rules,
        RuleOptions::new().with_inverted_range(InvertedRange::SixtyHz)
    );
}

/// Every setting survives serialization under its field's name.
#[cfg(feature = "serde")]
#[test]
fn every_setting_is_read_back() {
    let rules = RuleOptions::new()
        .with_refresh_rate_comparison(RangeRateComparison::OnePercent)
        .with_inverted_range(InvertedRange::AsWritten)
        .with_refresh_rate_scope(RangeLimitScope::All)
        .with_pixel_clock_scope(RangeLimitScope::All)
        .with_scdc_requirement(ScdcRequirement::Above340Mhz)
        .with_unstated_hdmi_tmds_mhz(None)
        .with_tmds_rate_choice(TmdsRateChoice::Nvidia)
        .with_ycbcr422_sink_rate(Ycbcr422SinkRate::ByDepth)
        .with_ycbcr422_sd_interlaced(Ycbcr422SdInterlaced::Refused)
        .with_ycbcr422_depth(Ycbcr422Depth::SourceLimit(ColorBitDepth::Depth10))
        .with_dvi_frl(DviFrl::AsStated)
        .with_dsc_sink_flags(DscSinkFlags::Ignored)
        .with_frl_audio_load(FrlAudioLoad::PerDescriptor)
        .with_frl_audio_overflow(FrlAudioOverflow::Warn)
        .with_audio_limits(AudioLimits::Unions)
        .with_pcm_channels(PcmChannels::LpcmOnly)
        .with_compressed_formats(CompressedFormats::Listed)
        .with_aspect_choice(AspectChoice::LowerVic)
        .with_repetition_vic35(Vic35Repetitions::OneTwoOrThree)
        .with_rgb_range(RgbRange::FullWhenSelectable)
        .with_dvi_ce_range(DviCeRange::Limited)
        .with_ycbcr_range(YcbcrRange::FullNonCe)
        .with_hdr_eotf_gate(HdrEotfGate::AnyHdrEotf)
        .with_hdr_bt2020(HdrBt2020::ForEveryHdr)
        .with_hdr_metadata_type1(HdrMetadataType1::NotRequired)
        .with_hdr_at_8_bits(HdrAt8Bits::Refused)
        .with_bt2020_gate(Bt2020Gate::HdrDeclared)
        .with_hdr_colorimetry(HdrColorimetry::Bt2020)
        .with_vrr_range_values(VrrRangeValues::UsualOnly)
        .with_vrr_on_tmds(VrrOnTmds::FrlOnly)
        .with_vrr_interlaced(VrrInterlaced::Permitted)
        .with_vrr_below_720_lines(VrrBelow720Lines::Refused)
        .with_vrr_below_50_hz(VrrBelow50Hz::Refused)
        .with_vrr_at_minimum(VrrAtMinimum::Refused)
        .with_vrr_above_maximum(VrrAboveMaximum::Refused)
        .with_vrr_margin(VrrMargin::Rate110Percent)
        .with_vrr_no_maximum(VrrNoMaximum::RangeLimits)
        .with_vrr_minimum(VrrMinimum::HalvedAtDouble)
        .with_allm_follows_vrr(AllmFollowsVrr::Enabled);
    let written = serde_json::json!({
        "refresh_rate_comparison": "OnePercent",
        "inverted_range": "AsWritten",
        "refresh_rate_scope": "All",
        "pixel_clock_scope": "All",
        "scdc_requirement": "Above340Mhz",
        "unstated_hdmi_tmds_mhz": null,
        "tmds_rate_choice": "Nvidia",
        "ycbcr422_sink_rate": "ByDepth",
        "ycbcr422_sd_interlaced": "Refused",
        "ycbcr422_depth": { "SourceLimit": "Depth10" },
        "dvi_frl": "AsStated",
        "dsc_sink_flags": "Ignored",
        "frl_audio_load": "PerDescriptor",
        "frl_audio_overflow": "Warn",
        "audio_limits": "Unions",
        "pcm_channels": "LpcmOnly",
        "compressed_formats": "Listed",
        "aspect_choice": "LowerVic",
        "repetition_vic35": "OneTwoOrThree",
        "rgb_range": "FullWhenSelectable",
        "dvi_ce_range": "Limited",
        "ycbcr_range": "FullNonCe",
        "hdr_eotf_gate": "AnyHdrEotf",
        "hdr_bt2020": "ForEveryHdr",
        "hdr_metadata_type1": "NotRequired",
        "hdr_at_8_bits": "Refused",
        "bt2020_gate": "HdrDeclared",
        "hdr_colorimetry": "Bt2020",
        "vrr_range_values": "UsualOnly",
        "vrr_on_tmds": "FrlOnly",
        "vrr_interlaced": "Permitted",
        "vrr_below_720_lines": "Refused",
        "vrr_below_50_hz": "Refused",
        "vrr_at_minimum": "Refused",
        "vrr_above_maximum": "Refused",
        "vrr_margin": "Rate110Percent",
        "vrr_no_maximum": "RangeLimits",
        "vrr_minimum": "HalvedAtDouble",
        "allm_follows_vrr": "Enabled",
    });
    assert_eq!(serde_json::to_value(rules).unwrap(), written);
    assert_eq!(
        serde_json::from_value::<RuleOptions>(written).unwrap(),
        rules
    );
}

#[test]
fn each_derived_value_setting_has_its_setter() {
    let new = RuleOptions::new();
    let mut expected = new;
    expected.dsc_sink_flags = DscSinkFlags::Ignored;
    assert_eq!(new.with_dsc_sink_flags(DscSinkFlags::Ignored), expected);
    let mut expected = new;
    expected.frl_audio_load = FrlAudioLoad::None;
    assert_eq!(new.with_frl_audio_load(FrlAudioLoad::None), expected);
    let mut expected = new;
    expected.audio_limits = AudioLimits::Unions;
    assert_eq!(new.with_audio_limits(AudioLimits::Unions), expected);
    let mut expected = new;
    expected.pcm_channels = PcmChannels::LpcmOnly;
    assert_eq!(new.with_pcm_channels(PcmChannels::LpcmOnly), expected);
    let mut expected = new;
    expected.compressed_formats = CompressedFormats::Listed;
    assert_eq!(
        new.with_compressed_formats(CompressedFormats::Listed),
        expected
    );
    let mut expected = new;
    expected.frl_audio_overflow = FrlAudioOverflow::Warn;
    assert_eq!(
        new.with_frl_audio_overflow(FrlAudioOverflow::Warn),
        expected
    );
    let mut expected = new;
    expected.aspect_choice = AspectChoice::LowerVic;
    assert_eq!(new.with_aspect_choice(AspectChoice::LowerVic), expected);
    let mut expected = new;
    expected.repetition_vic35 = Vic35Repetitions::OneTwoOrThree;
    assert_eq!(
        new.with_repetition_vic35(Vic35Repetitions::OneTwoOrThree),
        expected
    );
    let mut expected = new;
    expected.rgb_range = RgbRange::Limited;
    assert_eq!(new.with_rgb_range(RgbRange::Limited), expected);
    let mut expected = new;
    expected.dvi_ce_range = DviCeRange::Limited;
    assert_eq!(new.with_dvi_ce_range(DviCeRange::Limited), expected);
    let mut expected = new;
    expected.ycbcr_range = YcbcrRange::FullNonCe;
    assert_eq!(new.with_ycbcr_range(YcbcrRange::FullNonCe), expected);
    let mut expected = new;
    expected.hdr_eotf_gate = HdrEotfGate::NotRequired;
    assert_eq!(new.with_hdr_eotf_gate(HdrEotfGate::NotRequired), expected);
    let mut expected = new;
    expected.hdr_bt2020 = HdrBt2020::NotRequired;
    assert_eq!(new.with_hdr_bt2020(HdrBt2020::NotRequired), expected);
    let mut expected = new;
    expected.hdr_metadata_type1 = HdrMetadataType1::NotRequired;
    assert_eq!(
        new.with_hdr_metadata_type1(HdrMetadataType1::NotRequired),
        expected
    );
    let mut expected = new;
    expected.hdr_at_8_bits = HdrAt8Bits::Refused;
    assert_eq!(new.with_hdr_at_8_bits(HdrAt8Bits::Refused), expected);
    let mut expected = new;
    expected.bt2020_gate = Bt2020Gate::Ungated;
    assert_eq!(new.with_bt2020_gate(Bt2020Gate::Ungated), expected);
    let mut expected = new;
    expected.hdr_colorimetry = HdrColorimetry::Bt2020;
    assert_eq!(new.with_hdr_colorimetry(HdrColorimetry::Bt2020), expected);
    let mut expected = new;
    expected.vrr_range_values = VrrRangeValues::UsualOnly;
    assert_eq!(
        new.with_vrr_range_values(VrrRangeValues::UsualOnly),
        expected
    );
    let mut expected = new;
    expected.vrr_on_tmds = VrrOnTmds::FrlOnly;
    assert_eq!(new.with_vrr_on_tmds(VrrOnTmds::FrlOnly), expected);
    let mut expected = new;
    expected.vrr_interlaced = VrrInterlaced::Permitted;
    assert_eq!(new.with_vrr_interlaced(VrrInterlaced::Permitted), expected);
    let mut expected = new;
    expected.vrr_below_720_lines = VrrBelow720Lines::Refused;
    assert_eq!(
        new.with_vrr_below_720_lines(VrrBelow720Lines::Refused),
        expected
    );
    let mut expected = new;
    expected.vrr_below_50_hz = VrrBelow50Hz::Refused;
    assert_eq!(new.with_vrr_below_50_hz(VrrBelow50Hz::Refused), expected);
    let mut expected = new;
    expected.vrr_at_minimum = VrrAtMinimum::Refused;
    assert_eq!(new.with_vrr_at_minimum(VrrAtMinimum::Refused), expected);
    let mut expected = new;
    expected.vrr_above_maximum = VrrAboveMaximum::Refused;
    assert_eq!(
        new.with_vrr_above_maximum(VrrAboveMaximum::Refused),
        expected
    );
    let mut expected = new;
    expected.vrr_margin = VrrMargin::Rate110Percent;
    assert_eq!(new.with_vrr_margin(VrrMargin::Rate110Percent), expected);
    let mut expected = new;
    expected.vrr_no_maximum = VrrNoMaximum::RangeLimits;
    assert_eq!(new.with_vrr_no_maximum(VrrNoMaximum::RangeLimits), expected);
    let mut expected = new;
    expected.vrr_minimum = VrrMinimum::HalvedAtDouble;
    assert_eq!(new.with_vrr_minimum(VrrMinimum::HalvedAtDouble), expected);
    let mut expected = new;
    expected.allm_follows_vrr = AllmFollowsVrr::Enabled;
    assert_eq!(new.with_allm_follows_vrr(AllmFollowsVrr::Enabled), expected);
}
