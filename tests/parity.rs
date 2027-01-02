//! Parity between the builds, through the public API alone. Every test here runs in every
//! build, with and without `alloc`, and compares with the same text: the files in `parity/`,
//! and expected values written here. `doc/testing.md` says how to read and update the files.
//!
//! The sinks are built here from display-types' own modes, and no list is longer than an array
//! on the stack holds.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use concordance::engine::rule::Layered;
use concordance::engine::{ConstraintRule, DefaultConstraintEngine};
use concordance::enumerator::{CandidateEnumerator, DefaultEnumerator};
use concordance::output::trace::DecisionStep;
use concordance::types::source::{DscCapabilities, SourceVrr};
use concordance::{
    CableCapabilities, CandidateConfig, ForumFacts, Inputs, Limit, MAX_PERMITTING_SOURCES,
    MAX_TRACE_STEPS, MAX_WARNINGS, ModeSlot, NegotiatedConfig, NegotiatorBuilder, SignalRequest,
    SinkCapabilities, SinkModes, SinkPreference, SourceCapabilities, Summary, Support,
    TaggingAdapter, Violation, Warning,
};
use display_types::cea861::{
    AudioFormat, AudioFormatInfo, AudioSampleRates, ColorimetryBlock, ColorimetryFlags,
    HdmiDscMaxSlices, HdmiForumDsc, HdmiForumFrl, HdrEotf, HdrStaticMetadata, ShortAudioDescriptor,
    vic_to_mode,
};
use display_types::{
    AudioStream, ColorBitDepth, ColorBitDepths, ColorCapabilities, DtdArea, EdidVersion, Eotf,
    LinkMode, ModeSource, SignalColorimetry, SinkInterface, Vic, VideoMode,
};

/// The environment variable that rewrites the files, the example's snapshots' own.
const UPDATE: &str = "UPDATE_SNAPSHOTS";

/// How many configurations of the order a file holds.
const FIRST: usize = 8;

// ── modes ─────────────────────────────────────────────────────────────────────

/// The timing of `vic` as the sink's short video descriptor at `index` declares it.
fn svd(index: u8, vic: u8) -> VideoMode {
    let mut mode = vic_to_mode(vic).expect("a VIC with a timing");
    mode.source = Some(ModeSource::Svd {
        block: 1,
        index,
        vic: Vic::new(vic.into()),
    });
    mode
}

/// `mode` as the base block's detailed timing at `index` declares it.
fn dtd(index: u8, mut mode: VideoMode) -> VideoMode {
    mode.source = Some(ModeSource::Dtd {
        block: 0,
        area: DtdArea::Descriptors,
        index,
    });
    mode
}

/// A detailed timing of a monitor: the size, rate and clock, with a blanking around them.
fn monitor_timing(
    index: u8,
    (width, height): (u16, u16),
    rate: u16,
    (h_blank, v_blank): (u16, u16),
    pixel_clock_khz: u32,
) -> VideoMode {
    let mut mode = VideoMode::new(width, height, u32::from(rate), false)
        .with_pixel_clock(pixel_clock_khz)
        .with_h_blank(h_blank)
        .with_v_blank(v_blank);
    mode.h_front_porch = h_blank / 4;
    mode.h_sync_width = h_blank / 4;
    mode.v_front_porch = 3;
    mode.v_sync_width = 5;
    dtd(index, mode)
}

// ── sinks ─────────────────────────────────────────────────────────────────────

fn depths(all: &[ColorBitDepth]) -> ColorBitDepths {
    all.iter()
        .fold(ColorBitDepths::default(), |set, &depth| set.with(depth))
}

const UP_TO_12: [ColorBitDepth; 3] = [
    ColorBitDepth::Depth8,
    ColorBitDepth::Depth10,
    ColorBitDepth::Depth12,
];

/// What the displays here are built from, which their sinks borrow.
struct Display {
    modes: Vec<VideoMode>,
    hdr: HdrStaticMetadata,
    audio: [ShortAudioDescriptor; 3],
}

impl Display {
    fn new(modes: impl Into<Vec<VideoMode>>) -> Self {
        let rates =
            AudioSampleRates::HZ_48000 | AudioSampleRates::HZ_96000 | AudioSampleRates::HZ_192000;
        let lpcm = AudioFormatInfo::Lpcm {
            depth_16: true,
            depth_20: true,
            depth_24: true,
        };
        Self {
            modes: modes.into(),
            hdr: HdrStaticMetadata::new(
                HdrEotf::SDR | HdrEotf::ST2084 | HdrEotf::HLG,
                1,
                None,
                None,
                None,
            ),
            audio: [
                ShortAudioDescriptor::new(AudioFormat::Lpcm, 8, rates, lpcm),
                ShortAudioDescriptor::new(AudioFormat::Ac3, 6, rates, AudioFormatInfo::Raw(0)),
                ShortAudioDescriptor::new(
                    AudioFormat::MlpTrueHd,
                    8,
                    rates,
                    AudioFormatInfo::Raw(0),
                ),
            ],
        }
    }

    fn sink(&self, interface: SinkInterface) -> SinkCapabilities<'_> {
        SinkCapabilities::new(interface, SinkModes::listed(&self.modes))
    }
}

/// A 4K television: HDMI 2.1 with FRL to 40 Gbps, DSC, VRR, ALLM and HDR.
fn television() -> Display {
    Display::new([
        dtd(0, vic_to_mode(97).expect("4K60")),
        svd(0, 97),
        svd(1, 118),
        svd(2, 93),
        svd(3, 16),
        svd(4, 4),
        svd(5, 2),
        svd(6, 3),
    ])
}

fn television_sink(display: &Display) -> SinkCapabilities<'_> {
    let mut colors = ColorCapabilities::new();
    colors.rgb444 = depths(&UP_TO_12);
    colors.ycbcr444 = depths(&UP_TO_12);
    colors.ycbcr422 = depths(&[ColorBitDepth::Depth8]);
    colors.ycbcr420 = depths(&UP_TO_12);
    let mut forum = ForumFacts::new();
    forum.max_tmds_mhz = Some(600);
    forum.max_frl_rate = HdmiForumFrl::Rate10Gbps4Lanes;
    forum.scdc_present = true;
    forum.allm = true;
    forum.vrr_min_hz = Some(48);
    forum.vrr_max_hz = Some(120);
    forum.dsc = Some(HdmiForumDsc::new(
        true,
        true,
        false,
        false,
        false,
        false,
        true,
        true,
        HdmiForumFrl::Rate10Gbps4Lanes,
        HdmiDscMaxSlices::Slices8At400Mhz,
        0,
    ));
    let mut sink = display.sink(SinkInterface::Hdmi);
    sink.color_capabilities = colors;
    sink.ycbcr420_capable.insert(97);
    sink.ycbcr420_capable.insert(118);
    sink.edid_version = Some(EdidVersion {
        version: 1,
        revision: 3,
    });
    sink.hdmi_vsdb = true;
    sink.vsdb_max_tmds_mhz = Some(300);
    sink.forum = Some(forum);
    sink.hdr_static = Some(&display.hdr);
    sink.colorimetry = Some(ColorimetryBlock::new(
        ColorimetryFlags::BT2020RGB | ColorimetryFlags::BT2020YCC,
        0,
    ));
    sink.audio = Some(&display.audio);
    sink.basic_audio = true;
    sink.min_v_rate = Some(24);
    sink.max_v_rate = Some(120);
    sink.max_pixel_clock_mhz = Some(1200);
    sink.preference = SinkPreference::new()
        .with_preferred(Some(&display.modes[0]))
        .with_native(Some((3840, 2160)));
    sink
}

/// A 2560x1440 monitor at up to 144 Hz, on TMDS.
fn monitor() -> Display {
    Display::new([
        monitor_timing(0, (2560, 1440), 60, (160, 41), 241_500),
        monitor_timing(1, (2560, 1440), 144, (160, 55), 586_000),
        svd(0, 16),
        svd(1, 63),
        svd(2, 1),
    ])
}

fn monitor_sink(display: &Display) -> SinkCapabilities<'_> {
    let mut colors = ColorCapabilities::new();
    colors.rgb444 = depths(&[ColorBitDepth::Depth8, ColorBitDepth::Depth10]);
    colors.ycbcr444 = depths(&[ColorBitDepth::Depth8, ColorBitDepth::Depth10]);
    colors.ycbcr422 = depths(&[ColorBitDepth::Depth8]);
    let mut forum = ForumFacts::new();
    forum.max_tmds_mhz = Some(600);
    forum.scdc_present = true;
    let mut sink = display.sink(SinkInterface::Hdmi);
    sink.color_capabilities = colors;
    sink.edid_version = Some(EdidVersion {
        version: 1,
        revision: 4,
    });
    sink.base_depth = Some(ColorBitDepth::Depth10);
    sink.hdmi_vsdb = true;
    sink.vsdb_max_tmds_mhz = Some(300);
    sink.forum = Some(forum);
    sink.min_v_rate = Some(48);
    sink.max_v_rate = Some(144);
    sink.preference = SinkPreference::new().with_preferred(Some(&display.modes[0]));
    sink
}

/// A DVI monitor, which states no TMDS rate.
fn dvi_monitor() -> Display {
    Display::new([
        monitor_timing(0, (1680, 1050), 60, (560, 39), 146_250),
        svd(0, 16),
        svd(1, 4),
        svd(2, 1),
        svd(3, 63),
    ])
}

fn dvi_sink(display: &Display) -> SinkCapabilities<'_> {
    let mut colors = ColorCapabilities::new();
    colors.rgb444 = depths(&[ColorBitDepth::Depth8]);
    colors.ycbcr444 = depths(&[ColorBitDepth::Depth8]);
    let mut sink = display.sink(SinkInterface::Dvi);
    sink.color_capabilities = colors;
    sink.preference = SinkPreference::new().with_preferred(Some(&display.modes[0]));
    sink
}

/// An HDMI sink that states no TMDS rate, with a standard timing, which has no pixel clock.
fn unstated() -> Display {
    let mut untimed = VideoMode::new(1024, 768, 60u32, false);
    untimed.source = Some(ModeSource::Standard {
        place: None,
        index: 0,
        dmt_id: None,
    });
    Display::new([svd(0, 97), svd(1, 16), untimed])
}

fn unstated_sink(display: &Display) -> SinkCapabilities<'_> {
    let mut colors = ColorCapabilities::new();
    colors.rgb444 = depths(&[ColorBitDepth::Depth8]);
    let mut sink = display.sink(SinkInterface::Hdmi);
    sink.color_capabilities = colors;
    sink.hdmi_vsdb = true;
    sink
}

// ── sources ───────────────────────────────────────────────────────────────────

fn formats(all: &[ColorBitDepth]) -> Limit<ColorCapabilities> {
    let mut formats = ColorCapabilities::new();
    formats.rgb444 = depths(all);
    formats.ycbcr444 = depths(all);
    formats.ycbcr422 = depths(all);
    formats.ycbcr420 = depths(all);
    Limit::Known(formats)
}

/// A source that states everything.
fn full() -> SourceCapabilities {
    SourceCapabilities::new(600_000, HdmiForumFrl::Rate12Gbps4Lanes)
        .with_formats(formats(&UP_TO_12))
        .with_dsc(Support::Yes(DscCapabilities::new(true, 8, 192)))
        .with_vrr(Support::Yes(SourceVrr::new(None)))
}

/// A source over TMDS to 165 MHz.
fn tmds165() -> SourceCapabilities {
    SourceCapabilities::new(165_000, HdmiForumFrl::NotSupported)
        .with_formats(formats(&UP_TO_12))
        .with_dsc(Support::No)
        .with_vrr(Support::No)
}

fn sources() -> [(&'static str, SourceCapabilities, SignalRequest); 3] {
    [
        ("full", full(), SignalRequest::new()),
        ("tmds165", tmds165(), SignalRequest::new()),
        (
            "unknown",
            SourceCapabilities::unknown(),
            SignalRequest::new(),
        ),
    ]
}

/// HDR10, VRR, ALLM and 8 channels of Dolby TrueHD.
fn everything_asked() -> SignalRequest {
    SignalRequest::new()
        .with_transfer(Eotf::Pq)
        .with_colorimetry(SignalColorimetry::Bt2020)
        .with_vrr(true)
        .with_allm(true)
        .with_audio(Some(AudioStream::new(AudioFormat::MlpTrueHd, 8, 192_000)))
}

// ── the text ──────────────────────────────────────────────────────────────────

fn mode_text(mode: &VideoMode) -> String {
    let scan = if mode.is_interlaced() { 'i' } else { 'p' };
    let rate = mode
        .refresh_rate
        .map_or_else(|| "-".into(), |rate| format!("{:.3}", rate.as_f64()));
    let clock = mode
        .pixel_clock_khz
        .map_or_else(|| "-".into(), |khz| khz.to_string());
    format!("{}x{}{scan}{rate} {clock}kHz", mode.width, mode.height)
}

fn link_text(link: LinkMode) -> String {
    match link {
        LinkMode::Tmds => "tmds".into(),
        LinkMode::Frl { rate, dsc } => {
            let dsc = if dsc.is_some() { "+dsc" } else { "" };
            format!("{rate:?}{dsc}")
        }
        other => panic!("no text for {other:?}"),
    }
}

/// A step of a trace. Of the violations of a declaration left out it holds the first, which is
/// the one every build has.
fn step_text(step: &DecisionStep) -> String {
    match step {
        DecisionStep::Grouped {
            rule,
            order,
            declarations,
            ..
        } => format!("grouped {declarations} by {rule:?}, driven by {order:?}"),
        DecisionStep::DeclarationLeftOut {
            source, violations, ..
        } => {
            let why = violations.as_ref().map(|all| all.first());
            format!("left out {source:?}: {why:?}")
        }
        DecisionStep::Derived(derived) => format!("derived {derived:?}"),
        DecisionStep::PreferenceApplied { preference, .. } => format!("preference {preference:?}"),
        other => panic!("no text for {other:?}"),
    }
}

/// A configuration with its sources, warnings and trace. None of its lists may have more than
/// a build without alloc holds: one with dropped entries is not the same text.
fn config_text(text: &mut String, number: usize, config: &NegotiatedConfig) {
    assert_eq!(config.sources.dropped(), 0, "configuration {number}");
    assert_eq!(config.warnings.dropped(), 0, "configuration {number}");
    assert_eq!(config.trace.dropped(), 0, "configuration {number}");
    assert!(config.sources.len() <= MAX_PERMITTING_SOURCES);
    assert!(config.warnings.len() <= MAX_WARNINGS);
    assert!(config.trace.len() <= MAX_TRACE_STEPS);

    let resolved = &config.resolved;
    let mode = resolved.mode();
    writeln!(
        text,
        "{number} {} {:?} {:?} {} {:?}",
        mode_text(mode),
        resolved.color_encoding,
        resolved.bit_depth,
        link_text(resolved.link),
        resolved.range,
    )
    .unwrap();
    writeln!(
        text,
        "  colorimetry {:?}, transfer {:?}, allm {}, vrr {:?}, repetition {:?}, aspect {:?}",
        resolved.colorimetry,
        resolved.transfer,
        resolved.allm,
        resolved.vrr,
        resolved.pixel_repetition,
        mode.picture_aspect,
    )
    .unwrap();
    for source in config.sources.iter() {
        writeln!(text, "  from {source:?}").unwrap();
    }
    for warning in config.warnings.iter() {
        writeln!(text, "  ! {warning:?}").unwrap();
    }
    for step in config.trace.iter() {
        writeln!(text, "  - {}", step_text(step)).unwrap();
    }
}

/// Each candidate with its verdict: its first violation, or what ranking knows of its
/// warnings. The links of one mode, encoding and depth with one verdict share a line.
fn candidates_text(inputs: Inputs<'_>) -> String {
    let enumerator = DefaultEnumerator::default();
    let mut slots = vec![ModeSlot::EMPTY; inputs.sink.modes.len()];
    enumerator
        .group(inputs.sink.modes, &mut slots)
        .expect("a slot for each mode");
    let builder = NegotiatorBuilder::default();

    let mut text = String::new();
    let mut heading = String::new();
    let mut verdicts: Vec<(String, Vec<String>)> = Vec::new();
    let flush = |text: &mut String, heading: &str, verdicts: &mut Vec<(String, Vec<String>)>| {
        if !verdicts.is_empty() {
            writeln!(text, "{heading}").unwrap();
        }
        for (verdict, links) in verdicts.drain(..) {
            writeln!(text, "  {}: {verdict}", links.join(" ")).unwrap();
        }
    };
    for candidate in enumerator.enumerate(inputs, &slots) {
        let this = format!(
            "{} {:?} {:?}",
            mode_text(candidate.mode),
            candidate.color_encoding,
            candidate.bit_depth
        );
        if this != heading {
            flush(&mut text, &heading, &mut verdicts);
            heading = this;
        }
        let verdict = match builder.check(inputs, &candidate) {
            Ok(warnings) => {
                assert_eq!(warnings.dropped(), 0, "{heading}");
                assert!(warnings.len() <= MAX_WARNINGS);
                format!("accepted {:?}", warnings.facts())
            }
            Err(violations) => format!("{:?}", violations.first()),
        };
        let link = link_text(candidate.link);
        match verdicts.iter_mut().find(|(held, _)| *held == verdict) {
            Some((_, links)) => links.push(link),
            None => verdicts.push((verdict, vec![link])),
        }
    }
    flush(&mut text, &heading, &mut verdicts);
    text
}

fn summary_text(summary: &Summary) -> String {
    format!(
        "accepted {}, rejected {}, preferred {:?}",
        summary.accepted, summary.rejected, summary.preferred
    )
}

/// The first configurations as `rank_into` gives them, and the summary. `best_after` steps
/// through the same, and with alloc `negotiate` begins with them.
fn order_text(inputs: Inputs<'_>) -> String {
    let builder = NegotiatorBuilder::default();
    let mut slots = vec![ModeSlot::EMPTY; inputs.sink.modes.len()];
    let mut out: [Option<NegotiatedConfig>; FIRST] = Default::default();
    let summary = builder
        .rank_into(inputs, &mut slots, &mut out)
        .expect("a slot for each mode");

    let mut text = String::new();
    writeln!(text, "{}", summary_text(&summary)).unwrap();
    let ranked: Vec<String> = out
        .iter()
        .flatten()
        .enumerate()
        .map(|(place, config)| {
            let mut one = String::new();
            config_text(&mut one, place + 1, config);
            one
        })
        .collect();

    let mut cursor = None;
    for place in 0..FIRST {
        let step = builder
            .best_after(inputs, &mut slots, cursor.as_ref())
            .expect("a slot for each mode");
        assert_eq!(summary_text(&step.summary), summary_text(&summary));
        let stepped = step.next.as_ref().map(|(config, _)| {
            let mut one = String::new();
            config_text(&mut one, place + 1, config);
            one
        });
        assert_eq!(stepped.as_ref(), ranked.get(place), "step {}", place + 1);
        cursor = step.next.map(|(_, cursor)| cursor);
        if cursor.is_none() {
            break;
        }
    }

    #[cfg(feature = "alloc")]
    {
        let negotiation = builder.negotiate(inputs);
        assert_eq!(
            summary_text(&negotiation.summary),
            summary_text(&summary),
            "negotiate's summary"
        );
        assert_eq!(negotiation.configs.len().min(FIRST), ranked.len());
        for (place, config) in negotiation.configs.iter().take(FIRST).enumerate() {
            let mut one = String::new();
            config_text(&mut one, place + 1, config);
            assert_eq!(one, ranked[place], "negotiate's {}", place + 1);
        }
    }

    text.extend(ranked);
    text
}

/// The text of one file.
fn negotiation_text(
    sink: &SinkCapabilities<'_>,
    source: &SourceCapabilities,
    request: &SignalRequest,
) -> String {
    let cable = CableCapabilities::unconstrained();
    let inputs = Inputs::new(sink, source, &cable).with_request(request);
    format!(
        "== candidates\n{}== order\n{}",
        candidates_text(inputs),
        order_text(inputs)
    )
}

// ── the files ─────────────────────────────────────────────────────────────────

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/parity")
}

/// Compares `now` with the file `name`, or writes it there where [`UPDATE`] is 1 and the build
/// has alloc.
fn compare(name: &str, now: &str) {
    let path = directory().join(name);
    let update = std::env::var(UPDATE).is_ok_and(|value| value == "1");
    if update && cfg!(feature = "alloc") {
        fs::create_dir_all(directory()).expect("tests/parity/");
        fs::write(&path, now).expect("a file to write");
        return;
    }
    let stored = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n");
    let differs = stored
        .lines()
        .zip(now.lines())
        .position(|(stored, now)| stored != now);
    if let Some(line) = differs {
        panic!(
            "{name} differs first at line {}:\n  file: {}\n  now:  {}",
            line + 1,
            stored.lines().nth(line).unwrap_or_default(),
            now.lines().nth(line).unwrap_or_default()
        );
    }
    assert_eq!(stored, now, "{name}");
}

#[test]
fn the_television_negotiates_alike_in_every_build() {
    let display = television();
    let sink = television_sink(&display);
    for (name, source, request) in sources() {
        let text = negotiation_text(&sink, &source, &request);
        compare(&format!("television.{name}.txt"), &text);
    }
    let text = negotiation_text(&sink, &full(), &everything_asked());
    compare("television.full-requests.txt", &text);
}

#[test]
fn the_monitor_negotiates_alike_in_every_build() {
    let display = monitor();
    let sink = monitor_sink(&display);
    for (name, source, request) in sources() {
        let text = negotiation_text(&sink, &source, &request);
        compare(&format!("monitor.{name}.txt"), &text);
    }
}

#[test]
fn the_dvi_monitor_negotiates_alike_in_every_build() {
    let display = dvi_monitor();
    let sink = dvi_sink(&display);
    for (name, source, request) in sources() {
        let text = negotiation_text(&sink, &source, &request);
        compare(&format!("dvi-monitor.{name}.txt"), &text);
    }
}

#[test]
fn the_sink_that_states_no_tmds_rate_negotiates_alike_in_every_build() {
    let display = unstated();
    let sink = unstated_sink(&display);
    for (name, source, request) in sources() {
        let text = negotiation_text(&sink, &source, &request);
        compare(&format!("unstated.{name}.txt"), &text);
    }
}

// ── lists that overflow without alloc ─────────────────────────────────────────

/// The warnings a rule gives each mode it accepts: 10, and an eleventh on 1080p60 that ranking
/// reads. Each filler says its place.
struct ManyWarnings;

const FILLERS: u16 = 10;

impl ConstraintRule<Violation> for ManyWarnings {
    fn display_name(&self) -> &'static str {
        "many_warnings"
    }

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> Option<Violation> {
        None
    }

    fn warnings(&self, _: Inputs<'_>, config: &CandidateConfig<'_>, warn: &mut dyn FnMut(Warning)) {
        (0..FILLERS).for_each(|place| {
            warn(Warning::RefreshRateRangeInverted {
                min_hz: place,
                max_hz: place,
            });
        });
        if config.mode.refresh_rate.map(|rate| rate.rounded_hz()) == Some(60) {
            warn(Warning::TimingEstimated);
        }
    }
}

/// A rule that takes no declaration but the base block's or the first descriptor's on its own,
/// so that each other one is a step of the trace.
struct FirstOnly;

impl ConstraintRule<Violation> for FirstOnly {
    fn display_name(&self) -> &'static str {
        "first_only"
    }

    fn check(&self, _: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<Violation> {
        let first = config
            .declarations
            .iter()
            .any(|mode| matches!(mode.source, Some(ModeSource::Svd { index: 0 | 24, .. })));
        (!first).then_some(Violation::ModeNotListed)
    }

    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {}
}

/// An HDMI sink taking RGB at 8 bits, so that each mode is one candidate on TMDS.
fn plain_sink(display: &Display) -> SinkCapabilities<'_> {
    let mut colors = ColorCapabilities::new();
    colors.rgb444 = depths(&[ColorBitDepth::Depth8]);
    let mut sink = display.sink(SinkInterface::Hdmi);
    sink.color_capabilities = colors;
    sink
}

/// A source over TMDS that states its formats.
fn plain_source() -> SourceCapabilities {
    SourceCapabilities::new(600_000, HdmiForumFrl::NotSupported).with_formats(formats(&UP_TO_12))
}

/// Calls `with` with the configurations `rank_into` gives `sink` under `builder`, after
/// checking that `best_after` gives the same, and `negotiate` with alloc.
fn ranked<R: ConstraintRule<Violation>>(
    builder: &NegotiatorBuilder<
        Layered<DefaultConstraintEngine, TaggingAdapter<R>>,
        DefaultEnumerator,
    >,
    display: &Display,
    with: impl FnOnce(Vec<NegotiatedConfig>),
) {
    let sink = plain_sink(display);
    let (source, cable) = (plain_source(), CableCapabilities::unconstrained());
    let inputs = Inputs::new(&sink, &source, &cable);
    let mut slots = vec![ModeSlot::EMPTY; sink.modes.len()];
    let mut out: [Option<NegotiatedConfig>; FIRST] = Default::default();
    builder
        .rank_into(inputs, &mut slots, &mut out)
        .expect("a slot for each mode");
    let list: Vec<NegotiatedConfig> = out.into_iter().flatten().collect();

    let mut cursor = None;
    let mut stepped = Vec::new();
    while let Some((config, next)) = builder
        .best_after(inputs, &mut slots, cursor.as_ref())
        .expect("a slot for each mode")
        .next
    {
        stepped.push(format!("{config:?}"));
        cursor = Some(next);
    }
    assert_eq!(
        list.iter().map(|c| format!("{c:?}")).collect::<Vec<_>>(),
        stepped
    );
    #[cfg(feature = "alloc")]
    assert_eq!(
        builder
            .negotiate(inputs)
            .configs
            .iter()
            .map(|c| format!("{c:?}"))
            .collect::<Vec<_>>(),
        stepped
    );
    with(list);
}

fn widths_and_rates(list: &[NegotiatedConfig]) -> Vec<(u16, u32)> {
    list.iter()
        .map(|config| {
            let mode = config.resolved.mode();
            let rate = mode.refresh_rate.expect("a rate").rounded_hz();
            (mode.width, rate)
        })
        .collect()
}

/// Asserts that `stored` is the first of `all`, what a build with alloc stores, and that with
/// `dropped` it is their number. With alloc all are stored; without, `capacity` of them.
fn assert_first_of<T: PartialEq + std::fmt::Debug>(
    (stored, dropped): (Vec<T>, u16),
    all: &[T],
    capacity: usize,
) {
    let held = if cfg!(feature = "alloc") {
        all.len()
    } else {
        capacity.min(all.len())
    };
    assert_eq!(stored, all[..held]);
    assert_eq!(stored.len() + usize::from(dropped), all.len());
}

/// The eleventh warning does not fit without alloc, and moves its configuration down in every
/// build.
#[test]
fn warnings_past_the_capacity_are_counted_and_still_rank() {
    let display = Display::new([svd(0, 16), svd(1, 31)]);
    let builder = NegotiatorBuilder::default().with_extra_rule(ManyWarnings);
    ranked(&builder, &display, |list| {
        // Without the eleventh warning, 60 Hz would be first.
        assert_eq!(widths_and_rates(&list), [(1920, 50), (1920, 60)]);
        let fillers = (0..FILLERS).map(|place| {
            format!("RefreshRateRangeInverted {{ min_hz: {place}, max_hz: {place} }}")
        });
        let all: Vec<String> = fillers.collect();
        for (config, extra) in list.iter().zip([None, Some("TimingEstimated")]) {
            let mut all = all.clone();
            all.extend(extra.map(String::from));
            let warnings = &config.warnings;
            let stored = warnings.iter().map(|w| format!("{w:?}")).collect();
            assert_first_of((stored, warnings.dropped()), &all, MAX_WARNINGS);
        }
    });
}

/// A mode declared ten times has more sources than fit without alloc.
#[test]
fn sources_past_the_capacity_are_counted() {
    let mut modes: Vec<VideoMode> = (0..10).map(|index| svd(index, 16)).collect();
    modes.push(svd(10, 4));
    let display = Display::new(modes);
    ranked(
        &NegotiatorBuilder::default().with_extra_rule(NoRule),
        &display,
        |list| {
            assert_eq!(widths_and_rates(&list), [(1920, 60), (1280, 60)]);
            let declared = |index, vic: u16| ModeSource::Svd {
                block: 1,
                index,
                vic: Vic::new(vic),
            };
            let all: [Vec<ModeSource>; 2] = [
                (0..10).map(|index| declared(index, 16)).collect(),
                vec![declared(10, 4)],
            ];
            for (config, all) in list.iter().zip(all) {
                let sources = &config.sources;
                let stored = sources.iter().copied().collect();
                assert_first_of((stored, sources.dropped()), &all, MAX_PERMITTING_SOURCES);
            }
        },
    );
}

/// A rule that rejects nothing.
struct NoRule;

impl ConstraintRule<Violation> for NoRule {
    fn display_name(&self) -> &'static str {
        "no_rule"
    }

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> Option<Violation> {
        None
    }

    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {}
}

/// A mode declared 24 times, of which one permits it, has a step for each other declaration:
/// more than fit without alloc.
#[test]
fn trace_steps_past_the_capacity_are_counted() {
    let mut modes: Vec<VideoMode> = (0..24).map(|index| svd(index, 16)).collect();
    modes.push(svd(24, 4));
    let display = Display::new(modes);
    let builder = NegotiatorBuilder::default().with_extra_rule(FirstOnly);
    ranked(&builder, &display, |list| {
        assert_eq!(widths_and_rates(&list), [(1920, 60), (1280, 60)]);
        let grouped =
            |count| format!("grouped {count} by Custom(Some(\"same-timing\")), driven by Detail");
        let left_out = (1..24).map(|index| {
            format!(
                "left out Some(Svd {{ block: 1, index: {index}, vic: Vic(16) }}): \
                 Some(TaggedViolation {{ rule: \"first_only\", violation: ModeNotListed }})"
            )
        });
        let ranking = [
            "preference NativeResolution",
            "preference NativeSize(NativeSizeFound { size: (1920, 1080), from: Largest })",
            "preference ColorFidelity",
            "preference Progressive",
        ];
        let mut first = vec![grouped(24)];
        first.extend(left_out);
        first.extend(ranking.map(String::from));
        let mut second = vec![grouped(1)];
        second.extend(ranking[2..].iter().copied().map(String::from));
        for (config, all) in list.iter().zip([first, second]) {
            let trace = &config.trace;
            let stored = trace.iter().map(step_text).collect();
            assert_first_of((stored, trace.dropped()), &all, MAX_TRACE_STEPS);
        }
    });
}
