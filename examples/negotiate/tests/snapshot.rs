//! The negotiation of the EDIDs in `edids/`, compared with the text in `snapshots/`: what
//! is offered, in which order, and what is rejected. `doc/testing.md` says how to read and
//! update the files.
//!
//! The text is written here value by value, not with `Debug` or `Display` of the types of
//! other crates, so that only a change in what is negotiated changes a file. A value with no
//! text here fails the test.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use concordance::engine::checks::FrlAudioLoad;
use concordance::frl::{
    Assumptions, AudioLoad, AudioPacketType, FrlShortfall, FrlUnverified, UnmodelledAudio,
};
use concordance::output::trace::DecisionStep;
use concordance::resolver::{
    AllmReason, AspectReason, ColorimetryReason, RangeReason, RepetitionReason, TransferReason,
    VrrReason,
};
use concordance::types::source::{DscCapabilities, SourceVrr};
use concordance::{
    AudioUnsupported, CableCapabilities, Derived, HdrMissing, Inputs, Limit, Negotiation,
    NegotiatorBuilder, RuleOptions, SignalRequest, SinkBuildWarning, SinkCapabilities,
    SinkConversion, SourceCapabilities, Support, UnknownLimits, VrrObstacle, Warning,
    ranker::policy::NegotiationPolicy,
};
use display_types::SinkInterface;
use display_types::cea861::{
    AudioFormat, AudioFormatInfo, AudioSampleRates, ForumBlocks, HdmiForumFrl, HdrEotf,
    ShortAudioDescriptor,
};
use display_types::{
    AudioStream, ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, DescriptorPlace,
    DisplayIdContainer, DisplayIdTiming, DscConfig, DtdArea, Eotf, FrlRate, LinkMode, ModeSource,
    PictureAspect, ResolvedDisplayConfig, Scan, SignalColorimetry, SignalRange, StereoMode,
    TimingCode, VideoMode, Vrr,
};
use piaf::{ExtensionLibrary, capabilities_from_edid, parse_edid};

/// The environment variable that rewrites the files instead of comparing with them.
const UPDATE: &str = "UPDATE_SNAPSHOTS";

/// The command that rewrites the files, from the repository's root.
const UPDATE_COMMAND: &str =
    "UPDATE_SNAPSHOTS=1 cargo test --manifest-path examples/negotiate/Cargo.toml";

/// How many differing lines of a file a failure prints.
const SHOWN: usize = 5;

/// How many lines of a preset's list the file of a cut source holds.
const CUT: usize = 60;

/// A source negotiated for.
struct Source {
    name: &'static str,
    capabilities: SourceCapabilities,
    /// How many lines of each preset's list the file holds, `None` for all of them.
    cut: Option<usize>,
    /// What is asked to be sent.
    request: SignalRequest,
}

/// The name of the source that asks for HDR10 and ALLM. It is negotiated for the EDIDs that
/// declare an HDR transfer function only.
const HDR10: &str = "hdmi21-hdr10";

/// The name of the source that asks for VRR. It is negotiated for the EDIDs whose HDMI Forum
/// block states a VRR range only.
const VRR: &str = "hdmi21-vrr";

/// The name of the source that sends 8 channels of Dolby TrueHD. It is negotiated for the
/// EDIDs whose HDMI Forum block states an FRL rate only, where audio takes link capacity.
const AUDIO: &str = "hdmi21-audio";

/// The sources negotiated for. Three state everything and do not compress: a name, the TMDS
/// limit in kHz and the FRL rate. `frl24dsc` compresses and `unknown` states nothing; their
/// lists are long and cut. `hdmi21-hdr10` is `hdmi21` asking for PQ, BT.2020 and ALLM, and
/// `hdmi21-vrr` is `hdmi21` asking for VRR. `hdmi21-audio` is `hdmi21` with a stream stated,
/// its list cut.
fn sources() -> [Source; 8] {
    let stating = |max_tmds_khz, max_frl| {
        SourceCapabilities::new(max_tmds_khz, max_frl)
            .with_formats(Limit::Known(every_format()))
            .with_dsc(Support::No)
            .with_vrr(Support::Yes(SourceVrr::new(None)))
    };
    let whole = |name, max_tmds_khz, max_frl| Source {
        name,
        capabilities: stating(max_tmds_khz, max_frl),
        cut: None,
        request: SignalRequest::new(),
    };
    let hdr10 = SignalRequest::new()
        .with_transfer(Eotf::Pq)
        .with_colorimetry(SignalColorimetry::Bt2020)
        .with_allm(true);
    [
        whole("hdmi21", 600_000, HdmiForumFrl::Rate12Gbps4Lanes),
        whole("tmds340", 340_000, HdmiForumFrl::NotSupported),
        whole("tmds165", 165_000, HdmiForumFrl::NotSupported),
        Source {
            name: "frl24dsc",
            capabilities: stating(600_000, HdmiForumFrl::Rate6Gbps4Lanes)
                .with_dsc(Support::Yes(DscCapabilities::new(true, 8, 192))),
            cut: Some(CUT),
            request: SignalRequest::new(),
        },
        Source {
            name: "unknown",
            capabilities: SourceCapabilities::unknown(),
            cut: Some(CUT),
            request: SignalRequest::new(),
        },
        Source {
            request: hdr10,
            ..whole(HDR10, 600_000, HdmiForumFrl::Rate12Gbps4Lanes)
        },
        Source {
            request: SignalRequest::new().with_vrr(true),
            ..whole(VRR, 600_000, HdmiForumFrl::Rate12Gbps4Lanes)
        },
        Source {
            request: SignalRequest::new().with_audio(Some(AudioStream::new(
                AudioFormat::MlpTrueHd,
                8,
                192_000,
            ))),
            cut: Some(CUT),
            ..whole(AUDIO, 600_000, HdmiForumFrl::Rate12Gbps4Lanes)
        },
    ]
}

const PRESETS: [(&str, NegotiationPolicy); 3] = [
    ("best_quality", NegotiationPolicy::BEST_QUALITY),
    ("best_performance", NegotiationPolicy::BEST_PERFORMANCE),
    ("power_saving", NegotiationPolicy::POWER_SAVING),
];

#[test]
fn the_negotiation_of_each_edid_matches_its_snapshot() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let snapshots = root.join("snapshots");
    let update = std::env::var(UPDATE).is_ok_and(|value| value == "1");

    let mut expected = BTreeMap::new();
    let edids: Vec<PathBuf> = files(&root.join("edids"))
        .into_iter()
        .filter(|path| path.file_name().is_some_and(|name| name != "README.md"))
        .collect();
    assert!(!edids.is_empty(), "no EDIDs in edids/");
    for edid in &edids {
        assert!(
            edid.extension().is_some_and(|extension| extension == "bin"),
            "{} is not a .bin file",
            edid.display()
        );
        let stem = edid
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("a UTF-8 name");
        let library = ExtensionLibrary::with_standard_handlers();
        let bytes = fs::read(edid).expect("readable EDID");
        let parsed = parse_edid(&bytes, &library)
            .unwrap_or_else(|error| panic!("{}: {error}", edid.display()));
        let caps = capabilities_from_edid(&parsed, &library);
        // Every EDID is negotiated as HDMI. Those with no HDMI VSDB state DisplayPort and a
        // driver would take them as DVI (`doc/testing.md`).
        let (sink, warnings) =
            SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
        let hdr = HdrEotf::HDR.union(HdrEotf::ST2084).union(HdrEotf::HLG);
        let declares_hdr = sink
            .hdr_static
            .is_some_and(|block| block.eotf.intersects(hdr));
        let states_vrr = sink
            .forum
            .is_some_and(|forum| forum.vrr_min_hz.is_some_and(|hz| hz > 0));
        let states_frl = sink
            .forum
            .is_some_and(|forum| forum.max_frl_rate != HdmiForumFrl::NotSupported);
        for source in sources() {
            if source.name == HDR10 && !declares_hdr
                || source.name == VRR && !states_vrr
                || source.name == AUDIO && !states_frl
            {
                continue;
            }
            expected.insert(
                format!("{stem}.{}.txt", source.name),
                snapshot(&sink, &warnings, &source),
            );
        }
    }

    let present: BTreeSet<String> = if snapshots.is_dir() {
        files(&snapshots)
            .iter()
            .map(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .expect("a UTF-8 name")
                    .to_owned()
            })
            .collect()
    } else {
        BTreeSet::new()
    };

    if update {
        fs::create_dir_all(&snapshots).expect("snapshots/ can be made");
        for name in present.iter().filter(|name| !expected.contains_key(*name)) {
            fs::remove_file(snapshots.join(name)).expect("a stale snapshot can be removed");
        }
        for (name, text) in &expected {
            fs::write(snapshots.join(name), text).expect("a snapshot can be written");
        }
        return;
    }

    let mut failures = String::new();
    for name in present.iter().filter(|name| !expected.contains_key(*name)) {
        writeln!(failures, "snapshots/{name}: no EDID and source give it").unwrap();
    }
    for (name, text) in &expected {
        if !present.contains(name) {
            writeln!(failures, "snapshots/{name}: missing").unwrap();
            continue;
        }
        let stored = fs::read_to_string(snapshots.join(name)).expect("readable snapshot");
        if stored != *text {
            writeln!(failures, "snapshots/{name}: {}", difference(&stored, text)).unwrap();
        }
    }
    assert!(
        failures.is_empty(),
        "\n{failures}\nTo rewrite the snapshots: {UPDATE_COMMAND}\n"
    );
}

/// The stream an `AudioExceedsLink` warning says fits, asked for, gives the same
/// configuration with no warning that the video alone does not have.
#[test]
fn the_stream_said_to_fit_does_fit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cable = CableCapabilities::unconstrained();
    let mut checked = 0;
    for edid in files(&root.join("edids")) {
        if edid.extension().is_none_or(|extension| extension != "bin") {
            continue;
        }
        let library = ExtensionLibrary::with_standard_handlers();
        let bytes = fs::read(&edid).expect("readable EDID");
        let parsed = parse_edid(&bytes, &library).expect("a parsable EDID");
        let caps = capabilities_from_edid(&parsed, &library);
        let (sink, _) =
            SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, SinkConversion::new());
        for rate in [
            HdmiForumFrl::Rate3Gbps3Lanes,
            HdmiForumFrl::Rate6Gbps4Lanes,
            HdmiForumFrl::Rate12Gbps4Lanes,
        ] {
            let source = SourceCapabilities::new(600_000, rate)
                .with_formats(Limit::Known(every_format()))
                .with_dsc(Support::No);
            checked += said_to_fit(&sink, &source, &cable);
        }
    }
    assert!(checked > 0, "no EDID gives a stream that fits");
}

/// Checks each stream said to fit between these ends; returns how many configurations name
/// one.
fn said_to_fit(
    sink: &SinkCapabilities,
    source: &SourceCapabilities,
    cable: &CableCapabilities,
) -> usize {
    let inputs = Inputs::new(sink, source, cable);
    let negotiate = |inputs: Inputs<'_>| {
        NegotiatorBuilder::default()
            .negotiate_with_log(inputs)
            .0
            .configs
    };
    let mut said: BTreeMap<(u8, u32), Vec<String>> = BTreeMap::new();
    for config in negotiate(inputs) {
        for warning in config.warnings.iter() {
            if let Warning::AudioExceedsLink {
                fits: Some(stream), ..
            } = warning
            {
                said.entry((stream.channels, stream.sample_rate_hz))
                    .or_default()
                    .push(format!("{:?}", config.resolved));
            }
        }
    }
    let texts = |inputs: Inputs<'_>| -> BTreeMap<String, BTreeSet<String>> {
        negotiate(inputs)
            .iter()
            .map(|config| {
                let warnings = config.warnings.iter().map(warning).collect();
                (format!("{:?}", config.resolved), warnings)
            })
            .collect()
    };
    let none = RuleOptions::new().with_frl_audio_load(FrlAudioLoad::None);
    let video = texts(inputs.with_rules(&none));
    let mut checked = 0;
    for ((channels, rate), configs) in said {
        let stream = AudioStream::new(AudioFormat::Lpcm, channels, rate);
        let request = SignalRequest::new().with_audio(Some(stream));
        let asked = texts(inputs.with_request(&request));
        for config in configs {
            let warnings = asked
                .get(&config)
                .unwrap_or_else(|| panic!("{channels}ch {rate}Hz is refused: {config}"));
            assert!(
                warnings.is_subset(&video[&config]),
                "{channels}ch {rate}Hz: {warnings:?} against {:?}",
                video[&config]
            );
            checked += 1;
        }
    }
    checked
}

/// Every encoding at every depth.
fn every_format() -> ColorCapabilities {
    let depths = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth6)
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12)
        .with(ColorBitDepth::Depth14)
        .with(ColorBitDepth::Depth16);
    let mut formats = ColorCapabilities::default();
    formats.rgb444 = depths;
    formats.ycbcr444 = depths;
    formats.ycbcr422 = depths;
    formats.ycbcr420 = depths;
    formats
}

/// The files of `directory`, sorted.
fn files(directory: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    paths.sort();
    paths
}

/// The lines only in `stored` and those only in `now`, each counted, with the first of them and
/// their numbers. Where there are none, the files hold the same lines in another order.
fn difference(stored: &str, now: &str) -> String {
    let stored: Vec<&str> = stored.split('\n').collect();
    let now: Vec<&str> = now.split('\n').collect();
    let removed = only_in(&stored, &now);
    let added = only_in(&now, &stored);

    if removed.is_empty() && added.is_empty() {
        let first = stored.iter().zip(&now).take_while(|(a, b)| a == b).count();
        return format!(
            "only the order differs, first at line {}\n    - {}\n    + {}",
            first + 1,
            stored[first],
            now[first]
        );
    }
    let mut text = format!(
        "{} line(s) only in the stored file, {} only in the new one",
        removed.len(),
        added.len()
    );
    for (sign, lines) in [('-', removed), ('+', added)] {
        for (number, line) in lines.into_iter().take(SHOWN) {
            write!(text, "\n  {sign} line {number}: {line}").unwrap();
        }
    }
    text
}

/// The lines of `lines` that `other` has fewer of, with their numbers from 1. Of equal lines,
/// the last are the ones left over.
fn only_in<'a>(lines: &[&'a str], other: &[&str]) -> Vec<(usize, &'a str)> {
    let mut unmatched = BTreeMap::new();
    for line in other {
        *unmatched.entry(*line).or_insert(0usize) += 1;
    }
    let mut only = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        match unmatched.get_mut(line) {
            Some(left) if *left > 0 => *left -= 1,
            _ => only.push((index + 1, *line)),
        }
    }
    only
}

/// The file of one EDID and source.
fn snapshot(sink: &SinkCapabilities, warnings: &[SinkBuildWarning], source: &Source) -> String {
    let cable = CableCapabilities::unconstrained();
    let mut text = String::from("conversion warnings:\n");
    for warning in warnings {
        writeln!(text, "{}", conversion_warning(warning)).unwrap();
    }

    let mut rejections = None;
    let mut lists = String::new();
    for (name, policy) in PRESETS {
        let (
            Negotiation {
                configs: accepted, ..
            },
            rejected,
        ) = NegotiatorBuilder::default()
            .with_policy(policy)
            .negotiate_with_log(
                Inputs::new(sink, &source.capabilities, &cable).with_request(&source.request),
            );
        let mut by_rule = BTreeMap::new();
        for candidate in &rejected {
            *by_rule
                .entry(candidate.violations[0].rule)
                .or_insert(0usize) += 1;
        }
        let first = rejections.get_or_insert_with(|| by_rule.clone());
        assert_eq!(*first, by_rule, "rejections depend on the preset");

        writeln!(lists, "\n{name}: {}", accepted.len()).unwrap();
        let lines: Vec<String> = accepted
            .iter()
            .map(|config| {
                line(
                    &config.resolved,
                    config.sources.iter(),
                    config.warnings.iter(),
                    config.trace.iter(),
                )
            })
            .collect();
        lists.push_str(&list(&lines, source.cut));
    }

    text.push_str("\nrejections by first rule:\n");
    for (rule, count) in rejections.expect("there are presets") {
        writeln!(text, "{rule} {count}").unwrap();
    }
    text.push_str(&lists);
    text
}

/// The lines of a list, the first `cut` of them where there are more, followed by how many
/// the file leaves out.
fn list(lines: &[String], cut: Option<usize>) -> String {
    let shown = cut.map_or(lines.len(), |cut| cut.min(lines.len()));
    let mut text = String::new();
    for line in &lines[..shown] {
        writeln!(text, "{line}").unwrap();
    }
    let left_out = lines.len() - shown;
    if left_out > 0 {
        writeln!(text, "... {left_out} more").unwrap();
    }
    text
}

fn conversion_warning(warning: &SinkBuildWarning) -> String {
    match warning {
        // Its `Display` shows the descriptor with `Debug`.
        SinkBuildWarning::AudioDescriptorWithoutSampleRate(descriptor) => {
            format!(
                "audio-without-sample-rate {} {}ch rates={:#04x} {}",
                audio_format(descriptor.format),
                descriptor.max_channels,
                descriptor.sample_rates.bits(),
                format_info(descriptor.format_info),
            )
        }
        SinkBuildWarning::ContradictoryYcbcr420(_)
        | SinkBuildWarning::DisplayIdPreferredDropped(_)
        | SinkBuildWarning::Ycbcr420DepthsWithoutModes(_) => warning.to_string(),
        _ => panic!("no text for the conversion warning {warning:?}"),
    }
}

/// One configuration: what it says, and the derived values its trace gives a reason for. A
/// value `ResolvedDisplayConfig::new` would give is left out, as are a repetition of 0 and a
/// mode without stereo or aspect. A configuration with a value beyond those written here
/// fails the test.
fn line<'a>(
    config: &ResolvedDisplayConfig,
    sources: impl IntoIterator<Item = &'a ModeSource>,
    warnings: impl IntoIterator<Item = &'a Warning>,
    trace: impl IntoIterator<Item = &'a DecisionStep>,
) -> String {
    let mode = config.mode();
    let mut text = format!(
        "{} {} {} {} {}",
        timing(mode),
        encoding(config.color_encoding),
        depth(config.bit_depth),
        link(config.link),
        range(config.range),
    );

    let default = ResolvedDisplayConfig::new(
        mode.clone(),
        config.color_encoding,
        config.bit_depth,
        config.link,
        config.range,
    );
    if config.colorimetry != default.colorimetry {
        write!(text, " colorimetry={}", colorimetry(config.colorimetry)).unwrap();
    }
    if config.transfer != default.transfer {
        write!(text, " transfer={}", transfer(config.transfer)).unwrap();
    }
    if config.allm != default.allm {
        write!(text, " allm={}", config.allm).unwrap();
    }
    if config.vrr != default.vrr {
        write!(text, " vrr={}", vrr(config.vrr)).unwrap();
    }
    // Not a `let` chain, which Rust 1.85 does not have.
    let stated = config.pixel_repetition.filter(|copies| copies.get() > 0);
    if let Some(copies) = stated {
        write!(text, " repetition={}", copies.get()).unwrap();
    }
    // `ResolvedDisplayConfig` can gain fields: built again from the values written here, it
    // must be the one given.
    let mut rebuilt = default
        .with_colorimetry(config.colorimetry)
        .with_transfer(config.transfer)
        .with_allm(config.allm)
        .with_vrr(config.vrr);
    if let Some(copies) = config.pixel_repetition {
        rebuilt = rebuilt.with_pixel_repetition(copies);
    }
    assert_eq!(
        rebuilt, *config,
        "the configuration has a value with no text"
    );
    if mode.stereo != StereoMode::None {
        write!(text, " stereo={}", stereo(mode.stereo)).unwrap();
    }
    if let Some(picture) = mode.picture_aspect {
        write!(text, " aspect={}", aspect(picture)).unwrap();
    }

    let sources: Vec<String> = sources.into_iter().map(source).collect();
    write!(text, " [{}]", sources.join(" ")).unwrap();
    for warning in warnings {
        write!(text, " ! {}", self::warning(warning)).unwrap();
    }
    for step in trace {
        if let DecisionStep::Derived(step) = step {
            write!(text, " derived={}", derived(*step)).unwrap();
        }
    }
    text
}

/// A derived value and why it is that one.
fn derived(step: Derived) -> String {
    match step {
        Derived::Range { value, reason } => {
            let reason = match reason {
                RangeReason::Requested => "requested",
                RangeReason::FormatDefault => "format-default",
                RangeReason::RgbRange => "rgb-setting",
                RangeReason::DviCeRange => "dvi-ce-setting",
                RangeReason::YcbcrRange => "ycbcr-setting",
                _ => panic!("no text for the reason {reason:?}"),
            };
            format!("range:{}:{reason}", range(value))
        }
        Derived::PixelRepetition { value, reason } => {
            let reason = match reason {
                RepetitionReason::Requested => "requested",
                RepetitionReason::Lowest => "lowest",
                RepetitionReason::Widened => "widened",
                _ => panic!("no text for the reason {reason:?}"),
            };
            format!("repetition:{}:{reason}", value.get())
        }
        Derived::PictureAspect { value, reason } => {
            let reason = match reason {
                AspectReason::Requested => "requested",
                AspectReason::Widescreen => "widescreen",
                AspectReason::LowerVic => "lower-vic",
                AspectReason::NoneOfAVic => "none-of-a-vic",
                _ => panic!("no text for the reason {reason:?}"),
            };
            format!("aspect:{}:{reason}", value.map_or("none", aspect))
        }
        Derived::Transfer { value, reason } => {
            let reason = match reason {
                TransferReason::Requested => "requested",
                TransferReason::Refused => "refused",
                _ => panic!("no text for the reason {reason:?}"),
            };
            format!("transfer:{}:{reason}", transfer(value))
        }
        Derived::Colorimetry { value, reason } => {
            let reason = match reason {
                ColorimetryReason::Requested => "requested",
                ColorimetryReason::Refused => "refused",
                ColorimetryReason::FollowsTransfer => "follows-transfer",
                _ => panic!("no text for the reason {reason:?}"),
            };
            format!("colorimetry:{}:{reason}", colorimetry(value))
        }
        Derived::Allm { value, reason } => {
            let reason = match reason {
                AllmReason::Requested => "requested",
                AllmReason::Refused => "refused",
                AllmReason::FollowsVrr => "follows-vrr",
                _ => panic!("no text for the reason {reason:?}"),
            };
            format!("allm:{value}:{reason}")
        }
        Derived::Vrr { value, reason } => {
            let reason = match reason {
                VrrReason::Requested => "requested".to_owned(),
                VrrReason::NotRequested => "not-requested".to_owned(),
                VrrReason::Refused(why) => format!("refused:{}", obstacle(why)),
                _ => panic!("no text for the reason {reason:?}"),
            };
            format!("vrr:{}:{reason}", vrr(value))
        }
        _ => panic!("no text for the derived value {step:?}"),
    }
}

/// Size, `p` or `i`, rate in Hz to the millihertz and pixel clock in kHz.
fn timing(mode: &VideoMode) -> String {
    let scan = match mode.scan {
        Scan::Progressive => 'p',
        Scan::Interlaced(_) => 'i',
    };
    let rate = mode.refresh_rate.map_or_else(
        || "-".to_owned(),
        |rate| {
            let denom = u64::from(rate.denom());
            let millihertz = (u64::from(rate.numer()) * 1000 + denom / 2) / denom;
            format!("{}.{:03}", millihertz / 1000, millihertz % 1000)
        },
    );
    let clock = mode
        .pixel_clock_khz
        .map_or_else(|| "-".to_owned(), |khz| khz.to_string());
    format!("{}x{}{scan} {rate} {clock}", mode.width, mode.height)
}

fn encoding(encoding: ColorFormat) -> &'static str {
    match encoding {
        ColorFormat::Rgb444 => "rgb",
        ColorFormat::YCbCr444 => "ycc444",
        ColorFormat::YCbCr422 => "ycc422",
        ColorFormat::YCbCr420 => "ycc420",
        _ => panic!("no text for the encoding {encoding:?}"),
    }
}

fn depth(depth: ColorBitDepth) -> u8 {
    depth.bits_per_primary()
}

fn link(link: LinkMode) -> String {
    match link {
        LinkMode::Tmds => "tmds".to_owned(),
        LinkMode::Frl { rate, dsc } => {
            let rate = frl_rate(rate);
            // `DscConfig` can gain fields, which `+dsc` would not show.
            let dsc = dsc.map_or("", |dsc| {
                assert_eq!(dsc, DscConfig::new(), "no text for the compression");
                "+dsc"
            });
            format!("frl{rate}{dsc}")
        }
        _ => panic!("no text for the link {link:?}"),
    }
}

fn frl_rate(rate: FrlRate) -> &'static str {
    match rate {
        FrlRate::Rate3Gbps3Lanes => "3x3",
        FrlRate::Rate6Gbps3Lanes => "6x3",
        FrlRate::Rate6Gbps4Lanes => "6x4",
        FrlRate::Rate8Gbps4Lanes => "8x4",
        FrlRate::Rate10Gbps4Lanes => "10x4",
        FrlRate::Rate12Gbps4Lanes => "12x4",
        _ => panic!("no text for the FRL rate {rate:?}"),
    }
}

/// A warning, with every value it holds.
fn warning(warning: &Warning) -> String {
    match *warning {
        Warning::DscActive => "dsc-active".to_owned(),
        Warning::CableBandwidthMarginal => "cable-bandwidth-marginal".to_owned(),
        Warning::FrlCapacityMarginal {
            rate,
            deciding,
            shortfall: short,
        } => format!(
            "frl-marginal {} {} by {}",
            frl_rate(rate),
            shortfall(short),
            assumptions(deciding)
        ),
        Warning::AudioExceedsLink { rate, fits } => format!(
            "audio-exceeds-link {} fits={}",
            frl_rate(rate),
            fits.map_or("none".to_owned(), stream)
        ),
        Warning::AudioNotDeclared { why } => format!("audio-not-declared {}", refused(why)),
        Warning::AudioReduced { load, unmet } => format!(
            "audio-reduced {}ch {}Hz {}{}",
            load.channels,
            load.sample_rate_hz,
            packets(load.packet_type),
            if unmet { " unmet" } else { "" }
        ),
        Warning::FrlCapacityUnverified { rate, reason } => {
            format!("frl-unverified {} {}", frl_rate(rate), unverified(reason))
        }
        Warning::SourceUnknown { limits } => format!("source-unknown {}", unknown(limits)),
        Warning::RefreshRateRangeInverted { min_hz, max_hz } => {
            format!("refresh-range-inverted {min_hz}-{max_hz}")
        }
        Warning::TimingEstimated => "timing-estimated".into(),
        Warning::RangeNotSignallable => "range-not-signallable".into(),
        Warning::AspectNotListed { aspect: asked } => {
            format!("aspect-not-listed {}", aspect(asked))
        }
        Warning::RepetitionNotAllowed { repetition } => {
            format!("repetition-not-allowed {}", repetition.get())
        }
        Warning::HdrNotPermitted { missing } => {
            format!("hdr-not-permitted {}", hdr_missing(missing))
        }
        Warning::ColorimetryRefused => "colorimetry-refused".into(),
        Warning::ColorimetryUndeclared => "colorimetry-undeclared".into(),
        Warning::ColorimetryNotOfFormat => "colorimetry-not-of-format".into(),
        Warning::ColorimetryNotSignallable => "colorimetry-not-signallable".into(),
        Warning::AllmNotDeclared => "allm-not-declared".into(),
        Warning::VrrNotPossible { why } => format!("vrr-not-possible {}", obstacle(why)),
        _ => panic!("no text for the warning {warning:?}"),
    }
}

fn obstacle(why: VrrObstacle) -> &'static str {
    match why {
        VrrObstacle::Dvi => "dvi",
        VrrObstacle::Source => "source",
        VrrObstacle::NoRange => "no-range",
        VrrObstacle::RangeValues => "range-values",
        VrrObstacle::TmdsLink => "tmds-link",
        VrrObstacle::Interlaced => "interlaced",
        VrrObstacle::FewLines => "few-lines",
        VrrObstacle::NoRate => "no-rate",
        VrrObstacle::LowRate => "low-rate",
        VrrObstacle::AtMinimum => "at-minimum",
        VrrObstacle::AboveMaximum => "above-maximum",
        VrrObstacle::Narrow => "narrow",
        _ => panic!("no text for the obstacle {why:?}"),
    }
}

/// The names of the conditions set, joined by commas.
fn hdr_missing(missing: HdrMissing) -> String {
    const NAMES: [(HdrMissing, &str); 5] = [
        (HdrMissing::EOTF, "eotf"),
        (HdrMissing::BT2020, "bt2020"),
        (HdrMissing::METADATA_TYPE_1, "metadata-type-1"),
        (HdrMissing::DEPTH, "depth"),
        (HdrMissing::HDMI, "hdmi"),
    ];
    let mut unnamed = missing;
    let mut names = Vec::new();
    for (flag, name) in NAMES {
        if missing.contains(flag) {
            names.push(name);
            unnamed.remove(flag);
        }
    }
    assert!(unnamed.is_empty(), "no text for the conditions {unnamed:?}");
    names.join(",")
}

/// The names of the limits set, joined by commas.
fn unknown(limits: UnknownLimits) -> String {
    const NAMES: [(UnknownLimits, &str); 5] = [
        (UnknownLimits::TMDS_RATE, "tmds-rate"),
        (UnknownLimits::FRL_RATE, "frl-rate"),
        (UnknownLimits::DSC, "dsc"),
        (UnknownLimits::FORMATS, "formats"),
        (UnknownLimits::VRR, "vrr"),
    ];
    let mut unnamed = limits;
    let mut names = Vec::new();
    for (flag, name) in NAMES {
        if limits.contains(flag) {
            names.push(name);
            unnamed.remove(flag);
        }
    }
    assert!(unnamed.is_empty(), "no text for the limits {unnamed:?}");
    names.join(",")
}

fn shortfall(shortfall: FrlShortfall) -> String {
    match shortfall {
        FrlShortfall::AudioBlanking { needed, available } => {
            format!("audio-blanking {needed}>{available}")
        }
        FrlShortfall::Borrow => "borrow".to_owned(),
        FrlShortfall::BorrowLimit { borrowed, limit } => {
            format!("borrow-limit {borrowed}>{limit}")
        }
        FrlShortfall::Utilisation { margin_ppm } => format!("utilisation {margin_ppm}ppm"),
        _ => panic!("no text for the shortfall {shortfall:?}"),
    }
}

fn stream(stream: AudioStream) -> String {
    format!(
        "{}:{}ch:{}Hz",
        audio_format(stream.format),
        stream.channels,
        stream.sample_rate_hz
    )
}

fn refused(why: AudioUnsupported) -> &'static str {
    match why {
        AudioUnsupported::Dvi => "dvi",
        AudioUnsupported::Unknown => "unknown",
        AudioUnsupported::NotDeclared => "not-declared",
        AudioUnsupported::FormatNotListed => "format-not-listed",
        _ => panic!("no text for the reason {why:?}"),
    }
}

fn packets(packets: AudioPacketType) -> &'static str {
    match packets {
        AudioPacketType::Sample => "sample",
        AudioPacketType::HighBitRate => "hbr",
        _ => panic!("no text for the packets {packets:?}"),
    }
}

/// The names of the flags set, joined by commas; `-` for none.
fn assumptions(assumptions: Assumptions) -> String {
    const NAMES: [(Assumptions, &str); 6] = [
        (
            Assumptions::CHARS_PER_LINE_ROUNDING,
            "chars-per-line-rounding",
        ),
        (Assumptions::MARGIN_TOLERANCE, "margin-tolerance"),
        (Assumptions::OVERHEAD_TRUNCATION, "overhead-truncation"),
        (Assumptions::AUDIO_LAYOUT_SD_LINES, "audio-layout-sd-lines"),
        (Assumptions::HBR_RATE, "hbr-rate"),
        (Assumptions::DTD_BORDER_READING, "dtd-border-reading"),
    ];
    let mut unnamed = assumptions;
    let mut names = Vec::new();
    for (flag, name) in NAMES {
        if assumptions.contains(flag) {
            names.push(name);
            unnamed.remove(flag);
        }
    }
    assert!(
        unnamed.is_empty(),
        "no text for the assumptions {unnamed:?}"
    );
    if names.is_empty() {
        "-".to_owned()
    } else {
        names.join(",")
    }
}

fn unverified(reason: FrlUnverified) -> String {
    match reason {
        FrlUnverified::NoBlanking => "no-blanking".to_owned(),
        FrlUnverified::NoPixelClock => "no-pixel-clock".to_owned(),
        FrlUnverified::UnknownRate => "unknown-rate".to_owned(),
        FrlUnverified::UnsupportedEncoding => "unsupported-encoding".to_owned(),
        FrlUnverified::Dsc => "dsc".to_owned(),
        FrlUnverified::UnmodelledAudio(audio) => {
            format!("unmodelled-audio:{}", unmodelled(audio))
        }
        FrlUnverified::AudioUnknown => "audio-unknown".to_owned(),
        _ => panic!("no text for the reason {reason:?}"),
    }
}

fn unmodelled(audio: UnmodelledAudio) -> String {
    match audio {
        UnmodelledAudio::Format(format) => audio_format(format),
        UnmodelledAudio::MultiStream { max_streams } => format!("multi-stream:{max_streams}"),
        UnmodelledAudio::Audio3d { descriptors } => format!("3d:{descriptors}"),
        _ => panic!("no text for the audio {audio:?}"),
    }
}

fn audio_format(format: AudioFormat) -> String {
    let name = match format {
        AudioFormat::Lpcm => "lpcm",
        AudioFormat::Ac3 => "ac3",
        AudioFormat::Mpeg1 => "mpeg1",
        AudioFormat::Mp3 => "mp3",
        AudioFormat::Mpeg2Multichannel => "mpeg2-multichannel",
        AudioFormat::AacLc => "aac-lc",
        AudioFormat::Dts => "dts",
        AudioFormat::Atrac => "atrac",
        AudioFormat::OneBitAudio => "one-bit",
        AudioFormat::EnhancedAc3 => "eac3",
        AudioFormat::DtsHd => "dts-hd",
        AudioFormat::MlpTrueHd => "mlp-truehd",
        AudioFormat::Dst => "dst",
        AudioFormat::WmaPro => "wma-pro",
        AudioFormat::Extended(code) => return format!("extended:{code}"),
        AudioFormat::Reserved(code) => return format!("reserved:{code}"),
        _ => panic!("no text for the audio format {format:?}"),
    };
    name.to_owned()
}

fn format_info(info: AudioFormatInfo) -> String {
    match info {
        AudioFormatInfo::Lpcm {
            depth_16,
            depth_20,
            depth_24,
        } => format!("depth16={depth_16} depth20={depth_20} depth24={depth_24}"),
        AudioFormatInfo::MaxBitrateKbps(kbps) => format!("max={kbps}kbps"),
        AudioFormatInfo::Raw(byte) => format!("raw={byte:#04x}"),
        _ => panic!("no text for the format info {info:?}"),
    }
}

fn range(range: SignalRange) -> &'static str {
    match range {
        SignalRange::Full => "full",
        SignalRange::Limited => "limited",
    }
}

fn colorimetry(colorimetry: SignalColorimetry) -> &'static str {
    match colorimetry {
        SignalColorimetry::Standard => "standard",
        SignalColorimetry::Bt601 => "bt601",
        SignalColorimetry::Bt709 => "bt709",
        SignalColorimetry::XvYcc601 => "xvycc601",
        SignalColorimetry::XvYcc709 => "xvycc709",
        SignalColorimetry::SYcc601 => "sycc601",
        SignalColorimetry::OpYcc601 => "opycc601",
        SignalColorimetry::OpRgb => "oprgb",
        SignalColorimetry::Bt2020 => "bt2020",
        SignalColorimetry::Bt2020ConstantLuminance => "bt2020cl",
        SignalColorimetry::DciP3D65 => "p3d65",
        SignalColorimetry::DciP3Theater => "p3theater",
        _ => panic!("no text for the colorimetry {colorimetry:?}"),
    }
}

fn transfer(transfer: Eotf) -> &'static str {
    match transfer {
        Eotf::TraditionalGammaSdr => "sdr",
        Eotf::TraditionalGammaHdr => "gamma-hdr",
        Eotf::Pq => "pq",
        Eotf::Hlg => "hlg",
        _ => panic!("no text for the transfer function {transfer:?}"),
    }
}

fn vrr(vrr: Vrr) -> String {
    match vrr {
        Vrr::No => "no".to_owned(),
        Vrr::Permitted(range) => format!("permitted:{}-{}", range.min_hz, range.max_hz),
        Vrr::Enabled(range) => format!("enabled:{}-{}", range.min_hz, range.max_hz),
        _ => panic!("no text for {vrr:?}"),
    }
}

fn stereo(stereo: StereoMode) -> &'static str {
    match stereo {
        StereoMode::None => "none",
        StereoMode::FieldSequentialRightFirst => "field-right",
        StereoMode::FieldSequentialLeftFirst => "field-left",
        StereoMode::TwoWayInterleavedRightEven => "2way-right",
        StereoMode::TwoWayInterleavedLeftEven => "2way-left",
        StereoMode::FourWayInterleaved => "4way",
        StereoMode::SideBySideInterleaved => "side-by-side",
        _ => panic!("no text for the stereo mode {stereo:?}"),
    }
}

fn aspect(aspect: PictureAspect) -> &'static str {
    match aspect {
        PictureAspect::R1_1 => "1:1",
        PictureAspect::R5_4 => "5:4",
        PictureAspect::R4_3 => "4:3",
        PictureAspect::R15_9 => "15:9",
        PictureAspect::R16_9 => "16:9",
        PictureAspect::R16_10 => "16:10",
        PictureAspect::R64_27 => "64:27",
        PictureAspect::R256_135 => "256:135",
        _ => panic!("no text for the aspect {aspect:?}"),
    }
}

/// A declaration's source: its kind, then where it is. Block, slot and index count from 0.
fn source(source: &ModeSource) -> String {
    match *source {
        ModeSource::Established { timing } => {
            let (byte, bit) = timing.address();
            format!("est:{byte:02x}.{bit}")
        }
        ModeSource::EstablishedIii { slot, timing } => {
            let (byte, bit) = timing.address();
            format!("est3:{slot}:{byte}.{bit}")
        }
        ModeSource::Standard {
            place: at, index, ..
        } => {
            let at = at.map_or_else(String::new, |at| format!("{}:", place(at)));
            format!("std:{at}{index}")
        }
        ModeSource::Cvt3Byte {
            place: at,
            index,
            rate,
        } => {
            // The bit tells the two 60 Hz rates apart.
            format!(
                "cvt:{}:{index}:{}hz.{}",
                place(at),
                rate.refresh_hz(),
                rate.bit()
            )
        }
        ModeSource::Dtd { block, area, index } => match area {
            DtdArea::Descriptors => format!("dtd:{block}:{index}"),
            DtdArea::VtbExt => format!("vtbdtd:{block}:{index}"),
            _ => panic!("no text for the DTD area {area:?}"),
        },
        ModeSource::Svd { block, index, vic } => {
            format!("svd:{block}:{index}:v{}", vic.get())
        }
        ModeSource::Y420Vdb { block, index, vic } => {
            format!("y420:{block}:{index}:v{}", vic.get())
        }
        ModeSource::DisplayId {
            block,
            container,
            timing,
            index,
            code,
        } => {
            let container = match container {
                DisplayIdContainer::Section => "did",
                DisplayIdContainer::CtaDataBlock => "ctadid",
                _ => panic!("no text for the DisplayID container {container:?}"),
            };
            let timing = match timing {
                DisplayIdTiming::TypeI => "1",
                DisplayIdTiming::TypeII => "2",
                DisplayIdTiming::TypeIII => "3",
                DisplayIdTiming::TypeIV => "4",
                DisplayIdTiming::TypeV => "5",
                DisplayIdTiming::TypeVI => "6",
                DisplayIdTiming::TypeVII => "7",
                DisplayIdTiming::TypeVIII => "8",
                DisplayIdTiming::TypeIX => "9",
                DisplayIdTiming::TypeX => "10",
                _ => panic!("no text for the DisplayID timing {timing:?}"),
            };
            let code = code.map_or_else(String::new, |code| format!(":{}", timing_code(code)));
            format!("{container}{timing}:{block}:{index}{code}")
        }
        ModeSource::Table(code) => format!("table:{}", timing_code(code)),
        ModeSource::Extension { block, tag, index } => {
            format!("ext:{block}:{tag:02x}:{index}")
        }
        _ => panic!("no text for the source {source:?}"),
    }
}

fn place(place: DescriptorPlace) -> String {
    match place {
        DescriptorPlace::Descriptor { slot } => format!("desc{slot}"),
        DescriptorPlace::VtbExt { block } => format!("vtb{block}"),
        _ => panic!("no text for the place {place:?}"),
    }
}

fn timing_code(code: TimingCode) -> String {
    match code {
        TimingCode::Dmt(code) => format!("d{:02x}", code.get()),
        TimingCode::Vic(code) => format!("v{}", code.get()),
        TimingCode::HdmiVic(code) => format!("h{}", code.get()),
        _ => panic!("no text for the timing code {code:?}"),
    }
}

#[test]
fn a_line_holds_what_new_would_give_and_nothing_more() {
    let mut mode = VideoMode::new(1920, 1080, 60u32, true);
    mode.refresh_rate = Some(display_types::RefreshRate::fractional(60_000, 1001));
    mode.pixel_clock_khz = Some(74_176);
    let config = ResolvedDisplayConfig::new(
        mode,
        ColorFormat::YCbCr422,
        ColorBitDepth::Depth10,
        LinkMode::Tmds,
        SignalRange::Limited,
    );
    let sources = [
        ModeSource::Svd {
            block: 1,
            index: 0,
            vic: display_types::Vic::new(5),
        },
        ModeSource::Dtd {
            block: 0,
            area: DtdArea::Descriptors,
            index: 1,
        },
    ];
    assert_eq!(
        line(&config, &sources, &[], &[]),
        "1920x1080i 59.940 74176 ycc422 10 tmds limited [svd:1:0:v5 dtd:0:1]"
    );
}

#[test]
fn a_line_adds_each_value_that_differs() {
    let mut mode = VideoMode::new(3840, 2160, 120u32, false);
    mode.stereo = StereoMode::SideBySideInterleaved;
    mode.picture_aspect = Some(PictureAspect::R64_27);
    let config = ResolvedDisplayConfig::new(
        mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Frl {
            rate: FrlRate::Rate10Gbps4Lanes,
            dsc: Some(DscConfig::new()),
        },
        SignalRange::Full,
    )
    .with_colorimetry(SignalColorimetry::Bt2020)
    .with_transfer(Eotf::Pq)
    .with_allm(true)
    .with_vrr(Vrr::Enabled(display_types::VrrRange::new(48, 120)))
    .with_pixel_repetition(display_types::PixelRepetition::new(1).expect("in range"));
    assert_eq!(
        line(&config, &[], &[Warning::DscActive], &[]),
        "3840x2160p 120.000 - rgb 8 frl10x4+dsc full colorimetry=bt2020 transfer=pq allm=true \
         vrr=enabled:48-120 repetition=1 stereo=side-by-side aspect=64:27 [] \
         ! dsc-active"
    );
}

#[test]
fn a_repetition_of_0_is_left_out_and_derived_steps_follow() {
    let config = ResolvedDisplayConfig::new(
        VideoMode::new(1920, 1080, 60u32, false),
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
        SignalRange::Full,
    )
    .with_pixel_repetition(display_types::PixelRepetition::new(0).expect("in range"));
    assert_eq!(
        line(&config, &[], &[], &[]),
        "1920x1080p 60.000 - rgb 8 tmds full []"
    );
    let repetition = |reason| Derived::PixelRepetition {
        value: display_types::PixelRepetition::new(2).expect("in range"),
        reason,
    };
    for (step, text) in [
        (
            repetition(RepetitionReason::Requested),
            "repetition:2:requested",
        ),
        (repetition(RepetitionReason::Lowest), "repetition:2:lowest"),
        (
            repetition(RepetitionReason::Widened),
            "repetition:2:widened",
        ),
    ] {
        assert_eq!(derived(step), text);
    }
    for (reason, text) in [
        (RangeReason::Requested, "range:full:requested"),
        (RangeReason::FormatDefault, "range:full:format-default"),
        (RangeReason::RgbRange, "range:full:rgb-setting"),
        (RangeReason::DviCeRange, "range:full:dvi-ce-setting"),
        (RangeReason::YcbcrRange, "range:full:ycbcr-setting"),
    ] {
        let step = Derived::Range {
            value: SignalRange::Full,
            reason,
        };
        assert_eq!(derived(step), text);
    }
    for (value, reason, text) in [
        (
            Some(PictureAspect::R4_3),
            AspectReason::Requested,
            "aspect:4:3:requested",
        ),
        (
            Some(PictureAspect::R16_9),
            AspectReason::Widescreen,
            "aspect:16:9:widescreen",
        ),
        (
            Some(PictureAspect::R4_3),
            AspectReason::LowerVic,
            "aspect:4:3:lower-vic",
        ),
        (None, AspectReason::NoneOfAVic, "aspect:none:none-of-a-vic"),
    ] {
        assert_eq!(derived(Derived::PictureAspect { value, reason }), text);
    }
    for (reason, text) in [
        (TransferReason::Requested, "transfer:pq:requested"),
        (TransferReason::Refused, "transfer:pq:refused"),
    ] {
        let value = Eotf::Pq;
        assert_eq!(derived(Derived::Transfer { value, reason }), text);
    }
    for (reason, text) in [
        (ColorimetryReason::Requested, "colorimetry:bt2020:requested"),
        (ColorimetryReason::Refused, "colorimetry:bt2020:refused"),
        (
            ColorimetryReason::FollowsTransfer,
            "colorimetry:bt2020:follows-transfer",
        ),
    ] {
        let value = SignalColorimetry::Bt2020;
        assert_eq!(derived(Derived::Colorimetry { value, reason }), text);
    }
    for (value, reason, text) in [
        (true, AllmReason::Requested, "allm:true:requested"),
        (false, AllmReason::Refused, "allm:false:refused"),
    ] {
        assert_eq!(derived(Derived::Allm { value, reason }), text);
    }
}

#[test]
fn a_cut_list_says_how_many_lines_follow() {
    let lines = ["a", "b", "c"].map(String::from);
    assert_eq!(list(&lines, None), "a\nb\nc\n");
    assert_eq!(list(&lines, Some(3)), "a\nb\nc\n");
    assert_eq!(list(&lines, Some(2)), "a\nb\n... 1 more\n");
    assert_eq!(list(&lines, Some(4)), "a\nb\nc\n");
}

#[test]
fn each_warning_has_a_text_with_its_values() {
    let marginal = Warning::FrlCapacityMarginal {
        rate: FrlRate::Rate6Gbps3Lanes,
        deciding: Assumptions::HBR_RATE | Assumptions::OVERHEAD_TRUNCATION,
        shortfall: FrlShortfall::AudioBlanking {
            needed: 224,
            available: 190,
        },
    };
    let unverified = Warning::FrlCapacityUnverified {
        rate: FrlRate::Rate12Gbps4Lanes,
        reason: FrlUnverified::AudioUnknown,
    };
    let inverted = Warning::RefreshRateRangeInverted {
        min_hz: 76,
        max_hz: 56,
    };
    for (given, text) in [
        (Warning::DscActive, "dsc-active"),
        (Warning::CableBandwidthMarginal, "cable-bandwidth-marginal"),
        (
            marginal,
            "frl-marginal 6x3 audio-blanking 224>190 by overhead-truncation,hbr-rate",
        ),
        (unverified, "frl-unverified 12x4 audio-unknown"),
        (
            Warning::AudioNotDeclared {
                why: AudioUnsupported::Dvi,
            },
            "audio-not-declared dvi",
        ),
        (
            Warning::AudioNotDeclared {
                why: AudioUnsupported::Unknown,
            },
            "audio-not-declared unknown",
        ),
        (
            Warning::AudioNotDeclared {
                why: AudioUnsupported::NotDeclared,
            },
            "audio-not-declared not-declared",
        ),
        (
            Warning::AudioNotDeclared {
                why: AudioUnsupported::FormatNotListed,
            },
            "audio-not-declared format-not-listed",
        ),
        (
            Warning::AudioExceedsLink {
                rate: FrlRate::Rate3Gbps3Lanes,
                fits: Some(AudioStream::new(AudioFormat::Lpcm, 2, 48_000)),
            },
            "audio-exceeds-link 3x3 fits=lpcm:2ch:48000Hz",
        ),
        (
            Warning::AudioExceedsLink {
                rate: FrlRate::Rate3Gbps3Lanes,
                fits: None,
            },
            "audio-exceeds-link 3x3 fits=none",
        ),
        (
            Warning::AudioReduced {
                load: AudioLoad::BASIC,
                unmet: true,
            },
            "audio-reduced 2ch 48000Hz sample unmet",
        ),
        (
            Warning::AudioReduced {
                load: AudioLoad::new(AudioPacketType::HighBitRate, 192_000, 8),
                unmet: false,
            },
            "audio-reduced 8ch 192000Hz hbr",
        ),
        (inverted, "refresh-range-inverted 76-56"),
        (Warning::RangeNotSignallable, "range-not-signallable"),
        (
            Warning::RepetitionNotAllowed {
                repetition: display_types::PixelRepetition::new(3).expect("in range"),
            },
            "repetition-not-allowed 3",
        ),
        (
            Warning::AspectNotListed {
                aspect: PictureAspect::R64_27,
            },
            "aspect-not-listed 64:27",
        ),
        (
            Warning::SourceUnknown {
                limits: UnknownLimits::all(),
            },
            "source-unknown tmds-rate,frl-rate,dsc,formats,vrr",
        ),
        (
            Warning::HdrNotPermitted {
                missing: HdrMissing::all(),
            },
            "hdr-not-permitted eotf,bt2020,metadata-type-1,depth,hdmi",
        ),
        (Warning::ColorimetryRefused, "colorimetry-refused"),
        (Warning::ColorimetryUndeclared, "colorimetry-undeclared"),
        (Warning::ColorimetryNotOfFormat, "colorimetry-not-of-format"),
        (
            Warning::ColorimetryNotSignallable,
            "colorimetry-not-signallable",
        ),
        (Warning::AllmNotDeclared, "allm-not-declared"),
        (
            Warning::VrrNotPossible {
                why: VrrObstacle::Narrow,
            },
            "vrr-not-possible narrow",
        ),
    ] {
        assert_eq!(warning(&given), text);
    }
}

#[test]
fn each_shortfall_has_a_text_with_its_numbers() {
    let audio = FrlShortfall::AudioBlanking {
        needed: 224,
        available: 190,
    };
    let limit = FrlShortfall::BorrowLimit {
        borrowed: 412,
        limit: 400,
    };
    let utilisation = FrlShortfall::Utilisation { margin_ppm: -1250 };
    assert_eq!(shortfall(audio), "audio-blanking 224>190");
    assert_eq!(shortfall(FrlShortfall::Borrow), "borrow");
    assert_eq!(shortfall(limit), "borrow-limit 412>400");
    assert_eq!(shortfall(utilisation), "utilisation -1250ppm");
}

#[test]
fn each_vrr_obstacle_and_reason_has_a_text() {
    for (why, text) in [
        (VrrObstacle::Dvi, "dvi"),
        (VrrObstacle::Source, "source"),
        (VrrObstacle::NoRange, "no-range"),
        (VrrObstacle::RangeValues, "range-values"),
        (VrrObstacle::TmdsLink, "tmds-link"),
        (VrrObstacle::Interlaced, "interlaced"),
        (VrrObstacle::FewLines, "few-lines"),
        (VrrObstacle::NoRate, "no-rate"),
        (VrrObstacle::LowRate, "low-rate"),
        (VrrObstacle::AtMinimum, "at-minimum"),
        (VrrObstacle::AboveMaximum, "above-maximum"),
        (VrrObstacle::Narrow, "narrow"),
    ] {
        assert_eq!(obstacle(why), text);
    }
    let range = display_types::VrrRange::new(40, 120);
    for (value, reason, text) in [
        (
            Vrr::Enabled(range),
            VrrReason::Requested,
            "vrr:enabled:40-120:requested",
        ),
        (
            Vrr::Permitted(range),
            VrrReason::NotRequested,
            "vrr:permitted:40-120:not-requested",
        ),
        (
            Vrr::No,
            VrrReason::Refused(VrrObstacle::Dvi),
            "vrr:no:refused:dvi",
        ),
    ] {
        assert_eq!(derived(Derived::Vrr { value, reason }), text);
    }
}

#[test]
fn each_reason_and_assumption_has_a_text() {
    for (reason, text) in [
        (FrlUnverified::NoBlanking, "no-blanking"),
        (FrlUnverified::NoPixelClock, "no-pixel-clock"),
        (FrlUnverified::UnknownRate, "unknown-rate"),
        (FrlUnverified::UnsupportedEncoding, "unsupported-encoding"),
        (FrlUnverified::Dsc, "dsc"),
        (FrlUnverified::AudioUnknown, "audio-unknown"),
        (
            FrlUnverified::UnmodelledAudio(UnmodelledAudio::Format(AudioFormat::Dst)),
            "unmodelled-audio:dst",
        ),
        (
            FrlUnverified::UnmodelledAudio(UnmodelledAudio::MultiStream { max_streams: 4 }),
            "unmodelled-audio:multi-stream:4",
        ),
        (
            FrlUnverified::UnmodelledAudio(UnmodelledAudio::Audio3d { descriptors: 2 }),
            "unmodelled-audio:3d:2",
        ),
    ] {
        assert_eq!(unverified(reason), text);
    }
    assert_eq!(assumptions(Assumptions::empty()), "-");
    assert_eq!(
        assumptions(Assumptions::all()),
        "chars-per-line-rounding,margin-tolerance,overhead-truncation,audio-layout-sd-lines,\
         hbr-rate,dtd-border-reading"
    );
}

#[test]
fn a_descriptor_without_a_sample_rate_has_a_text() {
    let descriptor = ShortAudioDescriptor::new(
        AudioFormat::Ac3,
        6,
        AudioSampleRates::empty(),
        AudioFormatInfo::MaxBitrateKbps(640),
    );
    assert_eq!(
        conversion_warning(&SinkBuildWarning::AudioDescriptorWithoutSampleRate(
            descriptor
        )),
        "audio-without-sample-rate ac3 6ch rates=0x00 max=640kbps"
    );
}

#[test]
fn an_inserted_line_is_the_only_one_reported() {
    assert_eq!(
        difference("a\nb\nc\n", "a\nx\nb\nc\n"),
        "0 line(s) only in the stored file, 1 only in the new one\n  + line 2: x"
    );
}

#[test]
fn a_changed_line_is_reported_from_both_files() {
    assert_eq!(
        difference("a\nb\nc\n", "a\nb\ny\n"),
        "1 line(s) only in the stored file, 1 only in the new one\n  - line 3: c\
         \n  + line 3: y"
    );
}

#[test]
fn a_line_repeated_once_less_is_reported_once() {
    assert_eq!(
        difference("a\na\nb\n", "a\nb\n"),
        "1 line(s) only in the stored file, 0 only in the new one\n  - line 2: a"
    );
}

#[test]
fn only_the_first_lines_of_each_file_are_shown() {
    assert_eq!(
        difference("1\n2\n3\n4\n5\n6", ""),
        "6 line(s) only in the stored file, 1 only in the new one\n  - line 1: 1\
         \n  - line 2: 2\n  - line 3: 3\n  - line 4: 4\n  - line 5: 5\n  + line 1: "
    );
}

#[test]
fn a_change_of_order_names_the_first_position() {
    assert_eq!(
        difference("a\nb\nc\n", "a\nc\nb\n"),
        "only the order differs, first at line 2\n    - b\n    + c"
    );
}

#[test]
#[should_panic(expected = "no text for the assumptions")]
fn an_assumption_without_a_name_fails() {
    assumptions(Assumptions::from_bits_retain(1 << 7));
}

/// `made_two_forum_blocks` under each choice of Forum blocks: the snapshot holds the default,
/// `Merge`, and this that the other two differ from it and from each other.
#[test]
fn each_choice_of_forum_blocks_reads_the_two_block_edid_differently() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("edids/made_two_forum_blocks.bin");
    let library = ExtensionLibrary::with_standard_handlers();
    let bytes = fs::read(path).expect("readable EDID");
    let parsed = parse_edid(&bytes, &library).expect("a valid EDID");
    let caps = capabilities_from_edid(&parsed, &library);
    // (TMDS rate in MHz, FRL rate, SCDC, 4:2:0 at 10 bits)
    let read = |rule| {
        let mut choices = SinkConversion::new();
        choices.forum_blocks = rule;
        let (sink, _) = SinkCapabilities::from_display(&caps, SinkInterface::Hdmi, choices);
        assert_eq!(sink.vsdb_max_tmds_mhz, Some(300));
        let deep = sink
            .color_capabilities
            .ycbcr420
            .supports(ColorBitDepth::Depth10);
        let forum = sink.forum.expect("Forum blocks");
        assert_eq!(forum.scdb_tmds_mhz, Some(0));
        (
            forum.max_tmds_mhz,
            forum.max_frl_rate,
            forum.scdc_present,
            deep,
        )
    };
    let frl = HdmiForumFrl::Rate6Gbps4Lanes;
    let none = HdmiForumFrl::NotSupported;
    assert_eq!(read(ForumBlocks::Merge), (Some(600), frl, true, true));
    assert_eq!(read(ForumBlocks::PreferScdb), (None, frl, false, true));
    assert_eq!(
        read(ForumBlocks::PreferVsdb),
        (Some(600), none, true, false)
    );
}
