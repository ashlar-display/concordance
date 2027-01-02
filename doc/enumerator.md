# Enumerator Design

The enumerator generates every `CandidateConfig` that is worth evaluating — the full
Cartesian product of modes, color encodings, bit depths, FRL tiers, and DSC state — and
hands them to the constraint engine one at a time. It is the source of candidates; it is
not a filter.

## Role in the pipeline

```
SinkCapabilities
SourceCapabilities   ──►  CandidateEnumerator  ──►  (mode, encoding, depth, link)
CableCapabilities                                            │
                                                            ▼
                                                   ConstraintEngine
                                                            │
                                                            ▼
                                                    ConfigResolver
                                                            │
                                                            ▼
                                                       ConfigRanker
```

The enumerator returns a lazy iterator. A call without storage for a list asks for it again to
walk the candidates a second time. It does not own results, allocate per-candidate, or inspect
violations — those are strictly the engine's concern.

## The trait

```text
pub trait CandidateEnumerator {
    type Iter<'a>: Iterator<Item = CandidateConfig<'a>> + Clone
    where
        Self: 'a;

    /// Says which entries of `modes` are one mode, in `slots`, one for each entry. The
    /// default leaves every entry by itself.
    fn group(&self, modes: SinkModes<'_>, slots: &mut [ModeSlot]) -> Result<(), SlotsTooSmall>;

    /// The rule and order, for the trace. `None`, the default, for one that does not group.
    fn grouping(&self) -> Option<(MatchKind, OrderKind)>;

    /// Whether two modes are one: the grouping rule. `SameTiming` by default.
    fn one_mode(&self, a: &VideoMode, b: &VideoMode) -> bool;

    /// The candidates, over the slots `group` filled for `inputs.sink.modes`.
    fn enumerate<'a>(&'a self, inputs: Inputs<'a>, slots: &'a [ModeSlot]) -> Self::Iter<'a>;
}
```

`Iter` is a generic associated type (GAT), so each implementor can return its own
concrete iterator without boxing. Both built-in enumerators return `EnumeratorIter<'a>`.

The trait is the plug-in point for `NegotiatorBuilder`:

```text
NegotiatorBuilder::default()                    // En = DefaultEnumerator
    .with_enumerator(SliceEnumerator::new(&modes)) // En = SliceEnumerator<'_>
```

`NegotiatorBuilder` is generic over `En: CandidateEnumerator`; the enumerator slot is
statically dispatched — no `dyn`, no allocation.

`negotiate` allocates a slot for each mode, calls `group` and `enumerate` once, and drives
the iterator to exhaustion. A caller without an allocator does the same with slots of its
own: fewer slots than modes is `SlotsTooSmall`, and nothing is written. Slots of another list,
or never filled, give wrong or no groups and never a panic.

An enumerator need not set `CandidateConfig::declarations`: `negotiate`, `check`, `resolve`
and `is_config_viable` set them from the sink's list and `one_mode`, so an enumerator of
one's own need not group at all. Its modes must be listed, or the source must accept
unlisted ones.

## The two concrete types

Both are available in every build (bare `no_std`, `alloc`, `std`).

### `SliceEnumerator<'modes>`

The caller provides the mode list as a borrowed slice:

```text
let enumerator = SliceEnumerator::new(&modes);
```

This is for a caller's own list and for tests that want a controlled mode set. It does not
group: each entry of its slice is a mode of its own.

### `DefaultEnumerator`

It offers the modes of `sink.modes`. That list holds one entry per declaration, so one timing
can be in it several times (a detailed timing descriptor, a Short Video Descriptor, the YCbCr
4:2:0 Video Data Block). The enumerator groups them into the slots and yields each mode once:

- a match rule (`ModeMatch`, by default `SameTiming`) decides which entries are one mode;
- an order (`ModeOrder`, by default `DetailOrder`) picks the entry that is driven, and for a
  source without stereo it is an entry that is not stereo, where the group has one.

`SameTiming` is display-types' `ExactTiming` with four differences: a pixel clock of 0 states
none; both modes are compared in the form the link carries, so 480i listed 720 wide and 1440
wide is one mode; the stated refresh rate is not compared between two timings whose pixel
clock and blanking are stated and agree; and a stereo timing and one that is not are two
modes.

```text
let enumerator = DefaultEnumerator::default(); // what NegotiatorBuilder::default() uses
let ungrouped = DefaultEnumerator::new(|_: &VideoMode, _: &VideoMode| Some(()), DetailOrder);
```

A list longer than `GroupSlot::MAX_CAPACITY` has each entry past it as a mode of its own.

## Candidate dimensions

The Cartesian product spans four dimensions, in this order (outermost first):

| # | Dimension      | Values                                              |
|---|----------------|-----------------------------------------------------|
| 1 | `mode`         | `SliceEnumerator`: every entry of its slice; `DefaultEnumerator`: each group |
| 2 | `color_encoding` | subset of `[Rgb444, YCbCr444, YCbCr422, YCbCr420]` |
| 3 | `bit_depth`    | subset of `[Depth8, Depth10, Depth12, Depth16]`     |
| 4 | `link`         | FRL at a subset of the six `FrlRate`s, each uncompressed and, with DSC, compressed; then TMDS |

The total candidate count is `|modes| × |encodings| × |depths| × |links|`.
For a typical sink (40 modes, 2 encodings, 2 depths, 3 FRL rates and TMDS, no DSC) this is
around 640 candidates — well within the constraint engine's per-candidate cost.

## Pre-filtering at construction time

The enumerator computes its dimension arrays once when `enumerate()` is called, not
per-candidate. Three axes are pre-filtered against the inputs:

**Color encodings** — include only those where the sink declares at least one depth in
the candidate set `[Depth8, Depth10, Depth12, Depth16]`, the 8 bits of a marked 4:2:0
included:

```text
ALL_DEPTHS.iter().any(|&d| sink.color_capabilities.for_format(enc).supports(d))
```

This is stricter than a plain `is_nonempty()` check: an encoding that only declares
`Depth6` or `Depth14` (outside the candidate set) is excluded rather than included
with an empty depth array.

**Bit depths** — for each color encoding, include only the depths the sink declares for
that encoding (`sink.color_capabilities.for_format(enc).depths()`), except for YCbCr 4:2:2,
which gets 8, 10 and 12 wherever the sink takes it: how deep it takes it is the engine's to
say (`BitDepthCheck`). YCbCr 4:2:0 gets 8 besides, where the sink marks a mode as taking it
(see below). This is stored as
a per-encoding array in the iterator; the depth bound changes when the encoding index
advances.

**FRL rates** — include only rates ≤ `min(source_ceil, sink_ceil, cable_ceil)`, an unknown
source rate bounding nothing, **highest first**, so that the ranker encounters the best
bandwidth candidates before lower ones. This avoids generating large numbers of candidates
that `FrlCeilingCheck` would immediately reject. TMDS follows them, once and always: a
[`LinkMode`] on TMDS has no compression.

**DSC** — each rate is followed by the same rate compressed only when both source and sink
support DSC (`dsc_1p2`), or the source's DSC is unknown.

If `enc_len == 0` after filtering (the sink declares no usable color capabilities),
`enumerate()` constructs the iterator with `mode_idx` at the number of modes, making it
immediately exhausted. No special-casing is needed in `next()`.

This pre-filtering is a performance optimisation, not a policy decision. The constraint
engine remains authoritative: every candidate the enumerator emits is subject to the full
check list. Pre-filtering cannot cause a viable candidate to be silently skipped.

## Iterator: `EnumeratorIter<'a>`

A lazy struct that advances through the Cartesian product without any heap allocation.
All dimension arrays are fixed-size and stored inline.

```text
pub struct EnumeratorIter<'a> {
    modes:      /* a slice, or the groups read from the slots */,
    mode_count: usize,
    current:    Option<&'a VideoMode>,
    encodings: [ColorFormat; 4],        enc_len:  usize,
    depths:    [[ColorBitDepth; 4]; 4], dep_lens: [usize; 4],
    links:     [LinkMode; 13],          link_len: usize,

    // current position (odometer, rightmost index is innermost)
    mode_idx: usize,
    enc_idx:  usize,
    dep_idx:  usize,
    link_idx: usize,
}
```

`Iterator::next()` advances the innermost index first, carrying into the next index when
it wraps, exactly like an odometer. When `mode_idx == mode_count` the iterator is
exhausted. This sentinel is also set at construction time when any outer dimension is
empty (see pre-filtering), so `next()` requires no additional empty-dimension checks.

The depth bound for the current position is `dep_lens[enc_idx]`; when `enc_idx` advances,
`dep_idx` resets to 0 and the new bound applies automatically. This means only valid
`(encoding, depth)` pairs are ever emitted.

The candidate borrows the mode from the sink's list or the caller's slice — no copy until
acceptance in `NegotiatedConfig`.

## Iteration order

Candidates are produced in the following order (first dimension changes slowest):

```
mode[0] × encoding[0] × depth[0] × link[0]   ← the highest qualifying FRL rate
mode[0] × encoding[0] × depth[0] × link[1]   ← the same compressed, or the next rate
…
mode[0] × encoding[0] × depth[0] × link[n]   ← TMDS
…
mode[0] × encoding[0] × depth[1] × …
…
mode[1] × …
```

All candidates for a given mode are emitted consecutively (cache-friendly, easy to
trace). Within each `(mode, encoding, depth)` group, higher FRL rates appear before
lower ones and TMDS, so the ranker sees the best-bandwidth candidates first.

## Declarations and duplicates

A sink often declares one timing several times: an established timing, a standard timing,
a detailed timing and a Short Video Descriptor can all describe the same mode, and each is
its own entry in `SinkCapabilities::modes`, with its own `ModeSource`.

`DefaultEnumerator` groups the entries that its rule calls one mode, and yields one candidate
per group (see above). Nothing is removed: the list keeps every entry, and each candidate is
checked with every entry that is its mode (`Declarations`).

`SliceEnumerator` does not group.

## What is out of scope

- **Ranking** — no preference or ordering beyond the iteration order defined above.
- **Preferred-mode pinning** — the sink's preferred mode
  (`SinkCapabilities::preference`) is not treated specially; the ranker reads it.
- **Which VICs take YCbCr 4:2:0** — the sink lists them in `ycbcr420_only` and
  `ycbcr420_capable`. The enumerator does not say which mode is marked; the color encoding
  check does. It only offers 4:2:0 at 8 bits, whatever depths the sink states, where either
  list or a mode's `y420` marks any (not for a DVI sink).
