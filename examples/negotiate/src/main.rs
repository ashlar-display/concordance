//! End-to-end HDMI mode negotiation using piaf and concordance.
//!
//! Scans connected displays via `/sys/class/drm`, parses each EDID with piaf,
//! derives sink capabilities, then asks concordance to rank viable configurations
//! against a hardcoded HDMI 2.1 source profile.
//!
//! Run with: `cargo run`
//!
//! What is asked to be sent is taken from the command line:
//! `cargo run -- --hdr10 --allm --vrr`. `--hdr10` asks for PQ with BT.2020, `--allm` for the
//! sink's low latency mode, `--vrr` for a variable refresh rate. Each is kept only where the
//! sink and the mode permit it, and a configuration says where it is not. A configuration that
//! could run with a variable refresh rate says so, asked or not.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use concordance::output::trace::DecisionStep;
use concordance::types::source::SourceVrr;
use concordance::{
    CableCapabilities, Inputs, Limit, NegotiatorBuilder, SignalRequest, SinkCapabilities,
    SinkConversion, SourceCapabilities, Support,
};
use display_types::cea861::{Cea861Capabilities, HdmiForumFrl};
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorCapabilities, DisplayCapabilities, Eotf, LinkMode,
    SignalColorimetry, SinkInterface, Vrr,
};
use piaf::{ExtensionLibrary, capabilities_from_edid, parse_edid};

/// How drivers tell the interface from an EDID: HDMI where it has an HDMI VSDB, else DVI. An
/// HDMI Forum block does not count. Linux (`4dce97c6c265`,
/// `drivers/gpu/drm/drm_edid.c:6467`–`:6472`), NVIDIA (open-gpu-kernel-modules `a4b95f6a2db0`,
/// `src/nvidia-modeset/src/nvkms-hdmi.c:222`–`:227`) and Amlogic (`CoreELEC/common_drivers`
/// `44c281f03228`, `drivers/media/vout/hdmitx_common/hdmitx_edid_parse.c:1501`–`:1509`).
fn interface_as_drivers_do(caps: &DisplayCapabilities) -> SinkInterface {
    let cta = caps.get_extension_data::<Cea861Capabilities>(0x02);
    if cta.is_some_and(|cta| cta.hdmi_vsdb.is_some()) {
        SinkInterface::Hdmi
    } else {
        SinkInterface::Dvi
    }
}

// ---------------------------------------------------------------------------
// Source profile
//
// Represents a typical HDMI 2.1 GPU output. In a real integration this would
// come from a kernel driver query or a hardware capabilities database.
// ---------------------------------------------------------------------------

fn source_profile() -> SourceCapabilities {
    // Every encoding at 8, 10 and 12 bits.
    let depths = ColorBitDepths::BPC_8
        .with(ColorBitDepth::Depth10)
        .with(ColorBitDepth::Depth12);
    let mut formats = ColorCapabilities::default();
    formats.rgb444 = depths;
    formats.ycbcr444 = depths;
    formats.ycbcr422 = depths;
    formats.ycbcr420 = depths;
    // 600 MHz on TMDS, the full 48 Gbps on FRL, no DSC, and VRR with no stated limit on how
    // long a frame can get.
    SourceCapabilities::new(600_000, HdmiForumFrl::Rate12Gbps4Lanes)
        .with_formats(Limit::Known(formats))
        .with_dsc(Support::No)
        .with_vrr(Support::Yes(SourceVrr::new(None)))
}

/// The request the arguments make, or the first one that is not known.
fn request(arguments: impl Iterator<Item = String>) -> Result<SignalRequest, String> {
    let mut request = SignalRequest::new();
    for argument in arguments {
        request = match argument.as_str() {
            "--hdr10" => request
                .with_transfer(Eotf::Pq)
                .with_colorimetry(SignalColorimetry::Bt2020),
            "--allm" => request.with_allm(true),
            "--vrr" => request.with_vrr(true),
            _ => return Err(argument),
        };
    }
    Ok(request)
}

fn main() -> ExitCode {
    let request = match request(std::env::args().skip(1)) {
        Ok(request) => request,
        Err(argument) => {
            eprintln!("Error: unknown argument {argument}; --hdr10, --allm and --vrr are known.");
            return ExitCode::FAILURE;
        }
    };

    println!("--- Negotiating HDMI configurations for connected displays ---");

    let drm_path = Path::new("/sys/class/drm");
    if !drm_path.exists() {
        eprintln!("Error: /sys/class/drm not found. This example only works on Linux.");
        return ExitCode::SUCCESS;
    }

    let library = ExtensionLibrary::with_standard_handlers();
    let source = source_profile();
    // No cable information available — assume the cable is not the binding constraint.
    let cable = CableCapabilities::unconstrained();

    let mut found = 0;

    if let Ok(entries) = fs::read_dir(drm_path) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let edid_path = path.join("edid");
            if !edid_path.exists() {
                continue;
            }

            let Ok(bytes) = fs::read(&edid_path) else {
                continue;
            };
            if bytes.is_empty() || bytes.iter().all(|&b| b == 0) {
                continue;
            }

            println!("\n=== Connector: {} ===", name);

            let parsed = match parse_edid(&bytes, &library) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("  parse error: {e}");
                    continue;
                }
            };

            let display_caps = capabilities_from_edid(&parsed, &library);

            if let Some(name) = display_caps.display_name.as_deref() {
                println!("  Display:      {}", name);
            }
            if let Some(mfr) = display_caps.manufacturer.as_ref() {
                println!("  Manufacturer: {}", mfr.as_str());
            }

            let (sink, warnings) = SinkCapabilities::from_display(
                &display_caps,
                interface_as_drivers_do(&display_caps),
                SinkConversion::new(),
            );

            for w in &warnings {
                eprintln!("  warning: {w}");
            }

            println!(
                "  Modes:        {} supported, pixel clock max: {}",
                sink.modes.len(),
                sink.max_pixel_clock_mhz
                    .map(|c| format!("{c} MHz"))
                    .unwrap_or_else(|| "unspecified".into()),
            );

            if let Some(forum) = &sink.forum {
                let tmds = forum
                    .max_tmds_mhz
                    .map_or_else(|| "unstated".into(), |mhz| format!("{mhz} MHz"));
                println!(
                    "  HDMI 2.1:     max FRL {:?}, max TMDS {tmds}",
                    forum.max_frl_rate,
                );
            }

            if sink.hdr_static.is_some() {
                println!("  HDR:          static metadata present");
            }

            let inputs = Inputs::new(&sink, &source, &cable).with_request(&request);
            let configs = NegotiatorBuilder::default().negotiate(inputs);

            if configs.is_empty() {
                println!("  Negotiated:   no configurations");
            } else {
                println!(
                    "  Negotiated:   {} configuration(s), ranked by policy",
                    configs.len()
                );
                println!(
                    "\n  {:<4} {:<20} {:<6} {:<14} {:<10} {:<5}",
                    "#", "Mode", "Hz", "Color", "Bit depth", "DSC"
                );
                println!("  {}", "-".repeat(64));
                for (rank, cfg) in configs.iter().enumerate() {
                    println!(
                        "  {:<4} {:<20} {:<6} {:<14} {:<10} {:<5}",
                        rank + 1,
                        format!(
                            "{}x{}",
                            cfg.resolved.mode().width,
                            cfg.resolved.mode().height
                        ),
                        cfg.resolved
                            .mode()
                            .refresh_rate
                            .map_or_else(|| "-".to_string(), |rate| rate.to_string()),
                        format!("{:?}", cfg.resolved.color_encoding),
                        format!("{:?}", cfg.resolved.bit_depth),
                        if matches!(cfg.resolved.link, LinkMode::Frl { dsc: Some(_), .. }) {
                            "yes"
                        } else {
                            "no"
                        },
                    );
                    let repetition = cfg
                        .resolved
                        .pixel_repetition
                        .map_or(0, |copies| copies.get());
                    if repetition > 0 {
                        println!("       each pixel sent {} times", u16::from(repetition) + 1);
                    }
                    match cfg.resolved.vrr {
                        Vrr::Permitted(range) => println!(
                            "       VRR possible: {} to {} Hz",
                            range.min_hz, range.max_hz
                        ),
                        Vrr::Enabled(range) => {
                            println!("       VRR: {} to {} Hz", range.min_hz, range.max_hz)
                        }
                        _ => {}
                    }
                    for step in &cfg.trace.steps {
                        if let DecisionStep::Derived(derived) = step {
                            println!("       derived: {derived:?}");
                        }
                    }
                    for w in &cfg.warnings {
                        println!("       warning: {w}");
                    }
                }
                println!();
            }

            found += 1;
        }
    }

    if found == 0 {
        println!("\nNo connected displays with EDID data found.");
    }
    ExitCode::SUCCESS
}
