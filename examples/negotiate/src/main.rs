//! End-to-end HDMI mode negotiation using piaf and concordance.
//!
//! Scans connected displays via `/sys/class/drm`, parses each EDID with piaf,
//! derives sink capabilities, then asks concordance to rank viable configurations
//! against a hardcoded HDMI 2.1 source profile.
//!
//! Run with: `cargo run`

use std::fs;
use std::path::Path;

use concordance::{
    CableCapabilities, Inputs, Limit, NegotiatorBuilder, SinkBuildWarning, SourceCapabilities,
    Support, sink_capabilities_from_display,
};
use display_types::cea861::HdmiForumFrl;
use display_types::{ColorBitDepth, ColorBitDepths, ColorCapabilities, LinkMode};
use piaf::{ExtensionLibrary, capabilities_from_edid, parse_edid};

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
    // 600 MHz on TMDS, the full 48 Gbps on FRL, no DSC.
    SourceCapabilities::new(600_000, HdmiForumFrl::Rate12Gbps4Lanes)
        .with_formats(Limit::Known(formats))
        .with_dsc(Support::No)
}

fn main() {
    println!("--- Negotiating HDMI configurations for connected displays ---");

    let drm_path = Path::new("/sys/class/drm");
    if !drm_path.exists() {
        eprintln!("Error: /sys/class/drm not found. This example only works on Linux.");
        return;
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

            let (sink, warnings) = sink_capabilities_from_display(&display_caps);

            for w in &warnings {
                match w {
                    SinkBuildWarning::DuplicateModes(dups) => {
                        eprintln!("  warning: {} duplicate mode(s) removed", dups.len());
                    }
                    _ => eprintln!("  warning: {w}"),
                }
            }

            println!(
                "  Modes:        {} supported, pixel clock max: {}",
                sink.supported_modes.as_slice().len(),
                sink.max_pixel_clock_mhz
                    .map(|c| format!("{c} MHz"))
                    .unwrap_or_else(|| "unspecified".into()),
            );

            if let Some(forum) = &sink.hdmi_forum {
                println!(
                    "  HDMI 2.1:     max FRL {:?}, max TMDS {} MHz",
                    forum.max_frl_rate, forum.max_tmds_rate_mhz,
                );
            }

            if sink.hdr_static.is_some() {
                println!("  HDR:          static metadata present");
            }

            let configs =
                NegotiatorBuilder::default().negotiate(Inputs::new(&sink, &source, &cable));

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
}
