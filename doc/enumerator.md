# Enumerator Design

The enumerator generates every `CandidateConfig` that is worth evaluating — the full
Cartesian product of modes, color encodings, bit depths, FRL tiers, and DSC state — and
hands them to the constraint engine one at a time. It is the source of candidates; it is
not a filter.

## Role in the pipeline

```
SinkCapabilities
SourceCapabilities   ──►  CandidateEnumerator  ──►  (mode, encoding, depth, frl, dsc)
CableCapabilities                                            │
                                                            ▼
                                                   ConstraintEngine
                                                            │
                                                            ▼
                                                       ConfigRanker
```

The enumerator is called once per negotiation run and returns a lazy iterator. It does
not own results, allocate per-candidate, or inspect violations — those are strictly the
engine's concern.

## The trait

```rust
pub trait CandidateEnumerator {
    type Iter<'a>: Iterator<Item = CandidateConfig<'a>>
    where
        Self: 'a;

    fn enumerate<'a>(
        &'a self,
        sink:   &'a SinkCapabilities,
        source: &'a SourceCapabilities,
        cable:  &'a CableCapabilities,
    ) -> Self::Iter<'a>;
}
```

`Iter` is a generic associated type (GAT), so each implementor can return its own
concrete iterator without boxing. Both built-in enumerators return `EnumeratorIter<'a>`.

The trait is the plug-in point for `NegotiatorBuilder`:

```rust
NegotiatorBuilder::default()                    // En = DefaultEnumerator
    .with_enumerator(SliceEnumerator::new(&modes)) // En = SliceEnumerator<'_>
```

`NegotiatorBuilder` is generic over `En: CandidateEnumerator`; the enumerator slot is
statically dispatched — no `dyn`, no allocation.

`enumerate` is called once per `NegotiatorBuilder::negotiate` call. The returned
iterator is driven to exhaustion by the pipeline; the enumerator itself is not mutated.

## The two concrete types

### `SliceEnumerator<'modes>`

Available in all feature tiers (bare `no_std`, `alloc`, `std`).

The caller provides the mode list as a borrowed slice:

```rust
let enumerator = SliceEnumerator::new(&sink.supported_modes);
```

This is the right choice for embedded targets and for tests that want a controlled mode set.

### `DefaultEnumerator`

Available in `alloc` and `std` tiers only (because `SinkCapabilities::supported_modes`
requires `Vec`).

It borrows `sink.supported_modes` inside `enumerate()`. That list holds one entry per
declaration, so one timing can be in it several times (a detailed timing descriptor, a Short
Video Descriptor, the YCbCr 4:2:0 Video Data Block). The enumerator groups them and yields
each mode once:

- a match rule (`ModeMatch`, by default `ExactTiming`) decides which entries are one mode;
- an order (`ModeOrder`, by default `DetailOrder`) picks the entry that is driven;
- the candidate carries every entry of its group in `CandidateConfig::declarations`.

```rust
let enumerator = DefaultEnumerator::default(); // what NegotiatorBuilder::default() uses
let ungrouped = DefaultEnumerator::new(|_: &VideoMode, _: &VideoMode| Some(()), DetailOrder);
```

Both types return the same `EnumeratorIter<'a>`. `SliceEnumerator` does not group: each
entry of its slice is a mode of its own.

## Candidate dimensions

The Cartesian product spans five dimensions, in this order (outermost first):

| # | Dimension      | Values                                              |
|---|----------------|-----------------------------------------------------|
| 1 | `mode`         | `SliceEnumerator`: every entry of its slice; `DefaultEnumerator`: each group |
| 2 | `color_encoding` | subset of `[Rgb444, YCbCr444, YCbCr422, YCbCr420]` |
| 3 | `bit_depth`    | subset of `[Depth8, Depth10, Depth12, Depth16]`     |
| 4 | `frl_rate`     | subset of the seven `HdmiForumFrl` tiers            |
| 5 | `dsc_enabled`  | `[false]` or `[false, true]`                        |

The total candidate count is `|modes| × |encodings| × |depths| × |frl_rates| × |dsc|`.
For a typical sink (40 modes, 2 encodings, 2 depths, 4 FRL tiers, no DSC) this is
around 640 candidates — well within the constraint engine's per-candidate cost.

## Pre-filtering at construction time

The enumerator computes its dimension arrays once when `enumerate()` is called, not
per-candidate. Three axes are pre-filtered against the capability triple:

**Color encodings** — include only those where the sink declares at least one depth in
the candidate set `[Depth8, Depth10, Depth12, Depth16]`:

```rust
ALL_DEPTHS.iter().any(|&d| sink.color_capabilities.for_format(enc).supports(d))
```

This is stricter than a plain `is_nonempty()` check: an encoding that only declares
`Depth6` or `Depth14` (outside the candidate set) is excluded rather than included
with an empty depth array.

**Bit depths** — for each color encoding, include only the depths the sink declares for
that encoding (`sink.color_capabilities.for_format(enc).depths()`). This is stored as
a per-encoding array in the iterator; the depth bound changes when the encoding index
advances.

**FRL rates** — include only tiers ≤ `min(source_ceil, sink_ceil, cable_ceil)`, plus
`NotSupported` (TMDS) always. This avoids generating large numbers of candidates that
`FrlCeilingCheck` would immediately reject. The array is stored **highest tier first**
so that the ranker encounters the best bandwidth candidates before lower ones.

**DSC** — include `true` only when both source and sink support DSC (`dsc_1p2`). When
DSC is unavailable, the `dsc_enabled = false` dimension collapses to a single element.

If `enc_len == 0` after filtering (the sink declares no usable color capabilities),
`enumerate()` constructs the iterator with `mode_idx = modes.len()`, making it
immediately exhausted. No special-casing is needed in `next()`.

This pre-filtering is a performance optimisation, not a policy decision. The constraint
engine remains authoritative: every candidate the enumerator emits is subject to the full
check list. Pre-filtering cannot cause a viable candidate to be silently skipped.

## Iterator: `EnumeratorIter<'a>`

A lazy struct that advances through the Cartesian product without any heap allocation.
All dimension arrays are fixed-size and stored inline.

```rust
pub struct EnumeratorIter<'a> {
    modes:     &'a [VideoMode],
    encodings: [ColorFormat; 4],        enc_len:  usize,
    depths:    [[ColorBitDepth; 4]; 4], dep_lens: [usize; 4],
    frl_rates: [HdmiForumFrl; 7],       frl_len:  usize,
    dsc:       [bool; 2],               dsc_len:  usize,

    // current position (odometer, rightmost index is innermost)
    mode_idx: usize,
    enc_idx:  usize,
    dep_idx:  usize,
    frl_idx:  usize,
    dsc_idx:  usize,
}
```

`Iterator::next()` advances the innermost index first, carrying into the next index when
it wraps, exactly like an odometer. When `mode_idx == modes.len()` the iterator is
exhausted. This sentinel is also set at construction time when any outer dimension is
empty (see pre-filtering), so `next()` requires no additional empty-dimension checks.

The depth bound for the current position is `dep_lens[enc_idx]`; when `enc_idx` advances,
`dep_idx` resets to 0 and the new bound applies automatically. This means only valid
`(encoding, depth)` pairs are ever emitted.

The candidate borrows `&self.modes[mode_idx]` directly — no copy until acceptance in
`NegotiatedConfig`.

## Iteration order

Candidates are produced in the following order (first dimension changes slowest):

```
mode[0] × encoding[0] × depth[0] × frl[0] × dsc[0]   ← frl[0] = highest qualifying tier
mode[0] × encoding[0] × depth[0] × frl[0] × dsc[1]
mode[0] × encoding[0] × depth[0] × frl[1] × dsc[0]
…
mode[0] × encoding[0] × depth[1] × …
…
mode[1] × …
```

All candidates for a given mode are emitted consecutively (cache-friendly, easy to
trace). Within each `(mode, encoding, depth)` group, higher FRL tiers appear before
lower ones, so the ranker sees the best-bandwidth candidates first.

## Mode list deduplication

The enumerator does not deduplicate its input. The invariant is enforced by the
`SupportedModes` newtype:

```rust
/// A sorted, deduplicated list of video modes.
///
/// Constructed via `SupportedModes::from_vec`, which sorts the input and removes
/// duplicates. Available in `alloc` and `std` tiers only.
pub struct SupportedModes(Vec<VideoMode>);
```

`SinkCapabilities::supported_modes` is of type `SupportedModes`, so any code that
holds a `SinkCapabilities` is guaranteed a normalised list without having to defend
against duplicates itself.

Duplicate `VideoMode` entries are a real occurrence: piaf can emit the same timing from
multiple sources in a single EDID — an established timing, a standard timing, and a CEA
Video Data Block VIC can all resolve to the same `(width, height, refresh_rate)` tuple.
When `sink_capabilities_from_display` encounters duplicates it records them in a
`SinkBuildWarning`:

```rust
#[non_exhaustive]
pub enum SinkBuildWarning {
    /// One or more video modes appeared more than once in the EDID and were removed.
    DuplicateModes(Vec<VideoMode>),
    // …future variants
}
```

`sink_capabilities_from_display` returns `(SinkCapabilities, Vec<SinkBuildWarning>)`
so that all construction-time diagnostics share a single channel as new variants are
added. Callers that do not need the warnings can ignore the second element with
`let (sink, _) = sink_capabilities_from_display(caps);`.

A custom enumerator that constructs its own mode list is responsible for the same
invariant and should use `SupportedModes::from_vec` directly.

## What is out of scope

- **Ranking** — no preference or ordering beyond the iteration order defined above.
- **Preferred-mode pinning** — the preferred mode (`VideoMode::preferred`) is not treated
  specially; the ranker assigns higher weight to it.
- **Y420 per-mode VIC filtering** — the CEA-861 `y420_capability_map` declares which
  specific VICs support YCbCr 4:2:0. The enumerator does not consult it; `ColorEncodingCheck`
  is the appropriate place for that check once per-mode metadata is plumbed through.
