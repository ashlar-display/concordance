# concordance

[![CI](https://github.com/ashlar-display/concordance/actions/workflows/ci.yml/badge.svg)](https://github.com/ashlar-display/concordance/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/concordance.svg)](https://crates.io/crates/concordance)
[![docs.rs](https://docs.rs/concordance/badge.svg)](https://docs.rs/concordance)
[![License: MPL-2.0](https://img.shields.io/badge/license-MPL--2.0-blue.svg)](https://github.com/ashlar-display/concordance/blob/main/LICENSE)
[![Rust 1.85+](https://img.shields.io/badge/rustc-1.85+-orange.svg)](https://blog.rust-lang.org/2025/02/20/Rust-1.85.0.html)
[![SLSA Level 2](https://slsa.dev/images/gh-badge-level2.svg)](https://slsa.dev)
[![trusted publishing only](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fcrates.io%2Fapi%2Fv1%2Fcrates%2Fconcordance&query=%24.crate.trustpub_only&label=trusted%20publishing%20only)](#verifying-releases)

> **Part of [Ashlar](https://ashlar-display.org)** — a display connection stack in Rust,
> HDMI 2.1 first: from EDID parsing through mode negotiation to FRL link training.
> See [all crates](https://ashlar-display.org/crates.html).

HDMI 2.1 mode negotiation — policy layer of the display connection stack.

Given sink, source, and cable capabilities, concordance answers: "what modes can I drive
on this display, in what priority order, using what color format and bit depth?"

The library takes three caller-supplied structs — `SinkCapabilities`, `SourceCapabilities`,
and `CableCapabilities` — and runs them through a pipeline: enumerate all candidate
configurations, check each against HDMI constraints, complete each accepted one with what
is not enumerated (quantization range, pixel repetition, picture aspect, transfer function,
colorimetry, ALLM, variable refresh rate), and rank them according to a policy. A
`SignalRequest` says what the caller wants sent: range, picture aspect, pixel repetition,
an HDR transfer function, colorimetry, the sink's low latency mode (ALLM) and a variable
refresh rate (VRR). An HDR transfer function, BT.2020, ALLM and VRR are sent only where the
sink permits them, and a configuration says where not. Every configuration says whether it
could run with a variable refresh rate, and between which rates, asked or not. The output
is a ranked list of `NegotiatedConfig` with a `Summary` of what was accepted, each entry
carrying the resolved mode, color format, FRL tier, the sources of the sink's declarations
that permit it, and any non-fatal warnings. A sink that declares one timing several times gets
one candidate for it, and the entry's `ReasoningTrace` says which declarations do not permit
the configuration, and why.

For embedded and firmware targets, the constraint engine is also exposed as a standalone
`no_std`-compatible probe:

```rust
use concordance::{
    CableCapabilities, CandidateConfig, ForumFacts, Inputs, SinkCapabilities, SinkModes,
    SourceCapabilities, is_config_viable,
};
use display_types::cea861::vic_to_mode;
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, LinkMode, SinkInterface,
};

// For standard CTA modes, use vic_to_mode — it carries the exact pixel clock from
// the CEA-861 timing table, so bandwidth ceiling checks are precise.
// VIC 97 = 3840×2160 @ 60 Hz (594 MHz). Other common VICs: 16 = 1080p@60.
let modes = [vic_to_mode(97).unwrap()];

// The sink, built by hand and borrowing its modes: an HDMI sink (the interface is always
// stated) that takes RGB at 8 bpc and has an HDMI Forum block stating 600 MHz and SCDC.
let mut colors = ColorCapabilities::default();
colors.rgb444 = ColorBitDepths::BPC_8;
let mut forum = ForumFacts::new();
forum.max_tmds_mhz = Some(600);
forum.scdc_present = true;
let sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::listed(&modes))
    .with_color_capabilities(colors)
    .with_forum(Some(forum));

let source = SourceCapabilities::unknown();
let cable = CableCapabilities::unconstrained();
let config = CandidateConfig::new(
    &modes[0],
    ColorFormat::Rgb444,
    ColorBitDepth::Depth8,
    LinkMode::Tmds,
);

let inputs = Inputs::new(&sink, &source, &cable);
match is_config_viable(inputs, &config) {
    Ok(_warnings) => println!("viable"),
    Err(violations) => {
        // Each violation is a TaggedViolation<Violation>: Display shows "[rule] message".
        for v in violations.iter() { eprintln!("rejected: {v}"); }
    }
}
# // Both arms run: a sink that declares nothing takes the other.
# assert!(is_config_viable(inputs, &config).is_ok());
# let bare = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default());
# assert!(is_config_viable(Inputs::new(&bare, &source, &cable), &config).is_err());
```

The sink's mode list can hold one timing several times, one entry per declaration. Every
build groups them alike, into slots the caller lends, one for each entry, so a caller without
an allocator can offer each mode once:

```rust
use concordance::enumerator::{CandidateEnumerator, DefaultEnumerator};
use concordance::types::source::QuirkFlags;
use concordance::{
    CableCapabilities, CandidateConfig, Inputs, ModeSlot, SinkCapabilities, SinkModes,
    SourceCapabilities, is_config_viable,
};
use display_types::cea861::vic_to_mode;
use display_types::{
    ColorBitDepth, ColorBitDepths, ColorCapabilities, ColorFormat, LinkMode, SinkInterface,
};

// 1080p60 listed twice, as two descriptors of an EDID would, and 720p60.
let modes = [vic_to_mode(16).unwrap(), vic_to_mode(16).unwrap(), vic_to_mode(4).unwrap()];
let mut colors = ColorCapabilities::default();
colors.rgb444 = ColorBitDepths::BPC_8;
let sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::listed(&modes))
    .with_color_capabilities(colors);
let source = SourceCapabilities::unknown();
let cable = CableCapabilities::unconstrained();
let inputs = Inputs::new(&sink, &source, &cable);

let mut slots = [ModeSlot::EMPTY; 64];
let enumerator = DefaultEnumerator::default();
enumerator
    .group(sink.modes, &mut slots)
    .expect("a slot for each mode");
// Candidates come in the list's order, not ranked.
let first = enumerator
    .enumerate(inputs, &slots)
    .find(|candidate| is_config_viable(inputs, candidate).is_ok());
# assert_eq!(first.map(|c| c.mode), Some(&modes[0]));
# let offered = enumerator.enumerate(inputs, &slots).count();
# assert_eq!(offered, 2);

// A mode the sink does not list is refused, unless the source says to accept it: a custom
// mode, or a list of your own in `SliceEnumerator`.
let custom = vic_to_mode(1).unwrap();
let config =
    CandidateConfig::new(&custom, ColorFormat::Rgb444, ColorBitDepth::Depth8, LinkMode::Tmds);
assert!(is_config_viable(inputs, &config).is_err());
let mut accepting = SourceCapabilities::unknown();
accepting.quirks = QuirkFlags::ACCEPT_UNLISTED_MODES;
assert!(is_config_viable(Inputs::new(&sink, &accepting, &cable), &config).is_ok());

// A sink whose EDID cannot be read lists nothing: state what to assume it takes, and try a
// fallback mode the same way.
let unread = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default())
    .with_color_capabilities(colors);
assert!(is_config_viable(Inputs::new(&unread, &accepting, &cable), &config).is_ok());
```

The probe checks the mode that would be driven and does not hand it back: an entry listed
with its pixels unrepeated (720x480i) is driven as `display_types::repeated_form` gives it.

For the full ranked pipeline (`alloc`/`std`), here again with a sink built by hand (from a
parsed EDID, `SinkCapabilities::from_display` builds it):

```rust
# #[cfg(feature = "alloc")] {
use concordance::{
    CableCapabilities, ForumFacts, Inputs, Limit, NegotiatorBuilder, SinkCapabilities,
    SinkModes, SourceCapabilities, Support,
};
use display_types::cea861::{HdmiForumFrl, vic_to_mode};
use display_types::{ColorBitDepth, ColorBitDepths, ColorCapabilities, SinkInterface};

// An HDMI sink that lists 4K60 and takes it as RGB at 8 bpc over TMDS.
let modes = [vic_to_mode(97).unwrap()];
let mut colors = ColorCapabilities::default();
colors.rgb444 = ColorBitDepths::BPC_8;
let mut forum = ForumFacts::new();
forum.max_tmds_mhz = Some(600);
forum.scdc_present = true;
forum.max_frl_rate = HdmiForumFrl::Rate12Gbps4Lanes;
let sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::listed(&modes))
    .with_color_capabilities(colors)
    .with_forum(Some(forum));
let cable = CableCapabilities::unconstrained();

// A source whose limits are known: 600 MHz on TMDS, no FRL, no DSC, and RGB and
// YCbCr 4:4:4 at 8 and 10 bits.
let deep = ColorBitDepths::BPC_8.with(ColorBitDepth::Depth10);
let mut formats = ColorCapabilities::default();
formats.rgb444 = deep;
formats.ycbcr444 = deep;
let source = SourceCapabilities::new(600_000, HdmiForumFrl::NotSupported)
    .with_formats(Limit::Known(formats))
    .with_dsc(Support::No);

let configs = NegotiatorBuilder::default()
    .negotiate(Inputs::new(&sink, &source, &cable)).configs;

for cfg in &configs {
    let mode = cfg.resolved.mode();
    match mode.refresh_rate {
        Some(rate) => print!("{}×{}@{}", mode.width, mode.height, rate),
        None => print!("{}×{}", mode.width, mode.height),
    }
    println!(" {:?} {:?}", cfg.resolved.color_encoding, cfg.resolved.bit_depth);
}
# assert_eq!(configs.len(), 1);
# assert_eq!(configs[0].resolved.mode().refresh_rate, Some(display_types::RefreshRate::integral(60)));
# assert!(configs[0].warnings.is_empty());
# }
```

A compositor often learns little of its GPU. It states what it knows and leaves the rest
unknown, rather than inventing a limit:

```rust
# #[cfg(feature = "alloc")] {
use concordance::{Inputs, NegotiatorBuilder, SourceCapabilities, Warning};
# use concordance::{CableCapabilities, SinkCapabilities, SinkModes};
# use display_types::SinkInterface;
# use display_types::cea861::vic_to_mode;
# let mut sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default());
# sink.color_capabilities.rgb444 = display_types::ColorBitDepths::BPC_8;
# let listed = [vic_to_mode(16).unwrap()];
# sink.modes = concordance::SinkModes::listed(&listed);
# let cable = CableCapabilities::unconstrained();

let source = SourceCapabilities::unknown();
let configs = NegotiatorBuilder::default()
    .negotiate(Inputs::new(&sink, &source, &cable)).configs;

for warning in configs[0].warnings.iter() {
    if let Warning::SourceUnknown { limits } = warning {
        println!("not checked against the source: {limits}");
    }
}
# assert!(matches!(configs[0].warnings.iter().next(), Some(Warning::SourceUnknown { .. })));
# assert_eq!(configs[0].warnings.len(), 1);
# }
```

An unknown limit refuses nothing and ranks nothing, so **the first entry may not be
programmable**: try the entries in order (a KMS caller with a test commit), or state the
limits you know.

Custom constraint rules can be injected without replacing the default engine:

```rust
# #[cfg(feature = "alloc")] {
use concordance::{Inputs, NegotiatorBuilder};
# use concordance::{CableCapabilities, CandidateConfig, SinkCapabilities, SinkModes, SourceCapabilities, Violation};
# use display_types::SinkInterface;
# use concordance::engine::rule::ConstraintRule;
# struct PlatformBandwidthRule { max_khz: u32 }
# impl PlatformBandwidthRule { fn new(max_khz: u32) -> Self { Self { max_khz } } }
# impl ConstraintRule<Violation> for PlatformBandwidthRule {
#     fn display_name(&self) -> &'static str { "platform_bandwidth" }
#     fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> Option<Violation> { None }
#     fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>,
#                 _: &mut dyn FnMut(concordance::Warning)) {}
# }
# let (sink, source, cable) = (SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default()), SourceCapabilities::default(), CableCapabilities::default());
# let limits = 594_000u32;

let configs = NegotiatorBuilder::default()
    .with_extra_rule(PlatformBandwidthRule::new(limits))
    .negotiate(Inputs::new(&sink, &source, &cable)).configs;
# }
```

## Why concordance

**A ranked order, not a verdict.** There is no single right answer. The library enumerates
all valid configurations in a defined, documented priority order and lets the caller pick.
`negotiate_with_log` returns every rejected candidate with its violations. The enumerator
does not offer rates above the lowest known ceiling, compression that either end lacks, or
colour formats and depths the sink does not take, so the log holds none of them.

**Every output is explainable.** Each `NegotiatedConfig` carries a `ReasoningTrace`
recording the decisions made about it, with typed violations for the declarations it leaves
out. With the rejection log, a driver or diagnostic tool can explain why a given mode was
selected or excluded.

**Settings where drivers differ.** Each behaviour of the built-in rules on which drivers
differ is a field of `RuleOptions`, with the drivers behind each value documented on it.
`Inputs` borrows one, so `Inputs::new(&sink, &source, &cable).with_rules(&rules)` sets the
same settings for `is_config_viable` and for the negotiation pipeline.

**One configuration at a time.** A caller with a list and an order of its own uses
`resolve`, or `NegotiatorBuilder::resolve`, which judges one candidate and completes it as
the pipeline does.

**Extensible without forking.** The four pipeline components — `ConstraintEngine`,
`CandidateEnumerator`, `ConfigResolver`, `ConfigRanker` — are traits with default
implementations. Any component can be replaced or wrapped via `NegotiatorBuilder` without
touching crate source. For the common case of adding a rule on top of the default checks,
`with_extra_rule` injects a single `ConstraintRule` without reimplementing everything else.

**Custom violation and warning types.** `ConstraintEngine` declares associated `Warning`
and `Violation` types, `ConfigResolver` a `Warning` type, and a `ConstraintRule` can report
warnings of its engine's type. A custom component emits its own variants with full type
fidelity — no wrapping, no loss of structured information. A warning type is a
`ConfigWarning`: it states, as `RankFacts`, what ranking must know of each warning, which is
all a ranker reads of them.

**FRL rates that can carry the mode.** An FRL rate within every ceiling is rejected when it
cannot carry the timing: audio in the blanking, borrowing, and the line's characters with
the link overhead. A candidate whose capacity cannot be checked (no blanking, DSC, unknown
audio) is accepted with a warning saying so. The audio counted is the stream asked for or the
sink's maxima, and audio that does not fit rejects a configuration or is warned of, both by
`RuleOptions`. The computation follows the public
implementations (amdgpu, i915) and evaluates every reading where they disagree, so a rate
that fits under some readings only is accepted with a warning naming what decides, and
`NegotiationPolicy` ranks it after the sure ones. See `doc/architecture.md`.

**What audio a sink takes.** `pcm_capabilities` lists the PCM streams and `check_audio` judges
one stream, from the sink's declarations.

**Cable is a first-class constraint.** Link capability is determined by source, sink, *and*
cable. A cable that cannot carry FRL or whose TMDS clock ceiling is too low produces a
`Violation` like any other constraint failure. `CableCapabilities::unconstrained()` is
provided for callers without cable information.

**`no_std` at all resource levels.** Three build tiers are explicitly supported:
- Bare `no_std` (no allocator): grouping, enumeration, `is_config_viable`, and the
  negotiator's `check`, `resolve`, `rank_into` and `best_after` borrow all inputs and the
  caller's slots, no heap use. `rank_into` writes the best configurations into a slice of the
  caller's, and `best_after` steps down the order one configuration at a time.
- `no_std + alloc`: adds what needs an allocator, listed under [Feature flags](#feature-flags).
- `std`: full feature set, additive on top of `alloc`.

**Serde on the data types.** Behind the `serde` feature flag, the data that owns its
values (capabilities, settings, policy and results) derives `Serialize` and `Deserialize`.
A value that only borrows is not deserialized, and the components are not serialized. What a
caller saves and gives back refuses a field name it does not have. The
lists of a configuration (`Warnings`, `ReasoningTrace`, `PermittingSources`) and `Violations`
are written as their entries with the number dropped, in every build.

## Feature flags

| Flag    | Default | Description                                              |
|---------|---------|----------------------------------------------------------|
| `std`   | yes     | `std`-dependent types; implies `alloc`                   |
| `alloc` | no      | What needs an allocator (see below)                      |
| `serde` | no      | `Serialize`/`Deserialize` on the data types (see above)  |

`alloc` adds:

- `NegotiatorBuilder::negotiate` and `negotiate_with_log`, with `Negotiation`,
  `NegotiationLog` and `RejectedConfig`;
- `SinkCapabilities::from_display`, with `SinkConversion`, `SinkBuildWarning`,
  `ColorDepthSource`, `DeepColorBound`, `Ycbcr444DeepColor` and `YcbcrFlagsRevision`;
- the owned forms of a sink, `OwnedSinkCapabilities` and `OwnedSinkPreference`;
- `Warnings::into_vec` and `Violations::into_vec`.

Without `alloc` or `std`, `is_config_viable`, `resolve`, `NegotiatorBuilder`'s `check`,
`resolve`, `rank_into` and `best_after`, the enumerators (`CandidateEnumerator`,
`DefaultEnumerator`, `SliceEnumerator`) and the ranker are available. The input structs,
`CandidateConfig` and `NegotiatedConfig` are available at all tiers.

## `no_std` builds

concordance is `#![no_std]`. Without `alloc`, `is_config_viable` checks one configuration
with no allocator; CI builds both the bare and the `alloc`-only configurations for a
bare-metal target ([doc/setup.md](doc/setup.md) has the commands).

## Stack position

concordance is the policy layer. It consumes the typed model; it does not produce it.

```mermaid
flowchart LR
    piaf["piaf\n(EDID parser)"]
    dc["DisplayCapabilities"]
    sink["SinkCapabilities"]
    nb["NegotiatorBuilder"]
    out["Negotiation"]
    integ["integration layer\n(GPU / cable discovery)"]

    piaf --> dc
    dc -->|"SinkCapabilities::from_display"| sink
    sink --> nb
    integ -->|"SourceCapabilities\nCableCapabilities"| nb
    nb --> out
```

The types a sink is described with — `VideoMode`, `VicSet`, `ColorimetryBlock`,
`ColorCapabilities`, etc. — are from
[`display-types`](https://crates.io/crates/display-types), the shared vocabulary crate.
`SinkCapabilities::from_display` in concordance bridges a parsed `DisplayCapabilities`
directly into `SinkCapabilities`; the integration layer only needs to supply source and
cable capabilities.

## Out of scope

- **EDID parsing** — that's [piaf](https://github.com/ashlar-display/piaf).
- **Source capability discovery** — querying DRM/KMS or VBIOS for GPU limits.
- **Cable capability discovery** — reading the HDMI cable type marker or accepting a
  user override.
- **Link training** — determining whether a negotiated FRL tier is achievable on real hardware.
- **InfoFrame encoding** — signaling the negotiated configuration to the sink.
- **HDCP** — content protection is not part of mode negotiation.

## Documentation

Extended documentation lives under [`doc/`](doc/).

**Understanding the library**

- [`doc/architecture.md`](doc/architecture.md) — pipeline structure, constraint rules, ranking algorithm, and design principles
- [`doc/enumerator.md`](doc/enumerator.md) — candidate enumeration, Cartesian product dimensions, and pre-filtering

**Contributing**

- [`doc/setup.md`](doc/setup.md) — build, test, and coverage commands
- [`doc/testing.md`](doc/testing.md) — testing strategy and CI expectations
- [`doc/roadmap.md`](doc/roadmap.md) — planned features and future work

## Verifying releases

Releases are built on GitHub Actions and attested with
[SLSA Build Level 2](https://slsa.dev) provenance (from 0.2.0). To verify a release
`.crate` against its signed provenance, install the
[GitHub CLI](https://cli.github.com/) and run:

```sh
gh attestation verify concordance-X.Y.Z.crate --repo ashlar-display/concordance
```

The release from before the repository moved to the `ashlar-display` organization (0.2.0)
was attested under its previous owner, and verifies against it:

```sh
gh attestation verify concordance-0.2.0.crate --owner DracoWhitefire \
  --signer-repo DracoWhitefire/concordance
```

The attested `.crate` is attached to each
[GitHub release](https://github.com/ashlar-display/concordance/releases).

Those releases are also uploaded through crates.io
[trusted publishing](https://rust-lang.github.io/rfcs/3691-trusted-publishing-cratesio.html): the publish
workflow obtains a short-lived token via OpenID Connect instead of using a stored
API token. crates.io can also reject uploads made with an API token for this crate;
the badge above shows whether that setting is on. Each version's publishing details,
including the workflow run and commit, are available from the crates.io API:

```sh
curl -A "your-tool (contact)" https://crates.io/api/v1/crates/concordance/X.Y.Z
# see .version.trustpub_data
```

0.1.0 was uploaded with an API token; it carries no provenance and has no GitHub release.

## License

Licensed under the [Mozilla Public License 2.0](https://github.com/ashlar-display/concordance/blob/main/LICENSE).
