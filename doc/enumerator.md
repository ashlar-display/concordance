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

    /// `alloc` only: the rule and order the enumerator groups declarations by, for the
    /// trace. `None`, the default, for one that does not group.
    fn grouping(&self) -> Option<(MatchKind, OrderKind)> { None }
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
that encoding (`sink.color_capabilities.for_format(enc).depths()`), except for YCbCr 4:2:2,
which gets 8, 10 and 12 wherever the sink takes it: how deep it takes it is the engine's to
say (`BitDepthCheck`). This is stored as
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

## Declarations and duplicates

A sink often declares one timing several times: an established timing, a standard timing,
a detailed timing and a Short Video Descriptor can all describe the same mode, and each is
its own entry in `SinkCapabilities::supported_modes`, with its own `ModeSource`.

Two steps reduce them, and they do different things:

- `SupportedModes::from_vec` removes entries that are equal in every field, keeping the
  order of the first occurrences. Declarations from different sources are not equal, so
  they all survive. `sink_capabilities_from_display` reports what was removed as
  `SinkBuildWarning::DuplicateModes`.
- `DefaultEnumerator` groups the remaining entries that its rule calls one mode, and
  yields one candidate per group (see above). Nothing is removed: the candidate carries
  every declaration.

`SliceEnumerator` does not group.

## What is out of scope

- **Ranking** — no preference or ordering beyond the iteration order defined above.
- **Preferred-mode pinning** — the preferred mode (`VideoMode::preferred`) is not treated
  specially; the ranker assigns higher weight to it.
- **Which VICs take YCbCr 4:2:0** — the sink lists them in `ycbcr420_only_vics` and
  `ycbcr420_capable_vics`. The enumerator does not consult either; the color encoding check
  does.
