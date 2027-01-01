//! The order of the negotiation of the EDIDs in `edids/`: that it is a total preorder, that
//! the calls without storage give it too, and what each preset picks first for a television
//! and a monitor.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use concordance::enumerator::{CandidateEnumerator, DefaultEnumerator};
use concordance::ranker::policy::{FidelityOrder, NegotiationPolicy};
use concordance::ranker::{ConfigRanker, DefaultRanker, Ranked, RankingContext};
use concordance::types::source::{DscCapabilities, SourceVrr};
use concordance::{
    CableCapabilities, CandidateConfig, ConfigWarning, Inputs, Limit, ModeSlot, NegotiatorBuilder,
    RankFacts, SignalRequest, SinkCapabilities, SinkConversion, SinkModes, SlotsTooSmall,
    SourceCapabilities, Support,
};
use display_types::cea861::HdmiForumFrl;
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, Eotf, SignalColorimetry,
    SinkInterface, VideoMode,
};
use piaf::{ExtensionLibrary, capabilities_from_edid, parse_edid};

/// The longest list whose configurations are compared two by two.
const LONGEST: usize = 400;

const PRESETS: [NegotiationPolicy; 3] = [
    NegotiationPolicy::BEST_QUALITY,
    NegotiationPolicy::BEST_PERFORMANCE,
    NegotiationPolicy::POWER_SAVING,
];

fn edids() -> Vec<PathBuf> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("edids");
    let mut edids: Vec<PathBuf> = fs::read_dir(directory)
        .expect("edids/")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "bin"))
        .collect();
    edids.sort();
    edids
}

/// Runs `with` on the sink that the EDID at `path` gives.
fn with_sink(path: &Path, with: impl FnOnce(&SinkCapabilities<'_>)) {
    let library = ExtensionLibrary::with_standard_handlers();
    let bytes = fs::read(path).expect("readable EDID");
    let parsed = parse_edid(&bytes, &library).expect("a valid EDID");
    let caps = capabilities_from_edid(&parsed, &library);
    let (sink, _) =
        SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
    with(&sink);
}

fn source(max_tmds_khz: u32, max_frl: HdmiForumFrl) -> SourceCapabilities {
    let depths = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    let mut formats = ColorCapabilities::default();
    formats.rgb444 = depths;
    formats.ycbcr444 = depths;
    formats.ycbcr422 = depths;
    formats.ycbcr420 = depths;
    SourceCapabilities::new(max_tmds_khz, max_frl)
        .with_formats(Limit::Known(formats))
        .with_dsc(Support::No)
        .with_vrr(Support::Yes(SourceVrr::new(None)))
}

fn hdmi21() -> SourceCapabilities {
    source(600_000, HdmiForumFrl::Rate12Gbps4Lanes)
}

fn hdr10() -> SignalRequest {
    SignalRequest::new()
        .with_transfer(Eotf::Pq)
        .with_colorimetry(SignalColorimetry::Bt2020)
}

#[test]
fn each_list_is_in_the_order_of_a_total_preorder() {
    let cable = CableCapabilities::unconstrained();
    let mut compared = 0;
    for edid in edids() {
        with_sink(&edid, |sink| {
            for (name, source, request) in &ends() {
                let inputs = Inputs::new(sink, source, &cable).with_request(request);
                // The order does not change which configurations are accepted, so one
                // negotiation tells the length of the list under every policy.
                let length = NegotiatorBuilder::default().negotiate(inputs).configs.len();
                if length > LONGEST {
                    continue;
                }
                for preset in PRESETS {
                    for fidelity_order in [FidelityOrder::Desktop, FidelityOrder::DepthFirst] {
                        let mut policy = preset;
                        policy.fidelity_order = fidelity_order;
                        policy.prefer_vrr = request.vrr;
                        let list = NegotiatorBuilder::default()
                            .with_policy(policy)
                            .negotiate(inputs)
                            .configs;
                        assert_eq!(list.len(), length);
                        // With alloc every warning is stored, so they give the facts.
                        for config in &list {
                            let stored = config
                                .warnings
                                .iter()
                                .fold(RankFacts::empty(), |all, warning| all | warning.facts());
                            assert_eq!(config.warnings.facts(), stored);
                        }
                        compared += 1;
                        let context = RankingContext::new(
                            &policy,
                            sink,
                            list.iter().map(|config| &config.resolved),
                        );
                        let ranked: Vec<Ranked<'_>> = list
                            .iter()
                            .map(|config| Ranked::new(&config.resolved, config.warnings.facts()))
                            .collect();
                        for (place, earlier) in ranked.iter().enumerate() {
                            for later in &ranked[place..] {
                                let order = DefaultRanker.compare(earlier, later, &context);
                                let what = || {
                                    format!(
                                        "{} {name} {policy:?}: {:?} and {:?}",
                                        edid.display(),
                                        earlier.config,
                                        later.config
                                    )
                                };
                                assert_ne!(order, Ordering::Greater, "{}", what());
                                assert_eq!(
                                    DefaultRanker.compare(later, earlier, &context),
                                    order.reverse(),
                                    "{}",
                                    what()
                                );
                            }
                        }
                    }
                }
            }
        });
    }
    assert!(compared > 100, "{compared}");
}

/// The sources and what they ask for, by name.
fn ends() -> [(&'static str, SourceCapabilities, SignalRequest); 4] {
    [
        ("hdmi21", hdmi21(), SignalRequest::new()),
        (
            "tmds340",
            source(340_000, HdmiForumFrl::NotSupported),
            SignalRequest::new(),
        ),
        (
            "frl24dsc",
            source(600_000, HdmiForumFrl::Rate6Gbps4Lanes)
                .with_dsc(Support::Yes(DscCapabilities::new(true, 8, 192))),
            SignalRequest::new(),
        ),
        ("requests", hdmi21(), hdr10().with_allm(true).with_vrr(true)),
    ]
}

/// The default enumerator, yielding its candidates and then all of them again.
#[derive(Default)]
struct Twice(DefaultEnumerator);

impl CandidateEnumerator for Twice {
    type Iter<'a> = std::vec::IntoIter<CandidateConfig<'a>>;

    fn group(&self, modes: SinkModes<'_>, slots: &mut [ModeSlot]) -> Result<(), SlotsTooSmall> {
        self.0.group(modes, slots)
    }

    fn one_mode(&self, a: &VideoMode, b: &VideoMode) -> bool {
        self.0.one_mode(a, b)
    }

    fn enumerate<'a>(&'a self, inputs: Inputs<'a>, slots: &'a [ModeSlot]) -> Self::Iter<'a> {
        let once: Vec<_> = self.0.enumerate(inputs, slots).collect();
        once.iter()
            .chain(&once)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
    }
}

/// A list up to this long is stepped down to its end with `best_after`, a longer one for
/// [`STEPS`] steps: each step walks every candidate.
const STEPPED_WHOLE: usize = 20;
const STEPS: usize = 3;

/// Compares `rank_into` and `best_after` with `negotiate`: the configurations with their
/// warnings, sources and traces, and the summary. Returns the length of the list.
fn compare<En: CandidateEnumerator + Sync>(
    builder: &NegotiatorBuilder<concordance::engine::DefaultConstraintEngine, En>,
    inputs: Inputs<'_>,
    what: &str,
) -> usize {
    let negotiation = builder.negotiate(inputs);
    let all: Vec<String> = negotiation
        .configs
        .iter()
        .map(|config| format!("{config:?}"))
        .collect();
    let summary = format!("{:?}", negotiation.summary);
    let mut slots = vec![ModeSlot::EMPTY; inputs.sink.modes.len()];
    for room in [1, 3, all.len() + 1] {
        let mut out: Vec<_> = (0..room).map(|_| None).collect();
        let ranked = builder
            .rank_into(inputs, &mut slots, &mut out)
            .expect("a slot for each mode");
        assert_eq!(format!("{ranked:?}"), summary, "{what}");
        let held = out.iter().flatten().map(|config| format!("{config:?}"));
        assert!(
            held.eq(all.iter().take(room).cloned()),
            "{what} room {room}"
        );
    }
    let steps = if all.len() <= STEPPED_WHOLE {
        // One past the end, which gives none.
        all.len() + 1
    } else {
        STEPS
    };
    let mut cursor = None;
    for step in 0..steps {
        let after = builder
            .best_after(inputs, &mut slots, cursor.as_ref())
            .expect("a slot for each mode");
        assert_eq!(
            format!("{:?}", after.summary),
            summary,
            "{what} step {step}"
        );
        let config = after.next.as_ref().map(|(config, _)| format!("{config:?}"));
        assert_eq!(config.as_ref(), all.get(step), "{what} step {step}");
        cursor = after.next.map(|(_, cursor)| cursor);
        if cursor.is_none() {
            break;
        }
    }
    all.len()
}

#[test]
fn the_calls_without_storage_give_the_order_of_negotiate() {
    let cable = CableCapabilities::unconstrained();
    let mut compared = 0;
    let mut whole = 0;
    for edid in edids() {
        with_sink(&edid, |sink| {
            for (name, source, request) in &ends() {
                let inputs = Inputs::new(sink, source, &cable).with_request(request);
                for preset in PRESETS {
                    let mut policy = preset;
                    policy.prefer_vrr = request.vrr;
                    let what = format!("{} {name} {policy:?}", edid.display());
                    let length = compare(
                        &NegotiatorBuilder::default().with_policy(policy),
                        inputs,
                        &what,
                    );
                    let twice = compare(
                        &NegotiatorBuilder::default()
                            .with_policy(policy)
                            .with_enumerator(Twice::default()),
                        inputs,
                        &what,
                    );
                    assert_eq!(twice, length, "{what}");
                    compared += 1;
                    // The preset and the repeats leave the length as it is, so a short list is
                    // stepped to its end under every preset and by both enumerators.
                    whole += usize::from(length <= STEPPED_WHOLE);
                }
            }
        });
    }
    assert!(compared > 100, "{compared}");
    assert!(whole > 50, "{whole}");
}

/// Width, refresh rate in whole hertz, encoding, depth.
type Pick = (u16, u32, ColorFormat, ColorBitDepth);

/// The first configuration of each preset for `edid` and an HDMI 2.1 source.
fn first_picks(edid: &str, request: &SignalRequest) -> [Pick; 3] {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("edids")
        .join(edid);
    let mut picks = Vec::new();
    with_sink(&path, |sink| {
        let (source, cable) = (hdmi21(), CableCapabilities::unconstrained());
        for preset in PRESETS {
            let inputs = Inputs::new(sink, &source, &cable).with_request(request);
            let list = NegotiatorBuilder::default()
                .with_policy(preset)
                .negotiate(inputs)
                .configs;
            let first = &list[0].resolved;
            let mode = first.mode();
            picks.push((
                mode.width,
                mode.refresh_rate.expect("a rate").rounded_hz(),
                first.color_encoding,
                first.bit_depth,
            ));
        }
    });
    picks.try_into().expect("a pick for each preset")
}

/// A 4K television that takes 144 Hz, and RGB at 10 bits at that rate.
#[test]
fn each_preset_picks_its_first_for_a_television() {
    use ColorBitDepth::{Depth8, Depth10};
    use ColorFormat::{Rgb444, YCbCr422};
    let television = "lg_tv_sscr2_gsm.bin";
    assert_eq!(
        first_picks(television, &SignalRequest::new()),
        [
            // Full colour first, then the fastest, then the deepest that fits.
            (3840, 144, Rgb444, Depth10),
            // The fastest, then full colour before 4:2:2 at 12 bits.
            (3840, 144, Rgb444, Depth10),
            // The slowest, and RGB, which takes the bits 4:2:2 does: no 4:2:0 at 24 Hz.
            (3840, 24, Rgb444, Depth8),
        ]
    );
    assert_eq!(
        first_picks(television, &hdr10()),
        [
            (3840, 144, Rgb444, Depth10),
            (3840, 144, Rgb444, Depth10),
            // HDR is not sent below 10 bits, where 4:2:2 takes fewer than RGB.
            (3840, 24, YCbCr422, Depth10),
        ]
    );
}

/// A 2560x1440 monitor on TMDS.
#[test]
fn each_preset_picks_its_first_for_a_monitor() {
    use ColorBitDepth::{Depth8, Depth10};
    use ColorFormat::{Rgb444, YCbCr422};
    let monitor = "lg_ultragear_gsm.bin";
    assert_eq!(
        first_picks(monitor, &SignalRequest::new()),
        [
            (2560, 100, Rgb444, Depth10),
            (2560, 100, Rgb444, Depth10),
            (2560, 60, Rgb444, Depth8),
        ]
    );
    assert_eq!(
        first_picks(monitor, &hdr10()),
        [
            (2560, 100, Rgb444, Depth10),
            (2560, 100, Rgb444, Depth10),
            (2560, 60, YCbCr422, Depth10),
        ]
    );
}
