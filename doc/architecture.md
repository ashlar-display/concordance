# Architecture

## Role

Given sink, source, and cable capabilities (all caller-supplied structs), produce a ranked
list of viable configurations. Answers: "what modes can I drive on this display, in what
priority order, using what color format and bit depth?"

Concordance is the policy layer of the stack. Parsing layers below it make no judgements.
Hardware layers above it implement the standard. Concordance is explicitly opinionated, but
its opinions are configurable and its reasoning is always visible.

## Scope

Concordance covers:

- validation of candidate configurations against HDMI 2.1 constraints,
- enumeration of all candidate configurations from the intersection of sink, source, and cable
  capabilities,
- ranking of accepted candidates according to a configurable policy,
- for firmware and embedded targets, which have no allocator: a single-config probe
  (`is_config_viable`) and the ranked order in the caller's storage (`rank_into`,
  `best_after`),
- structured diagnostics: violations for rejected configurations; warnings for accepted
  configurations with caveats.

The following are out of scope:

- **Sink capability discovery** — parsing EDID and HF-VSDB into `SinkCapabilities` belongs in
  the parsing layer (e.g. `piaf`). The integration layer converts parsed output into this
  library's `SinkCapabilities` struct.
- **Source capability discovery** — querying DRM/KMS or VBIOS for actual GPU limits belongs in
  the integration layer.
- **Cable capability discovery** — reading the HDMI cable type marker or accepting a user-supplied
  override belongs in the integration layer.
- **Link training** — determining whether a negotiated FRL tier is achievable on real hardware.
- **InfoFrame encoding** — signaling the negotiated configuration to the sink.
- **HDCP** — content protection is not part of mode negotiation.

## Inputs and Output

**Inputs**, given as one [`Inputs`](#inputs) value:
- `SinkCapabilities` — a struct defined in this library, filled in by the caller
- `SourceCapabilities` — a struct defined in this library, filled in by the caller
- `CableCapabilities` — a struct defined in this library, filled in by the caller

**Output:** A `Negotiation`: a [`Summary`](#summary) and `configs`, a ranked list of
`NegotiatedConfig`, each entry containing:
- `resolved: ResolvedDisplayConfig` — the hardware-ready output: `VideoMode` with its picture
  aspect, color format and bit depth, link (TMDS, or an FRL rate with or without DSC),
  quantization range, pixel repetition, transfer function, colorimetry, ALLM, and whether
  the refresh rate varies or could
- `sources` — the sources of the mode's declarations that permit this configuration
- `warnings` — non-fatal warnings about the accepted configuration
- `trace` — a `ReasoningTrace`

## Inputs

`Inputs` borrows the three capability structs, the settings of the built-in rules
(`RuleOptions`) and what the caller wants sent (`SignalRequest`). One value is what
`is_config_viable`, the constraint engine and its rules, the candidate enumerator and the
negotiation pipeline take, so a check, a probe and a negotiation of the same value see the
same inputs.

```text
#[non_exhaustive]
pub struct Inputs<'a> {
    pub sink: &'a SinkCapabilities<'a>,
    pub source: &'a SourceCapabilities,
    pub cable: &'a CableCapabilities,
    pub request: &'a SignalRequest,
    pub rules: &'a RuleOptions,
}
```

`Inputs::new(sink, source, cable)` builds one with the default rules and a request for
nothing; `with_rules` and `with_request` give it others.

## SinkCapabilities

`SinkCapabilities` says what the sink takes. It borrows its lists from the caller, so that it
needs no allocator, and it holds the same fields in every build: every check reads the same
sink, with `alloc` or without.

```text
#[non_exhaustive]
pub struct SinkCapabilities<'a> {
    // DVI or HDMI: the caller's to say
    pub interface: SinkInterface,

    // Video modes declared by the display, one entry per declaration
    pub modes: SinkModes<'a>,

    // Timing range limits (from EDID range limits descriptor)
    pub max_pixel_clock_mhz: Option<u16>,
    pub min_v_rate: Option<u16>,
    pub max_v_rate: Option<u16>,

    // VICs that take only YCbCr 4:2:0, and VICs that take it in addition
    pub ycbcr420_only: VicSet,
    pub ycbcr420_capable: VicSet,

    // Bit depths per color format
    pub color_capabilities: ColorCapabilities,

    // How deep the sink takes YCbCr 4:2:2
    pub edid_version: Option<EdidVersion>,
    pub base_depth: Option<ColorBitDepth>,
    // The encodings the base block itself declares (None: not known)
    pub base_encoding: Option<DigitalColorEncoding>,

    // The HDMI VSDB: whether there is one, and the maximum TMDS clock it states
    pub hdmi_vsdb: bool,
    pub vsdb_max_tmds_mhz: Option<u16>,

    // Both HDMI Forum blocks as one (None: the sink has neither)
    pub forum: Option<ForumFacts>,

    // Whether the sink declares that the quantization range can be selected
    pub rgb_range_selectable: bool,
    pub ycc_range_selectable: bool,

    // HDR and colorimetry
    pub hdr_static: Option<&'a HdrStaticMetadata>,
    pub colorimetry: Option<ColorimetryBlock>,

    // Audio the sink declares, for FRL capacity and check_audio (None: unknown)
    pub audio: Option<&'a [ShortAudioDescriptor]>,
    pub basic_audio: bool,
    pub multi_streams: u8,
    pub audio_3d_descriptors: u8,

    // What the ranker reads
    pub preference: SinkPreference<'a>,
}

#[non_exhaustive]
pub struct SinkPreference<'a> {
    pub preferred: Option<&'a VideoMode>,   // the base block's preferred timing
    pub displayid_preferred: SourceList<DISPLAYID_PREFERRED_CAPACITY>,
    pub native: Option<(u16, u16)>,         // the panel's size (DisplayID)
}
```

`VicSet`, `SourceList`, `ColorCapabilities`, `HdrStaticMetadata` and `ColorimetryBlock` are
from `display-types`.

**Building one.** `SinkCapabilities::new(interface, modes)` states nothing else, and a
`with_*` method sets each other field. There is no `Default`: there is no default interface.
A sink made with `new` takes no format until its colours are stated.

**Modes.** `SinkModes` borrows a `&[VideoMode]`, or a `&[Option<VideoMode>]` whose empty slots
are skipped, as a parser without an allocator fills them. Entries stay in order, equal ones
too: grouping them is the enumerator's.

**From a parsed EDID.** With `alloc`, `SinkCapabilities::from_display` fills one from a
`DisplayCapabilities` (from `display-types`), borrowing its lists, and returns what it found
amiss as `SinkBuildWarning`s. `SinkConversion` holds the choices it leaves to the caller: the
CTA revision from which the YCbCr flags count, which block gives the colour depth, which HDMI
Forum blocks count, whether the base block's depth bounds the deep colour of the others, and
whether YCbCr 4:4:4 needs its own flag for deep colour.

**The interface** is an argument of both, and is not guessed. Drivers take a sink for HDMI
where its EDID has an HDMI VSDB, and else for DVI; the documentation of `from_display` cites
them.

**The HDMI Forum blocks.** A sink can have the Forum's VSDB, its Sink Capability Data Block, or
both, and they can differ. `ForumFacts::from_blocks` makes one view of them, as
`ForumBlocks` says (both, by default):

```text
#[non_exhaustive]
pub struct ForumFacts {
    pub max_tmds_mhz: Option<u16>,
    pub scdb_tmds_mhz: Option<u16>,   // the HF-SCDB's own, whatever counts
    pub max_frl_rate: HdmiForumFrl,
    pub scdc_present: bool,
    pub dsc: Option<HdmiForumDsc>,
    pub allm: bool,                   // the sink's low latency mode
    pub vrr_min_hz: Option<u8>,       // the VRR range, both ends from one block
    pub vrr_max_hz: Option<u16>,
}
```

Where both count, SCDC and ALLM are there if either declares them, the rates are the larger
ones, and the DSC section is the HF-SCDB's where that declares DSC 1.2, else the HF-VSDB's
where that does, else whichever block has one, the HF-SCDB's first. The VRR range is the
HF-SCDB's where that states a minimum above 0, else the HF-VSDB's where that does, else the
HF-SCDB's. These are chosen; the documentation of `from_blocks` says what drivers do. 4:2:0
deep colour is that of every block that counts, and the conversion puts it in
`color_capabilities`.

**The owned form.** `OwnedSinkCapabilities` (`alloc`) has the same fields with `Vec`s and
values, for dumps and fixtures. It is what `serde` reads and writes; `as_sink` lends it as a
`SinkCapabilities`, and `From` copies one into it. A field absent from serialized data takes
its default, except `interface`, which must be there.

### YCbCr 4:2:0 and declarations

A restriction to YCbCr 4:2:0, and support for it in addition, belong to a VIC: what is sent on
the link. So they apply to every declaration of a mode, not only the one that names the VIC. A
declaration's VIC is the one its source names; without one, the lowest VIC the sink lists (in
a declaration or in either 4:2:0 list) that has the declaration's timing (59.94 Hz counts as
60, and sync polarities are ignored; a declaration without a timing matches by size, scan and
rate). A declaration whose `VideoMode::y420` is set takes YCbCr 4:2:0 too. When no list or
declaration names a mode, `SinkCapabilities::from_display` offers no 4:2:0 at all, whatever
depths the sink declares, and warns. Capabilities built by hand mark their modes the same way:
4:2:0 depths alone give 4:2:0 to no mode, and a marked mode takes 4:2:0 at 8 bits whatever the
depths state: they say what it takes above 8. A candidate offers a color format if any of its
deciding declarations permits it: all of them, except that when the driven mode has a timing,
a declaration without one decides nothing, since it could be any timing of that size and rate.
It is still named in `sources`.

## SourceCapabilities

`SourceCapabilities` says what the source can send, as far as the caller knows. Populating
it from actual GPU hardware is the concern of the source capability discovery library in the
integration layer, not this library.

```text
pub enum Limit<T> { Known(T), Unknown }
pub enum Support<T> { No, Yes(T), Unknown }

#[non_exhaustive]
pub struct SourceCapabilities {
    pub max_tmds_clock_khz: Limit<u32>,          // Known(0): no TMDS
    pub max_frl_rate: Limit<HdmiForumFrl>,       // Known(NotSupported): TMDS only
    pub formats: Limit<ColorCapabilities>,       // encodings and depths it outputs
    pub dsc: Support<DscCapabilities>,
    pub vrr: Support<SourceVrr>,                 // whether it can vary the refresh rate
    pub scrambling: bool,                        // true unless stated
    pub stereo: bool,                            // false unless stated
    pub interlace: bool,                         // true unless stated
    pub quirks: QuirkFlags,
}
```

`SourceVrr { max_v_total: Option<u32> }` is the most lines a frame can have, which bounds how
low the rate of a mode can go; `None` and `Some(0)` state no limit.

`new(max_tmds_clock_khz, max_frl_rate)` knows the two link rates and leaves `formats`, `dsc`
and `vrr` unknown; a `with_*` method sets each other field. `unknown()`, which `Default` is too,
states nothing. The fields are public, so a caller that knows one rate alone assigns it.
`HdmiForumFrl` is from `display-types`. FRL rates are cumulative — declaring a maximum
implies support for all lower tiers — so a single `max_frl_rate` is the right
representation.

A source that knows little of its hardware (a compositor, from DRM) leaves the rest unknown
rather than inventing a limit, which would be acted on without a word. **An unknown limit
refuses nothing and ranks nothing**: the FRL ceiling, TMDS clock and DSC checks do not hold
a candidate to it, and the enumerator offers the FRL rates the sink and cable allow, and
compression where the sink takes it. A candidate that depends on an unknown limit carries
one `Warning::SourceUnknown { limits }`, naming each it depends on:

| `UnknownLimits` | Candidates that depend on it |
|-----------------|------------------------------|
| `TMDS_RATE`     | those on TMDS                |
| `FRL_RATE`      | those on FRL                 |
| `DSC`           | compressed ones              |
| `FORMATS`       | all but RGB at 8 bits        |
| `VRR`           | those on which VRR is asked for and possible |

Ranking such a candidate down would put every TMDS mode above every FRL mode, so it does
not: between two otherwise equal configurations the lower link rate wins, as for a known
source. So **the first entry may not be programmable** (an old source and a 4K60 sink): the
caller tries the entries in order, a KMS caller with a test commit, or states the limits it
knows. The cable is not made unknown: `CableCapabilities::unconstrained()` stays the default.
A `max_tmds_clock` of 0 states no limit, unlike a source's `Known(0)`.

## CableCapabilities

`CableCapabilities` is a plain struct the caller fills in manually. Populating it from
actual cable identification (e.g. HDMI cable type marker read from the sink EDID, or
user-supplied override) is the concern of the integration layer, not this library.

```text
#[non_exhaustive]
pub struct CableCapabilities {
    pub max_frl_rate: HdmiForumFrl,  // NotSupported = TMDS-only cable
    pub max_tmds_clock: u32,         // in kHz; 0 states no limit
}
```

A cable states its two rate ceilings and no HDMI version: nothing would read one.
`HdmiForumFrl` is from `display-types`. A cable may be the binding constraint even when
both source and sink are HDMI 2.1 capable.

`CableCapabilities::unconstrained()` is provided as a convenience for callers that have
no cable information and wish to fall back to the optimistic assumption (source + sink
limits only).

## Internal Architecture

The negotiation layer is structured into four components, each defined as a trait with a
default implementation. Callers can substitute any component without forking the crate.
The constraint engine additionally supports rule injection — adding checks on top of the
default implementation — via a `ConstraintRule` trait and a `Layered` combinator.

```text
pub trait ConstraintEngine { ... }
pub trait CandidateEnumerator { ... }
pub trait ConfigRanker { ... }      // see "Ranker"
pub trait ConfigResolver { ... }
```

The components are wired together via `NegotiatorBuilder`, which accepts concrete
implementations for each slot and falls back to the defaults when none is supplied.

### 1. Constraint Engine

Determines whether a given configuration is valid for the supplied sink, source, and cable.
Returns structured violations, not just a boolean.

The default implementation enforces HDMI rules, in this order
(`engine::checks::DEFAULT_CHECKS`): the sink listing the mode, the source's interlace and
stereo, FRL ceiling, refresh rate range, pixel clock ceiling, TMDS clock ceiling,
scrambling, colour encoding, bit depth, the source's format, DSC (which asks for
the sink's flags for the depth and for 4:2:0, `RuleOptions::dsc_sink_flags`), FRL capacity (the
costliest, and a candidate rejected for a more basic reason is reported for that reason),
and last two rules that refuse nothing: whether the sink takes the audio stream asked for
(a check list without it loses `Warning::AudioNotDeclared`) and the unknown limits of the
source (without it, `Warning::SourceUnknown`). Callers can wrap or replace it to add vendor-specific
constraint rules (e.g. platform bandwidth caps, quirk overrides) without touching the rest
of the pipeline.

`ModeListedCheck` refuses a mode the sink does not list
(`Violation::ModeNotListed`), unless the source sets `QuirkFlags::ACCEPT_UNLISTED_MODES`: for
a custom mode, a fallback for a sink with no readable EDID, or a caller's own list in
`SliceEnumerator`. A mode is listed where an entry of `SinkCapabilities::modes` is equal to
it, is one mode with it under the grouping rule (`SameTiming` by default), or is of the same
VIC with the same stereo signalling, so 59.94 Hz is listed by its VIC's 60 Hz entry, and a
mode that states no aspect by a 16:9 one. `Declarations::matching` gives those entries, and
every rule that asks what the sink declared reads them from
`CandidateConfig::declarations`. Refusing is chosen: one driver was found to do it
(Amlogic's), and the Linux DRM drivers accept a mode userspace supplies.

`negotiate`, `check`, `resolve` and `is_config_viable` prepare a candidate by one function:
they set the declarations, and check the mode that would be driven: a mode listed with its
pixels unrepeated in the form the link carries, and a mode without a pixel clock with the
timing of a matching declaration that has one (at its exact rate first, then, for a 2D mode,
a 2D one, then of the VIC it carries, then by `DetailOrder`). A pixel clock of 0 states none,
here and in every rule. Where no declaration has one, the rate
checks take an estimate and an accepted configuration carries `Warning::TimingEstimated`; where
no estimate can be made, as for a mode with no refresh rate, they check nothing and it carries
`Warning::TimingUnknown`. A caller of a constraint engine alone sets
`CandidateConfig::declarations` itself; `CandidateConfig::new` takes the mode as listed.

What a source states it cannot do is refused, each by a rule of its own:

| Rule             | Refuses                                        | Violation             |
|------------------|------------------------------------------------|-----------------------|
| `InterlaceCheck` | an interlaced mode, where `interlace` is false | `InterlaceUnsupported` |
| `StereoCheck`    | a stereo timing, where `stereo` is false       | `StereoUnsupported`   |
| `ScramblingCheck` | a TMDS rate above 340 MHz as sent, where `scrambling` is false | `ScramblingUnsupported { required_khz }` |
| `SourceFormatCheck` | an encoding or depth that known `formats` lack | `SourceFormatUnsupported { color_encoding, bit_depth }` |

A stereo timing is one that `stereo` or a `type_ix_stereo` of `Stereo` marks. `source.stereo`
means that the source adds the 3D signalling itself, since the configuration does not carry
it, and HDMI 3D sent on an ordinary mode is not seen. A timing is refused if every
declaration that describes it is stereo. Under `SameTiming` a stereo entry and a plain one
are two modes, so the plain one is offered and the stereo one refused; a grouping rule of the
caller's that makes them one mode has it taken, driven by an entry that is not stereo.
NVIDIA, Qualcomm and Tegra do not read the stereo bits and send such a timing like any other;
`stereo` set to `true` offers it as they do.

Where drivers differ, the built-in rules take a setting, a field of `RuleOptions`:

- The refresh rate check bounds only a mode the sink does not list
  (`refresh_rate_scope`: `RangeLimitScope::Unlisted`; `All` bounds listed modes too), and so
  only one the source accepts unlisted. Under
  `Unlisted` a negotiation over the sink's list rejects nothing by the range and reports no
  inverted one. It compares a mode's rate with the sink's whole-hertz limits as
  `refresh_rate_comparison` says (`RoundedHz` by default, `OnePercent`, `TruncatedHz`), each
  end by itself: a sink with only one is held to that one. A range whose minimum is above its
  maximum is not applied, and accepted configurations carry
  `Warning::RefreshRateRangeInverted`; `inverted_range` can instead compare it as written or
  replace it with 60 Hz.
- The pixel clock check holds a mode to the sink's maximum pixel clock, exactly, in kHz, as
  `pixel_clock_scope` says: unlisted ones by default, as the refresh rate check, but set on
  its own.
- A DVI sink is refused FRL by default; `dvi_frl` set to `DviFrl::AsStated` gives it the
  rates its HDMI Forum block states, still RGB at 8 bits.
- The TMDS clock check takes the sink's stated rate with or without SCDC by default. A DVI
  sink that states none is held to 165 MHz. With `scdc_requirement` set to
  `ScdcRequirement::Above340Mhz`, a sink whose HDMI Forum block does not declare SCDC and a
  rate is held to 340 MHz, above which a link is scrambled. `unstated_hdmi_tmds_mhz` is the
  ceiling of an HDMI sink that states no rate: 340 MHz by default, or `None` for none.
  `tmds_rate_choice` says which of the HDMI VSDB's and the HDMI Forum block's rates is the
  limit (by default the Forum's where it states one, else the VSDB's).
  The rate is display-types' `tmds_character_rate_khz`, rounded up to the next kHz; a
  candidate it gives none, such as 6 bits or 4:2:2 at 16, is refused whatever the limits
  (`Violation::NoTmdsRate`). The bit depth check refuses 6 and 14 bits on every link.
  YCbCr 4:2:2 up to 12 bits is sent at the 8-bit rate and held to the limits at it;
  `ycbcr422_sink_rate` set to `Ycbcr422SinkRate::ByDepth` holds the sink's stated or
  unstated ceiling against the rate multiplied by the depth instead, but not the 340 MHz of a
  sink that cannot be scrambled.
  A violation names a ceiling the EDID does not state (the unstated HDMI one, DVI's
  165 MHz, `Nvidia`'s 340 MHz where neither block states that number, and the SCDC cap) as
  `LimitSource::SinkAssumed`, and `Sink` where a stated limit equals an assumed one. Where
  several share the binding limit, the order is cable, source, sink, assumed sink.
- YCbCr 4:2:2 is offered on 480i and 576i as on any mode;
  `ycbcr422_sd_interlaced` set to `Ycbcr422SdInterlaced::Refused` refuses it there.
- How deep a sink takes YCbCr 4:2:2 is read from its EDID by default; `ycbcr422_depth` can
  say 12 bits whatever it declares, or go by the source's own limit.

The settings are in `RuleOptions`, which `Inputs` borrows: `Inputs::new` takes the defaults,
and `with_rules` sets others, for the probe, an engine and a negotiation alike:

```rust
use concordance::engine::checks::{RangeRateComparison, ScdcRequirement};
use concordance::{
    CableCapabilities, Inputs, RuleOptions, SinkCapabilities, SinkModes, SourceCapabilities,
};
use display_types::SinkInterface;

let (sink, source, cable) = (
    SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default()),
    SourceCapabilities::default(),
    CableCapabilities::default(),
);
let rules = RuleOptions::new()
    .with_refresh_rate_comparison(RangeRateComparison::OnePercent)
    .with_scdc_requirement(ScdcRequirement::Above340Mhz);
let inputs = Inputs::new(&sink, &source, &cable).with_rules(&rules);
```

A check list of one's own, given to `DefaultConstraintEngine::with_checks`, is for adding or
leaving out a rule. A list copied from `DEFAULT_CHECKS` does not follow checks added to it
later, so copy it again when upgrading.

The default engine is also exposed directly as the `no_std`-compatible binary probe:

```text
pub fn is_config_viable(
    inputs: Inputs<'_>,
    config: &CandidateConfig,
) -> CheckResult<Warning, TaggedViolation<Violation>>  // Warnings or Violations, same type in every build
```

It runs the default engine on one configuration, as the negotiator runs its engine on each
candidate. Firmware and embedded consumers with one configuration to judge use it; for the
order of all of them without an allocator, see [below](#the-order-without-storage).

#### One configuration

A caller with a list and an order of its own asks for each configuration by itself:

```text
impl NegotiatorBuilder {
    pub fn check(&self, inputs: Inputs<'_>, candidate: &CandidateConfig<'_>)
        -> CheckResult<Warning, Violation>;
    pub fn resolve(&self, inputs: Inputs<'_>, candidate: &CandidateConfig<'_>)
        -> Result<NegotiatedConfig, Violations<Violation>>;
}
pub fn resolve(inputs: Inputs<'_>, candidate: &CandidateConfig<'_>) -> ...; // all defaults
```

`check` judges by the negotiator's rules and grouping rule; `resolve` also completes the
configuration as a negotiation does, without a ranker. Two things differ from a negotiation
of the same inputs, since the request and the mode are this one candidate's: the picture
aspect the candidate's mode states is asked for where the request has none, and a requested
pixel repetition is carried, with a warning, also where the mode's VIC does not allow it.
Both calls take a mode as the sink or the caller lists it, not the mode of a resolved
configuration. Both are in every build.

#### The order without storage

`negotiate` returns a list, which needs `alloc`. `rank_into` gives the same configurations
in the same order from the caller's slots and output slice, in every build. Their warnings,
sources and traces are the same too, without `alloc` as far as the
[lists](#negotiatedconfig-and-reasoningtrace) store them, the rest counted:

```text
pub fn rank_into(&self, inputs: Inputs<'_>, slots: &mut [ModeSlot],
                 out: &mut [Option<NegotiatedConfig>]) -> Result<Summary, SlotsTooSmall>;
```

`out` is cleared and then holds the first of the order, as many as fit; the
[`Summary`](#summary) is of all the candidates, and an empty `out` gives it alone. The
candidates are walked twice, once for the counts and the native size the ranker reads, and
once to fill `out`; once where `out` is empty.

Without `alloc` these calls need a large stack, since a configuration is moved by value: built
optimised for thumbv7em with the default components, about 8 KiB for `rank_into` and 12 KiB
for `best_after` (their documentation has the details).

`best_after` gives one configuration at a time, with no output slice:

```text
pub fn best_after(&self, inputs: Inputs<'_>, slots: &mut [ModeSlot], previous: Option<&Cursor>)
    -> Result<BestAfter, SlotsTooSmall>;

pub struct BestAfter { pub next: Option<(NegotiatedConfig, Cursor)>, pub summary: Summary }
```

Without a cursor it gives the first of the order, with one the configuration that follows, so
that repeated calls give `negotiate`'s list and then `None`. It is the step for a sink or a
source that refuses a configuration. A `Cursor` holds the configuration's `resolved`, its
facts, its place in the enumeration (which orders equal ones) and the native size, so a call
with one walks the candidates once. A candidate called equal to the cursor's and enumerated
after it costs one more walk, up to the cursor, which tells a repeat from a new
configuration. A cursor belongs to the inputs and the negotiator it was made with.

#### Constructing a `VideoMode` on firmware targets

`is_config_viable` requires a `CandidateConfig` holding a `&VideoMode`. Firmware that does
not go through EDID parsing has two construction paths:

**Standard CTA modes (recommended)** — use `display_types::cea861::vic_to_mode`. Every
standard HDMI mode has a Video Identification Code; `vic_to_mode` returns a `VideoMode` with
the exact pixel clock from the CEA-861 timing table, so the pixel clock constraint checks are
precise:

```rust,no_run
# use display_types::cea861::vic_to_mode;
// VIC 97 = 3840×2160 @ 60 Hz, 594 000 kHz
let mode = vic_to_mode(97).expect("VIC 97 is in the table");
```

VIC numbers for common modes: 16 = 1080p@60, 31 = 1080p@50, 93 = 4K@24, 97 = 4K@60,
118 = 4K@120 (FRL, or 4:2:0 on TMDS). The full table is in `display-types/src/cea861/vic_table.rs`.

A mode that is not in `SinkCapabilities::modes` is refused unless the source sets
`QuirkFlags::ACCEPT_UNLISTED_MODES`.

**Non-CTA / custom timings** — use `VideoMode::new` followed by `.with_pixel_clock` if the
exact clock is known:

```rust,no_run
# use display_types::VideoMode;
// Custom panel: supply the exact pixel clock from the PLL or hardware register.
let mode = VideoMode::new(1920, 1200, 60u16, false).with_pixel_clock(154_000);
```

Without `.with_pixel_clock`, the pixel clock is derived via CVT-RB estimation, which
under-estimates for HDMI Forum CTA modes by roughly 10–15% and can produce false accepts in
bandwidth ceiling checks. An accepted configuration that was checked at an estimate carries
`Warning::TimingEstimated`. A mode without a refresh rate has no estimate: its rates are not
checked, and it carries `Warning::TimingUnknown`. A mode without a refresh rate that the
sink's refresh range would bound carries `Warning::RefreshRateUnknown`. For custom timings
where the exact clock is unavailable, the estimate is the best option — just note the caveat
for modes near a bandwidth ceiling.

#### FRL capacity

`FrlCeilingCheck` only compares an FRL rate with the sink's, source's and cable's ceilings.
Whether that rate can actually carry the mode is `FrlCapacityCheck`'s question, answered by
the `frl` module's `frl_capacity`: a line fits only if its audio packets fit in the
blanking, the active video can borrow what it needs from the blanking (at most 400
tribytes), and the line's characters plus the link overhead fit in the characters the rate
delivers per line.

**No ground truth.** This computation follows the public implementations of the same procedure, amdgpu's
`dml1_frl_cap_chk` and i915's FRL DFM, which share the procedure and its constants and
differ in details. Where one contradicts its own comments or other formulas, the
consistent reading is used (the blanking time counts one character per tribyte; the
Audio Clock Regeneration packet is not compressible; the borrow limit applies). Where
neither reading is visibly wrong, the point is an `Assumptions` flag (characters per line
floored or rounded up, the margin's tolerance, the overhead's truncation, two audio
layout and rate questions, and EDID 1.3 versus 1.4 for DTD borders).

**Evaluated at every reading.** `frl_capacity` evaluates every combination of the
assumptions that apply and reports the worst (`strict`) and the best (`permissive`)
evaluation, with every intermediate value, and the assumptions that alone decide. That
band is the honest extent of what is known; when a point is settled (a further public
source, an erratum, hardware evidence), its flag stops applying and the band narrows.
All arithmetic is exact integer arithmetic, `no_std`, no allocation.

| Strict | Permissive | Outcome |
|---|---|---|
| fails | fails | rejected: `Violation::FrlCapacityExceeded { rate, shortfall, audio }` |
| fails | passes | accepted with `Warning::FrlCapacityMarginal { rate, deciding, shortfall }` |
| passes | passes | accepted |

A candidate whose capacity cannot be checked (a mode without `h_blank` or an exact pixel
clock, a DSC candidate) or not fully (an audio format no implementation models; no audio
data for the sink) is accepted with `Warning::FrlCapacityUnverified { rate, reason }`,
never silently. The violation and warnings carry what explains the outcome;
`FrlCapacityCheck::report(inputs, config)` returns the full report on demand, deterministic,
so a driver can compare it with its own vendor check, or replace the rule.

**Audio.** Audio travels in the blanking, so it takes part in whether a rate carries a mode.
`RuleOptions::frl_audio_load` says which load is counted:

| `FrlAudioLoad` | What is counted |
|---|---|
| `Stated` (default) | the stream `SignalRequest::audio` states, at its own channels and rate; with none, as `SinkMaxima` |
| `SinkMaxima` | the sink's highest channel count and highest sample rate, each over all its descriptors, in High Bit Rate packets where DTS-HD or MLP is listed, extended and reserved format codes left out |
| `SinkMaximaSample` | the same over every descriptor, extended and reserved codes too, in Audio Sample Packets |
| `PerDescriptor` | the heaviest single descriptor (`AudioLoad::from_descriptor`, at IEC 61937 rates) |
| `None` | nothing |

Where a rate carries the video and not the video with that load,
`RuleOptions::frl_audio_overflow` says what follows:

| `FrlAudioOverflow` | Outcome |
|---|---|
| `RejectStated` (default) | a stated stream rejects; a load taken from the sink's declarations accepts with `Warning::AudioExceedsLink { rate, fits }` |
| `Reject` | `Violation::FrlCapacityExceeded`, its `audio` naming the load |
| `ReduceThenReject` | where the format cannot be compressed, two channels at 48 kHz are counted: `Warning::AudioReduced { load, unmet }`, or the violation where that does not fit either. Where it can, the violation |
| `Warn` | `AudioExceedsLink` |

`fits` is the PCM stream, of those the sink declares, with the most channels and then the
highest rate that the rate carries no worse than the video alone; stating it gives the
configuration without the warning. The ranker moves `AudioExceedsLink` back as it does a
marginal rate.

The settings that give what each driver does (citations on the types):

| Driver | `frl_audio_load` | `frl_audio_overflow` |
|---|---|---|
| amdgpu | `SinkMaximaSample` | `Reject` |
| NVIDIA | `SinkMaxima` | `ReduceThenReject` |
| HiSilicon, Xilinx | `Stated`, with the stream stated | `Reject` |
| Amlogic | `None` | not reached |

`frl_capacity` borrows its audio through `FrlAudio`: `None`, `Load` for one load, `OneOf`
for the heaviest of several, and `Descriptors` for the heaviest a sink's Short Audio
Descriptors allow. Where a load has to come from the sink and its audio is unknown (`None`),
each FRL candidate is reported unverified for audio.

**What the sink plays.** Apart from the link, `pcm_capabilities(sink, rules)` lists the PCM
streams a sink takes and `check_audio(sink, stream, rules)` judges one stream; both are in
every build. Every HDMI sink takes two channels at 32, 44.1 and 48 kHz, and a DVI sink takes
no audio. A configuration carries `Warning::AudioNotDeclared { why }`, TMDS ones too, where
the stream asked for does not pass; nothing is rejected for it.

| `RuleOptions` | Default | Other |
|---|---|---|
| `audio_limits` | `PerDescriptor`: one descriptor, read as what its carrier needs, covers rate and channels (Linux ALSA) | `Unions`: any declared rate with the most declared channels (HD-audio) |
| `pcm_channels` | `AnyDescriptor` | `LpcmOnly`: at most the channels of the largest L-PCM descriptor (format code 1 only, so L-PCM 3D Audio is bounded by it and does not raise it). The bound is PipeWire's count; without such a descriptor PipeWire offers no HDMI profile, and the two channels kept are this crate's |
| `compressed_formats` | `NotGated`: a compressed stream needs only a carrier the sink takes (Kodi, PulseAudio) | `Listed`: and a descriptor of its format (PipeWire's encoder profiles) |

Sample sizes are not judged.

Which of the rates that fit to prefer, and what to do with marginal or unverified
candidates, is the ranker's and `NegotiationPolicy`'s (see criterion 3 below).

#### Rule injection

`ConstraintEngine` enables full replacement of the constraint policy, but replacement
requires reimplementing all HDMI rules — forking in disguise. For the common
case of adding rules on top of the default checks, a finer-grained unit of extensibility
is provided:

```text
pub trait ConstraintRule<V: Diagnostic, W: Diagnostic = Warning> {
    fn display_name(&self) -> &'static str;
    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V>;
    // Required: an empty body when the rule has nothing to report.
    fn warnings(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>,
                warn: &mut dyn FnMut(W));
}
```

`ConstraintRule<V, W>` is the unit of a single check — it either finds a violation of type
`V` or it doesn't, and for a candidate no rule rejected it may report warnings of type `W`
(the built-in `Warning` unless a custom engine needs its own). `ConstraintEngine`
coordinates a full pass (collecting all violations, or short-circuiting on the first in
no-alloc mode), and collects the rules' warnings for accepted candidates; `TaggingAdapter`
and both `Layered` forms forward them.

A `Layered<E, R>` combinator extends a base engine with an additional rule, running both
in sequence. The extra rule must produce the same violation type as the engine:

```text
impl<E, R> ConstraintEngine for Layered<E, R>
where
    E: ConstraintEngine,
    R: ConstraintRule<E::Violation, E::Warning>,
{
    type Warning = E::Warning;
    type Violation = E::Violation;
    // ...
}
```

`NegotiatorBuilder` exposes a composing entry point so a caller never needs to construct
`Layered` directly. The builder wraps the supplied rule in a `TaggingAdapter` that
automatically prefixes each violation with the rule's `display_name`, matching the tagging
format of the built-in violations:

```text
impl<E, En, R, Re> NegotiatorBuilder<E, En, R, Re> {
    pub fn with_extra_rule<X, V>(self, rule: X)
        -> NegotiatorBuilder<Layered<E, TaggingAdapter<X>>, En, R, Re>
    where
        E: ConstraintEngine<Violation = TaggedViolation<V>>,
        X: ConstraintRule<V, E::Warning>,
        V: Diagnostic + 'static,
    { ... }
}
```

A platform-specific caller writes only their rule and passes it in:

```rust,no_run
# #[cfg(feature = "alloc")] {
# use concordance::{NegotiatorBuilder, CableCapabilities, CandidateConfig, Inputs, SinkCapabilities, SinkModes, SourceCapabilities, Violation};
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

`DefaultConstraintEngine` is itself decomposed into `ConstraintRule` implementations
internally, so advanced callers who need selective control — including or excluding
specific built-in checks — can compose their own engine from individual rules without
reimplementing any of the HDMI rules.

#### Hard filters for compositor and driver callers

`with_extra_rule` is the right mechanism for any go/no-go constraint that does not belong
in the HDMI rule set — resolution floors, refresh rate ceilings, aspect ratio
enforcement, or platform-specific bandwidth caps. A rule that returns `Some(violation)` for
every candidate outside an acceptable range will exclude those candidates from the ranked
output cleanly, without touching the ranker or the policy.

Examples:

```text
// Exclude all modes below 1080p total pixels.
struct MinResolutionRule { min_pixels: u32 }

impl ConstraintRule<MyViolation> for MinResolutionRule {
    fn display_name(&self) -> &'static str { "min_resolution" }
    fn check(&self, _: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<MyViolation> {
        let pixels = config.mode.width as u32 * config.mode.height as u32;
        if pixels < self.min_pixels { Some(MyViolation::ResolutionBelowMinimum) } else { None }
    }
    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {} // nothing to warn about
}

// Exclude interlaced modes entirely.
struct NoInterlacedRule;

impl ConstraintRule<MyViolation> for NoInterlacedRule {
    fn display_name(&self) -> &'static str { "no_interlaced" }
    fn check(&self, _: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<MyViolation> {
        if config.mode.is_interlaced() { Some(MyViolation::InterlacedNotPermitted) } else { None }
    }
    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {}
}

let configs = NegotiatorBuilder::default()
    .with_extra_rule(MinResolutionRule { min_pixels: 1920 * 1080 })
    .with_extra_rule(NoInterlacedRule)
    .negotiate(Inputs::new(&sink, &source, &cable)).configs;
```

Soft preferences — preferring a specific refresh rate, or ranking RGB above YCbCr within the
same resolution — belong in the `NegotiationPolicy` or a custom `ConfigRanker`, not in
constraint rules. The distinction: a constraint rule eliminates candidates; a ranker orders
those that remain.

### 2. Enumerator

Generates all candidate configurations from the intersection of sink, source, and cable
capabilities. Completely policy-free: the enumerator produces candidates; it never
pre-filters based on perceived usefulness. It does not offer what no candidate could be made
of: FRL rates above the lowest ceiling known of sink, source and cable; compression that the
sink or the source lacks; and colour formats and bit depths the sink does not take (4:2:2 is
offered at 8, 10 and 12 bits, whatever the sink's depths for it). Those are in no rejection
log. Every other rejection happens in the constraint engine.

The default enumerator groups a sink's declarations of one mode into one candidate, which
carries them all. Two accepted candidates are one configuration where what is driven
(`resolved`) and what ranking knows of their warnings (`Warnings::facts`) are equal, and the
first enumerated stands.

Custom enumerators can restrict or expand the candidate set (e.g. to limit enumeration to a
specific resolution list on embedded targets) without altering constraint or ranking logic.

See [`doc/enumerator.md`](enumerator.md) for a detailed description of the Cartesian product
dimensions, pre-filtering optimisation, and iterator implementation.

### 3. Ranker

Orders the validated candidates according to a `NegotiationPolicy`. The default policy
encodes a sensible preference (the native size, the sink's preferred refresh rate, then full
color before refresh rate before bit depth), but the caller can supply an override.

A `ConfigRanker` compares two configurations. It sees each as a `Ranked`, the
`ResolvedDisplayConfig` and the `RankFacts` of its warnings, and reads a `RankingContext`: the
policy, the sink's preferred mode and the native size. It reads no list and no warning:

```text
pub trait ConfigRanker {
    fn compare(&self, a: &Ranked<'_>, b: &Ranked<'_>, context: &RankingContext<'_>) -> Ordering;
    fn explain<V>(&self, config: &Ranked<'_>, context: &RankingContext<'_>,
                  trace: &mut ReasoningTrace<V>);
}
```

`compare` is a total preorder, `Less` first; configurations that compare equal stay in the
order of enumeration. `explain` records in a configuration's trace what was applied to it.

`RankingContext::new` takes the policy, the sink and the accepted configurations, which it
reads once, without storage, for the native size. `negotiate` does this and sorts; a caller
with a list of its own, built with `resolve`, does the same before it compares any two.
`compare` and `RankingContext::new` need no `alloc`.

Named policy presets (`BEST_QUALITY`, `BEST_PERFORMANCE`, `POWER_SAVING`) are values of
`NegotiationPolicy`, which every ranked call reads. A caller takes one and sets its fields; a
preference that the fields cannot say (a particular refresh rate, say) takes a `ConfigRanker`
of its own.

#### Default ranking algorithm

`DefaultRanker` implements a stable multi-criterion sort. The comparison function applies
criteria in priority order; the first non-equal result determines the relative order of two
configs. Higher-ranked configs appear earlier in the output.

**Native size.** `NegotiationPolicy::native_size` says which size is the native one:

- `Derived` (default): the first of these that some accepted candidate has: the sink's stated
  `native` size; the size of its `preferred` mode, or of a larger one of its
  `displayid_preferred` modes (larger than the preferred mode whether or not that is accepted;
  a sink without a preferred mode has its marked modes in that place); where the preferred
  mode is a CE format (`mode_to_vic` gives it a VIC) and a larger CE format of the same
  picture aspect is accepted, the largest of those counts; the largest accepted. So a 4K
  television that prefers 1920×1080 counts 3840×2160, one that also lists 4096×2160 (another
  aspect) still counts 3840×2160, and a 1440p monitor that takes 2160p counts 2560×1440.
- `Preferred`: the preferred mode's size if accepted, else the largest accepted.
- `LargestAccepted`: the largest accepted pixel count.

The largest accepted is a pixel count, so two sizes that share it are both native. With no
accepted configuration there is no native size: the size criteria of a comparison then treat
every size as one no taller than the native one. Only `LargestAccepted` leaves taller sizes
where they are.

**Sort criteria, in order:**

| # | Criterion                     | Direction         | Controlled by                                  |
|---|-------------------------------|-------------------|------------------------------------------------|
| 1 | Compressed, capacity unverified | without last    | unless `trust_unverified_dsc`                  |
| 2 | Compressed                    | uncompressed first | `dsc_order = UncompressedFirst`               |
| 3 | FRL capacity warning          | without first     | `frl_marginal`, `frl_unverified`               |
| 4 | Size class                    | native, then no taller, then taller (smaller area first) | `prefer_native_resolution`, `native_size` |
| 5 | Preferred refresh rate        | at least it first | `prefer_preferred_refresh`                     |
| 6 | Estimated timing              | stated first      | always                                         |
| 7 | Requests not met              | fewer first       | always                                         |
| 8 | Variable refresh rate possible | possible first   | `prefer_vrr`                                   |
| 9 | Other sizes no taller         | progressive, then larger area | `prefer_preferred_refresh` with `prefer_native_resolution` |
| 10 | Quality/performance dimension | see below        | `prefer_color_fidelity`, `prefer_high_refresh`, `fidelity_order` |
| 11 | Scan, compression, FRL rate, area | progressive, uncompressed, lower rate, larger area | always |

**Size class (criterion 4).** A size taller than the native one has the source render more for
the sink to scale down, so it follows the others. Height decides, because a native size can
be narrower than the panel. Under `LargestAccepted` nothing is moved back.

**Preferred refresh rate (criteria 5 and 9).** A candidate meets it at the preferred mode's
rate or faster, compared in whole hertz; an interlaced one does not meet a progressive
preference. It is a threshold, not "the preferred mode first": a 144 Hz monitor that prefers
60 Hz still gets 144. It keeps a slow mode of another size, or 4K RGB at 30 Hz on a
television preferring 60, from leading on fidelity. Criterion 9 keeps a small mode with a
high refresh rate, 640×480 at 75 Hz say, behind the larger sizes. Both need the sink and a
preferred mode with a rate. `BEST_QUALITY` sets `prefer_preferred_refresh`; the other two
presets do not.

**Timing and requests (criteria 6 to 8).** A configuration checked at an estimate of its
timing (`TimingEstimated`) follows the stated ones that the criteria above leave level with it.
Then fewer requests not met come first: one each for colorimetry (`ColorimetryRefused`,
`ColorimetryNotOfFormat`), HDR (`HdrNotPermitted`), ALLM (`AllmNotDeclared`), VRR
(`VrrNotPossible`) and audio (`AudioNotDeclared`, and `AudioReduced` with `unmet`). No other
warning counts: `AspectNotListed` and `RepetitionNotAllowed` say how one mode is signalled,
and ranking on them would put a small mode above a large one; with `ColorimetryUndeclared`
and `RangeNotSignallable` the request is sent as asked. With `prefer_vrr`, off in every preset,
configurations that could run with a variable refresh rate (`Vrr::Permitted` or
`Vrr::Enabled`) then come first. All three come before criterion 9, so among the sizes no
taller than the native one a smaller mode that meets them leads a larger one that does not.

**Quality/performance dimension (criterion 10).** The two policy flags jointly determine
which sub-criteria are applied and in what order, and `fidelity_order` which order they take:

| Flags | `FidelityOrder::Desktop` (default) | `FidelityOrder::DepthFirst` |
|---|---|---|
| `prefer_color_fidelity` | progressive, depth floor, color format, refresh rate, bit depth | bit depth, color format, refresh rate |
| `prefer_high_refresh` only | refresh rate, progressive, depth floor, color format, bit depth | refresh rate, bit depth, color format |
| neither (power saving) | lower refresh rate, depth floor, fewer bits per pixel on the link, color format, lower bit depth | lower refresh rate, lower bit depth, simpler color format |

The first two rows are descending. Power saving prefers lower bandwidth and power draw, so it
takes the lower refresh rate and, under `DepthFirst`, the lower depth and simpler format.

**High refresh and power saving under `Desktop`** weigh color as the desktop order does.
Once a depth is at its floor or above, full color comes before more depth in high refresh too. Power saving takes the fewest bits per
pixel on the link, counted without compression as the FRL capacity model counts them:
`3 × bpc` for RGB and YCbCr 4:4:4, 24 for 4:2:2 at every depth, `3 × bpc / 2` for 4:2:0. So
4:2:0 at 8 bits (12) stays first, and 4:2:2 (24) is taken neither for its lower chroma nor
ahead of RGB at 8 bits, which takes as many and is converted less; of two that take as many,
the higher color format quality comes first, then the lower depth.

**Depth floor.** The floor is `hdr_depth_floor` bits per component (10 in every preset) for a
configuration with an HDR transfer function, and 8 for SDR. A configuration below its floor
comes after one that is not, so that an HDR request is not answered at 8 bits where 10 fit,
nor an SDR picture at 6 where 8 fit. `DepthFirst` does not read it.

`DepthFirst` puts 4:2:0 at 12 bits above RGB at 8 bits, and RGB 12-bit at 60 Hz above RGB
8-bit at 144 Hz. These are preferences, not behaviour a standard or a sink depends on.

**The order of earlier releases** takes `native_size = LargestAccepted`, `fidelity_order =
DepthFirst`, `prefer_preferred_refresh = false` and, for what was `penalize_dsc`, `dsc_order`.
No setting turns off what else is new: a stated timing before an estimated one (criterion 6),
fewer unmet requests first (criterion 7), and of two otherwise equal the uncompressed one first
(criterion 11). The place of an unverified compressed configuration (criterion 1) stays unless
`trust_unverified_dsc` is set.

**Color format quality.** Ranked 3 → 0: `Rgb444` (3), `YCbCr444` (2), `YCbCr422` (1),
`YCbCr420` (0). RGB ranks above YCbCr444 at the same chroma resolution because it requires
no color-space conversion at the sink. In power-saving mode under
`DepthFirst` the order is reversed: `YCbCr420` comes first because it carries the least chroma
data.

**Compression (criteria 1, 2 and 11).** DSC is "visually lossless" but still lossy, and
sources avoid it where they can; the documentation of `DscOrder` says how far and cites them.
Of two otherwise equal configurations the uncompressed one comes first,
whatever its rate (criterion 11). `dsc_order` says the rest: under `CompeteWhenVerified`
(`BEST_QUALITY`, `BEST_PERFORMANCE`) a compressed configuration competes with the
uncompressed ones on depth and encoding; under `UncompressedFirst` (`POWER_SAVING`) it comes
after all of them.

Either way, a compressed configuration whose capacity nobody checked
(`FrlCapacityUnverified`) comes after every other one (criterion 1), so that it never
outranks an uncompressed one. **Nothing computes a compressed link's capacity yet**, so with
the built-in checks every compressed configuration is unverified and comes last. A caller
that computes it, and drops or marks what does not fit, sets `trust_unverified_dsc`. The mark
comes from `FrlCapacityCheck`: an engine without that check gives no `FrlCapacityUnverified`,
so its compressed configurations are not held back, and `UncompressedFirst` puts them last
there.

**FRL capacity warnings (criterion 3).** `frl_marginal` and `frl_unverified` each say
`Keep` (rank as usual) or `Deprioritize` (rank after every config without that warning).
All presets deprioritize marginal candidates — there is evidence of risk, so a caller
taking the first entry gets a sure configuration whenever one exists — and keep
unverified ones, which mostly mean "could not check": one unmodelled audio format would
otherwise push every FRL candidate below TMDS. There is no option to drop them: the ranker
cannot report what it removes, and accepted candidates are never discarded silently. A
caller that never wants them filters on the warnings each configuration carries.

**FRL rate tiebreaker.** When two configs are otherwise equal, the one using the lower FRL
rate is ranked first. A lower FRL rate achieves the same result at reduced link complexity
and power; there is no reason to prefer a higher tier when a lower one suffices.

**ReasoningTrace.** After sorting, the negotiator has the ranker `explain` each
configuration. `DefaultRanker` appends a `PreferenceApplied` step for each criterion that
applies to that one, a `Preference`, whose `Display` is its text (`"DSC penalized"`,
`"native resolution preferred"`, `"at least the preferred refresh rate"`, `"progressive mode
preferred"`); a native one also says which size counts as native and why, and one moved back
for being taller says the same. A ranker of the caller's own records `Preference::Custom`,
whose name deserializes as `"unknown"`. These
are per-config facts, not relative comparisons — they give a diagnostic tool enough context
to explain why a config has the characteristics it does without requiring knowledge of the
full ranked list.

## Resolver

A `ConfigResolver` works out what is not enumerated, for each accepted candidate, from the
inputs and the declarations that permit it. It records warnings and, for a value that had a
choice, a `Derived` step saying why it is that one. `DefaultResolver`:

| Value | Rule | Settings in `RuleOptions` |
|-------|------|---------------------------|
| Range | the one asked for; else the format's default (`format_default_range`) | `rgb_range`, `dvi_ce_range`, `ycbcr_range` |
| Pixel repetition | the one asked for; else the fewest the mode's VIC allows, or what widening the mode added where that is more | `repetition_vic35` |
| Picture aspect | the one asked for; else what the permitting declarations state, one of them by the setting where they state several | `aspect_choice` |
| Transfer function | SDR; an HDR one that is asked for where the sink is an HDMI one and its HDR block, its Colorimetry block, the static metadata type and the depth satisfy the settings | `hdr_eotf_gate`, `hdr_bt2020`, `hdr_metadata_type1`, `hdr_at_8_bits` |
| Colorimetry | standard; the one asked for, BT.2020 only where permitted; BT.2020 for a kept HDR transfer function, by the setting | `bt2020_gate`, `hdr_colorimetry` |
| VRR | whether the configuration could run with a variable refresh rate, and in which range; enabled where asked for ([below](#variable-refresh-rate)) | the `vrr_*` settings |
| ALLM | off; on where an HDMI sink declares it and it is asked for, or follows VRR by the setting | `allm_follows_vrr` |

The drivers behind each value of a setting are documented on it.

A requested transfer function, BT.2020 or ALLM that the sink does not permit is not sent:
the configuration has SDR, standard colorimetry or no ALLM, with `HdrNotPermitted` (which
names each condition that failed, as `HdrMissing`), `ColorimetryRefused` or
`AllmNotDeclared`. None of these rejects a candidate.

The transfer function and the colorimetry are two requests: where the transfer function is
refused, a BT.2020 that is permitted stays, and the configuration is SDR in BT.2020. A caller
that wants both or neither reads `HdrNotPermitted` and asks again without the colorimetry, or
leaves the colorimetry standard and sets `HdrColorimetry::Bt2020`, which follows a kept
transfer function only.

Another requested value the sink or the mode does not provide for is kept and warned about
(`RangeNotSignallable`, `AspectNotListed`, `RepetitionNotAllowed`, `ColorimetryUndeclared`,
`ColorimetryNotOfFormat`, `ColorimetryNotSignallable`), with one exception: one request
stands for every mode of a negotiation, so a repetition the mode's VIC does not allow is not
applied there, and the configuration is warned about.

### Variable refresh rate

`resolved.vrr` is worked out for every configuration, asked for or not, so that a compositor
can offer it: `Permitted(range)`, or `Enabled(range)` where `SignalRequest::vrr` asks, or
`No`. It rejects no candidate. Where it is asked for and not possible, the configuration
carries `Warning::VrrNotPossible`. A `Derived::Vrr` step says why, where VRR is asked for or
the sink's HDMI Forum block states a minimum above 0. The range is read from that block only.

A source whose `vrr` is `Support::Unknown` is taken to have VRR: a configuration can be
`Permitted` with no warning, and only an `Enabled` one carries `Warning::SourceUnknown`. A
caller that offers VRR for a `Permitted` configuration has to know that its source has it.

The conditions, in order; the first that fails is the `VrrObstacle`. Rates are the mode's in
whole hertz, except where "exact" is said. The sink's **maximum** is the block's if 100 Hz or
more; else, under `VrrNoMaximum::RangeLimits`, that of its range limits, if they state one
and their minimum is not above it; else there is none.

| Fails where | `VrrObstacle` | Setting |
|-------------|---------------|---------|
| the sink is a DVI one | `Dvi` | |
| the source's `vrr` is `Support::No` (`Unknown` passes) | `Source` | |
| the block states no minimum, or 0 | `NoRange` | |
| a value is out of the usual range: a minimum above 48, or a maximum of 1 to 99 | `RangeValues` | `vrr_range_values` |
| the link is TMDS | `TmdsLink` | `vrr_on_tmds` |
| the mode is interlaced | `Interlaced` | `vrr_interlaced` |
| the mode has fewer than 720 active lines, under `Refused` | `FewLines` | `vrr_below_720_lines` |
| the mode states no refresh rate | `NoRate` | |
| the exact rate is below 50 Hz | `LowRate` | `vrr_below_50_hz` |
| the rate is below the minimum, or is the minimum under `Refused` | `AtMinimum` | `vrr_at_minimum` |
| the rate is above the maximum, under `Refused` | `AboveMaximum` | `vrr_above_maximum` |
| the range is too narrow: the maximum (else the rate) is not more than 10 Hz above the minimum | `Narrow` | `vrr_margin` |

The range's maximum is the mode's rate. Its minimum is the block's, raised to the lowest rate
the source reaches for the mode (the exact rate × the frame's lines / `max_v_total`, rounded
up), and at most the maximum. `vrr_minimum` changes it.

These settings give a driver's behaviour; "—" is where none is recorded for the driver, and
the default stands:

| Setting | Default | amdgpu | NVIDIA | Amlogic |
|---------|---------|--------|--------|---------|
| `vrr_range_values` | `AsStated` | `UsualOnly` | `AsStated` | `UsualAndStated` |
| `vrr_on_tmds` | `Permitted` | `FrlOnly` | `Permitted` | `Permitted` |
| `vrr_interlaced` | `Refused` | `Refused` | `Refused` | `Permitted` |
| `vrr_below_720_lines` | `Permitted` | `Permitted` | `Refused` | `Permitted` |
| `vrr_below_50_hz` | `Permitted` | `Permitted` | `Refused` | `Permitted` |
| `vrr_at_minimum` | `Permitted` | `Permitted` | `Refused` | `Permitted` |
| `vrr_above_maximum` | `Permitted` | `Refused` | `Permitted` | `Permitted` |
| `vrr_margin` | `Over10Hz` | `Over10Hz` | `Rate110Percent` | `None` |
| `vrr_no_maximum` | `ModeRate` | `RangeLimits` | `ModeRate` | `ModeRate` |
| `vrr_minimum` | `Declared` | `HalvedAtDouble` | `Declared` | `DividedByRatio` |
| `allm_follows_vrr` | `No` | `Enabled` | `Enabled`, as a mode its caller sets | — |

Amlogic has two paths, the packet's and the encoder's (`CoreELEC/common_drivers`
`44c281f03228`, `drivers/media/vout/hdmitx21/hdmi_tx_vrr.c:1523`–`:1630`, `:1647`–`:1675`),
and its column is what both do. Neither makes a frame shorter than the mode's, so its range
goes up to the mode's rate. They differ on `vrr_range_values`, where the column is the
encoder's: the packet's tests neither value. `vrr_no_maximum` is from where it lists a mode's
rates (`:1274`–`:1279`), since the encoder path refuses a range without a maximum.

amdgpu's `max_v_total` comes from its hardware. NVIDIA also refuses HDMI VRR for HDMI 3D
modes, since its hardware has one packet for both: a caller with such hardware asks for no VRR
there.

## NegotiatedConfig and ReasoningTrace

`NegotiatedConfig` is a pure data struct — it holds resolved values. Helpers that compute
derived results (compatibility checks, ranking utilities, mode filters) are free functions in
separate modules, not methods on the struct. This keeps the output type stable even as
higher-level policy evolves.

`NegotiatedConfig` is generic over the warning and violation types, defaulting to those of
the default engine:

```text
pub struct NegotiatedConfig<W = Warning, V = TaggedViolation<Violation>> {
    pub resolved: ResolvedDisplayConfig,
    pub sources: PermittingSources,
    pub warnings: Warnings<W>,
    pub trace: ReasoningTrace<V>,
}

/// Bound required on all warning and violation types; every `Display + Debug` type has it.
pub trait Diagnostic: fmt::Display + fmt::Debug {}

#[derive(Debug, thiserror::Error)]
pub enum Warning {
    // the payloads' `#[error(...)]` texts are left out
    FrlCapacityMarginal { rate, deciding, shortfall },
    AudioExceedsLink { rate, fits },
    AudioReduced { load, unmet },
    AudioNotDeclared { why },
    FrlCapacityUnverified { rate, reason },
    SourceUnknown { limits: UnknownLimits },
    // ...
}

pub enum DecisionStep<V = TaggedViolation<Violation>> {
    Grouped { rule: MatchKind, order: OrderKind, declarations: usize },
    DeclarationLeftOut { source: Option<ModeSource>, violations: Option<Violations<V>> },
    Derived(Derived),
    PreferenceApplied { preference: Preference },
}

pub struct ReasoningTrace<V = TaggedViolation<Violation>> { /* private */ }
```

The type is the same in every build. Its three lists have private storage, with `iter`,
`len`, `is_empty`, `push` and `dropped`. With alloc they hold everything. Without, each is an
array and counts what does not fit:

| List | Entries stored without alloc |
|---|---|
| `sources` | `MAX_PERMITTING_SOURCES` (8), the first in the sink's list order |
| `warnings` | `MAX_WARNINGS` (8); `Warnings::facts` covers the dropped ones too |
| `trace` | `MAX_TRACE_STEPS` (20): what one configuration can have where no declaration is left out |

An overflow never changes the order, since ranking reads the facts and no list. Without alloc
a configuration with the built-in types is about 1.2 KiB on a 32-bit target.

A trace holds `Grouped`, then a step for each declaration left out, then the derived values,
then the ranker's preferences. Without alloc a mode with many declarations left out can
therefore push the derived values and the preferences out of the trace; `dropped` counts them.

The default pipeline records `Grouped`, `DeclarationLeftOut` and `Derived`, and
`DefaultRanker` adds `PreferenceApplied`.
`sources` names the declarations the engine accepts on their own, and each of the others
has a `DeclarationLeftOut` with the violations it met. Rejected candidates are not in a
trace: `negotiate_with_log` returns them, with their violations and the sources of the
mode's declarations.

`ConstraintEngine` and `ConfigResolver` each declare an associated `Warning` type, a
`ConfigWarning`, and `ConstraintRule` takes one as a parameter, so a custom component can emit
its own warning variants without wrapping or losing type information. The default
implementations use the built-in `Warning`. The negotiator adds warnings of its own, so an
engine's warning type is `From<Warning>`, and `DefaultResolver` works for any such.

**What ranking reads of a warning.** `ConfigWarning::facts` gives a warning's `RankFacts`, a
bit set: a marginal or unverified FRL capacity, audio that exceeds the link, an estimated
timing, and one bit for each request that is not met (colorimetry, HDR, ALLM, VRR, audio). A
ranker reads these and no warning, so it is not generic over the warning type. The method has
no default: a type that wraps `Warning` forwards it. The top eight bits
(`RankFacts::CUSTOM`) are for a custom warning type and a ranker that reads them; no built-in
part sets or reads them.

Warnings are attached to accepted configurations — they do not prevent a mode from being
offered, but give the caller enough information to surface concerns to the user or log them.
Diagnostics are first-class and machine-readable. A compositor can ignore both; a driver or
diagnostic tool needs them.

## Summary

`negotiate` returns `Negotiation { configs, summary }`, and `negotiate_with_log` that with the
rejected candidates. `Summary` is there with an empty list too, which is when a caller most
needs to know why:

```text
pub struct Summary<V = TaggedViolation<Violation>> {
    pub accepted: usize,            // candidates, several of which can give one configuration
    pub rejected: usize,
    pub preferred: PreferredMode<V>,
}

pub enum PreferredMode<V> {
    NotDeclared,                    // the sink states no preferred mode
    Accepted,                       // a candidate of it is accepted
    Rejected { violation: V },      // every candidate of it is rejected
    NotOffered,                     // the enumerator offered no candidate of it
}
```

A candidate is one of the preferred mode where its mode is one mode with it under the
enumerator's grouping rule, the preferred mode taken as it would be driven.

The violation is the first one of the least demanding rejected candidate: among those whose
encoding and depth the built-in checks say the sink takes for the mode (among all, if there
are none), the one with the fewest bits per pixel, uncompressed; then RGB, YCbCr 4:4:4, 4:2:2,
4:2:0; then the lower depth; the higher FRL rate, TMDS last; uncompressed. Of several such,
the first enumerated. No ranker takes part, so a custom ranker or another order of
enumeration names the same violation, but for that last tie.

## Error Handling

Negotiation has no fatal error: a candidate is accepted or rejected, and the one call-level
failure is `SlotsTooSmall`, where the caller lends fewer slots than the sink's list needs.

`Violation`, why a candidate is rejected, is a `thiserror` enum. The default engine tags it
with its rule's name (`TaggedViolation<Violation>`), and what an engine rejects with is an
associated type of `ConstraintEngine`:

```text
pub trait ConstraintEngine {
    type Warning: ConfigWarning;
    type Violation: Diagnostic;
    // ...
}
```

A custom `ConstraintEngine` implementation can define its own `Violation` type — adding
platform-specific rejection reasons — without wrapping the built-in enum or losing
structured information. The built-in `Violation` type remains the default.

Real hardware often declares inconsistent or conflicting capabilities. Where possible,
concordance produces the best available output and surfaces the inconsistency as a warning
rather than refusing to negotiate. Callers decide how strict to be.

`thiserror` is a build-time dependency only; it generates no runtime overhead.

## Consumer Perspectives

| Consumer             | What they want                                        |
|----------------------|-------------------------------------------------------|
| Compositor           | First entry of `negotiate`'s `configs`; sane defaults |
| Driver / KMS bridge  | Full ranked list with reasoning trace; deterministic  |
| Firmware / embedded  | `is_config_viable`, `rank_into`, `best_after`; no allocation |
| Test / validation    | Full enumeration including edge cases                 |
| End-user config tool | Named policy presets                                  |

## Cable Consideration

HDMI link capability is determined by:

```text
Source + Sink + Cable → Link Training → Actual Limits
```

Concordance takes an explicit `CableCapabilities` input and treats the cable as a first-class
constraint alongside source and sink. A cable that cannot carry FRL, or whose TMDS clock
ceiling is below the required pixel rate, produces a `Violation` like any other constraint
failure.

Link training (in the SCDC/link training layer above) determines the real-world ceiling.
A `NegotiatedConfig` may still need to be revised downward after training, but the cable's
declared capabilities are enforced at negotiation time, not deferred.

Callers without cable information may pass `CableCapabilities::unconstrained()` to recover
the previous optimistic behavior.

## Design Principles

- **A ranked order, not a verdict** — there is no single right answer. The library
  enumerates all valid configurations in a defined, documented priority order and lets the
  caller pick. `negotiate_with_log` returns every rejected candidate with its violations. The
  enumerator does not offer rates above the lowest known ceiling, compression that either end
  lacks, or colour formats and depths the sink does not take, so the log holds none of them.
- **No black box** — every output entry carries enough context for a driver or diagnostic
  tool to explain the choice.
- **Configurable behavior** — ranking priorities are governed by a `NegotiationPolicy` the
  caller supplies; named presets are provided for common cases. Constraint checking is tuned
  by `RuleOptions` and the source's `QuirkFlags`. No behavioral choices are buried in the
  implementation.
- **Extensible without forking** — the four pipeline components (`ConstraintEngine`,
  `CandidateEnumerator`, `ConfigResolver`, `ConfigRanker`) are traits with default
  implementations. Any component can be replaced or wrapped via `NegotiatorBuilder` to
  accommodate platform-specific rules, restricted enumeration, or custom ranking, without
  touching the crate source. Warning and violation types are associated types on these
  traits, so custom components can emit their own diagnostic variants with full type
  fidelity.
- **`NegotiatedConfig` is a data struct, not a decision layer** — it holds resolved values.
  Derived operations live as free functions in separate modules, not as methods on the struct.
- **Tiered resource model** — three audiences are explicitly supported, each with its own
  build profile:
  - `no_std`, no alloc — grouping into the caller's slots, enumeration, `is_config_viable`,
    and `NegotiatorBuilder`'s `check`, `resolve`, `rank_into` and `best_after` borrow all
    inputs and use no heap. A configuration holds its lists in arrays. Targets firmware and
    embedded consumers.
  - `no_std + alloc` — adds the calls that return a list, `negotiate` and
    `negotiate_with_log`, `SinkCapabilities::from_display` and the owned form of a sink;
    negotiation still borrows its inputs.
  - `std` — full feature set; additive on top of `alloc`.
  Borrowing is the default throughout the API. Owned types appear only where the output
  genuinely needs to outlive its inputs.
- **Stable output types** — `NegotiatedConfig` and the three input structs are
  `#[non_exhaustive]` and versioned. Consumers are insulated from internal changes.
- **Variants that can grow, and closed ones.** `DecisionStep::Grouped` and
  `DecisionStep::DeclarationLeftOut` are `#[non_exhaustive]`: only the builder makes them,
  and one may gain a field. `DecisionStep::PreferenceApplied` is not, since a custom ranker
  records it. Nor are the variants of `Derived`, which a custom resolver records, or of
  `Warning`, `Violation`, `FrlShortfall` and `UnmodelledAudio`: an outside `ConstraintRule`
  reports the built-in violations and warnings, their payloads included.
- **No unsafe code** — `#![forbid(unsafe_code)]` is a hard constraint, not a guideline.
- **Serde on the data types** — behind a `serde` feature flag, the data that owns its values
  (capabilities, settings, policy and results) derives `Serialize` and `Deserialize`. A
  value that only borrows is not deserialized, and the components are not serialized. What a
  caller saves and gives back (capabilities, settings, policy, request and `Cursor`) refuses
  a field name it does not have, so that a mistyped or outdated setting is not taken for its
  default; display-types' own values are read as it reads them. The lists of a configuration
  (`Warnings`, `ReasoningTrace`, `PermittingSources`) and `Violations` are written as their
  entries with the number dropped, and `Warnings` with its facts, in the same shape in every
  build. A `TaggedViolation` reads the name of a built-in rule back, and any other rule name
  as `"unknown"`. Enables diagnostic tooling, config persistence, and test fixtures without
  making serde a required dependency.
- **Attested releases.** From 0.2.0, every release is published through a GitHub Actions
  workflow, with crates.io trusted publishing, that signs the `.crate` package with
  [SLSA Build Level 2](https://slsa.dev) provenance. Verify with
  `gh attestation verify <file> --repo ashlar-display/concordance` (0.2.0, from before the
  move to the `ashlar-display` organization: see "Verifying releases" in the README).
  0.1.0 carries no provenance.
