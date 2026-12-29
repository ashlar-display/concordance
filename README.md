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
and `CableCapabilities` — and runs them through a three-stage pipeline: enumerate all
candidate configurations, check each against HDMI constraints, rank the
accepted candidates according to a policy. The output is a ranked `Vec<NegotiatedConfig>`,
each entry carrying the resolved mode, color format, FRL tier, the sources of the sink's
declarations that permit it, and any non-fatal warnings. A sink that declares one timing
several times gets one candidate for it, and the entry's `ReasoningTrace` says which
declarations do not permit the configuration, and why.

For embedded and firmware targets, the constraint engine is also exposed as a standalone
`no_std`-compatible probe:

```rust
# use concordance::{CableCapabilities, SinkCapabilities, SinkModes, SourceCapabilities};
# use display_types::SinkInterface;
# use display_types::cea861::HdmiForumFrl;
# // A sink that takes 4K60 RGB at 8 bpc over TMDS (HF-SCDB: 600 MHz, SCDC).
# let hf = display_types::cea861::HdmiForumSinkCap::new(1, 600, true, false, false, false, false, false, false, false,
#     HdmiForumFrl::Rate12Gbps4Lanes, false, false, false, false, false, false, false, false, false, false, false,
#     None, None, None);
# let mut capable = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default());
# capable.color_capabilities.rgb444 = display_types::ColorBitDepths::BPC_8;
# capable.hdmi_forum = Some(hf);
# let (source, cable) = (SourceCapabilities::unknown(), CableCapabilities::unconstrained());
# // The example runs twice: the capable sink takes the `Ok` arm, a sink that declares
# // nothing the `Err` arm.
# assert!(probe(&capable, &source, &cable));
# assert!(!probe(&SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default()), &source, &cable));
# fn probe(sink: &SinkCapabilities, source: &SourceCapabilities, cable: &CableCapabilities) -> bool {
use concordance::{is_config_viable, CandidateConfig, Inputs, SinkCapabilities, SourceCapabilities, CableCapabilities};
use display_types::{ColorBitDepth, ColorFormat, LinkMode};
use display_types::cea861::vic_to_mode;

// For standard CTA modes, use vic_to_mode — it carries the exact pixel clock from
// the CEA-861 timing table, so bandwidth ceiling checks are precise.
// VIC 97 = 3840×2160 @ 60 Hz (594 MHz). Other common VICs: 16 = 1080p@60, 97 = 4K@60.
let mode = vic_to_mode(97).unwrap();
let config = CandidateConfig::new(
    &mode,
    ColorFormat::Rgb444,
    ColorBitDepth::Depth8,
    LinkMode::Tmds,
);

let inputs = Inputs::new(sink, source, cable);
match is_config_viable(inputs, &config) {
    Ok(_warnings) => println!("viable"),
    Err(violations) => {
        // Each violation is a TaggedViolation<Violation>: Display shows "[rule] message".
        for v in violations.iter() { eprintln!("rejected: {v}"); }
    }
}
# is_config_viable(inputs, &config).is_ok()
# }
```

For the full ranked pipeline (`alloc`/`std`):

```rust
# #[cfg(feature = "alloc")] {
use concordance::{Inputs, Limit, NegotiatorBuilder, SourceCapabilities, Support};
use display_types::cea861::HdmiForumFrl;
use display_types::{ColorBitDepth, ColorBitDepths, ColorCapabilities};
# use concordance::{CableCapabilities, SinkCapabilities, SinkModes};
# use display_types::SinkInterface;
# use display_types::cea861::vic_to_mode;
# // A sink that declares 4K60 and takes it as RGB at 8 bpc over TMDS.
# let hf = display_types::cea861::HdmiForumSinkCap::new(1, 600, true, false, false, false, false, false, false, false,
#     HdmiForumFrl::Rate12Gbps4Lanes, false, false, false, false, false, false, false, false, false, false, false,
#     None, None, None);
# let mut sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default());
# sink.color_capabilities.rgb444 = display_types::ColorBitDepths::BPC_8;
# sink.hdmi_forum = Some(hf);
# let listed = [vic_to_mode(97).unwrap()];
# sink.modes = concordance::SinkModes::listed(&listed);
# let cable = CableCapabilities::unconstrained();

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
    .negotiate(Inputs::new(&sink, &source, &cable));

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
    .negotiate(Inputs::new(&sink, &source, &cable));

for warning in &configs[0].warnings {
    if let Warning::SourceUnknown { limits } = warning {
        println!("not checked against the source: {limits}");
    }
}
# assert!(matches!(configs[0].warnings[..], [Warning::SourceUnknown { .. }]));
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
    .negotiate(Inputs::new(&sink, &source, &cable));
# }
```

## Why concordance

**Ranked iterator, not a verdict.** There is no single right answer. The library enumerates
all valid configurations in a defined, documented priority order and lets the caller pick.
No mode is silently discarded — `negotiate_with_log` returns every rejected candidate with
its violations.

**Every output is explainable.** Each `NegotiatedConfig` carries a `ReasoningTrace`
recording the decisions made about it, with typed violations for the declarations it leaves
out. With the rejection log, a driver or diagnostic tool can explain why a given mode was
selected or excluded.

**Settings where drivers differ.** Each behaviour of the built-in rules on which drivers
differ is a field of `RuleOptions`, with the drivers behind each value documented on it.
`Inputs` borrows one, so `Inputs::new(&sink, &source, &cable).with_rules(&rules)` sets the
same settings for `is_config_viable` and for the negotiation pipeline.

**Extensible without forking.** The three pipeline components — `ConstraintEngine`,
`CandidateEnumerator`, `ConfigRanker` — are traits with default implementations. Any
component can be replaced or wrapped via `NegotiatorBuilder` without touching crate source.
For the common case of adding a rule on top of the default checks, `with_extra_rule` injects
a single `ConstraintRule` without reimplementing everything else.

**Custom violation and warning types.** `ConstraintEngine` declares associated `Warning`
and `Violation` types bounded by `Diagnostic`, `ConfigRanker` a `Warning` type, and a
`ConstraintRule` can report warnings of its engine's type. A custom component emits its
own variants with full type fidelity — no wrapping, no loss of structured information.

**FRL rates that can carry the mode.** An FRL rate within every ceiling is rejected when it
cannot carry the timing: audio in the blanking, borrowing, and the line's characters with
the link overhead. A candidate whose capacity cannot be checked (no blanking, DSC, unknown
audio) is accepted with a warning saying so. The computation follows the public
implementations (amdgpu, i915) and evaluates every reading where they disagree, so a rate
that fits under some readings only is accepted with a warning naming what decides, and
`NegotiationPolicy` ranks it after the sure ones. See `doc/architecture.md`.

**Cable is a first-class constraint.** Link capability is determined by source, sink, *and*
cable. A cable that cannot carry FRL or whose TMDS clock ceiling is too low produces a
`Violation` like any other constraint failure. `CableCapabilities::unconstrained()` is
provided for callers without cable information.

**`no_std` at all resource levels.** Three build tiers are explicitly supported:
- Bare `no_std` (no allocator): `is_config_viable` borrows all inputs, no heap use.
- `no_std + alloc`: the ranked pipeline and `ReasoningTrace` are available.
- `std`: full feature set, additive on top of `alloc`.

**Serde on the data types.** Behind the `serde` feature flag, the data that owns its
values (capabilities, settings, policy and results) derives `Serialize` and `Deserialize`.
A value that only borrows is not deserialized, and the components are not serialized. The
`Warnings` and `Violations` a check returns are not serialized, while a negotiated
configuration's warnings and a rejection's violations are.

## Feature flags

| Flag    | Default | Description                                              |
|---------|---------|----------------------------------------------------------|
| `std`   | yes     | Enables the ranked pipeline and `ReasoningTrace`; implies `alloc` |
| `alloc` | no      | Enables the ranked pipeline without `std`                |
| `serde` | no      | `Serialize`/`Deserialize` on the data types (see above)  |

Without `alloc` or `std`, `is_config_viable` and the enumerators (`CandidateEnumerator`,
`SliceEnumerator`) are available. The three input structs and
`CandidateConfig` are available at all tiers.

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
    out["Vec&lt;NegotiatedConfig&gt;"]
    integ["integration layer\n(GPU / cable discovery)"]

    piaf --> dc
    dc -->|"SinkCapabilities::from_display"| sink
    sink --> nb
    integ -->|"SourceCapabilities\nCableCapabilities"| nb
    nb --> out
```

All types in `SinkCapabilities` — `VideoMode`, `HdmiForumSinkCap`, `HdmiVsdb`,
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
- [`doc/testing.md`](doc/testing.md) — testing strategy, fixture corpus, and CI expectations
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
