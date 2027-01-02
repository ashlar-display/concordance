# Roadmap

## Planned

### Fixture corpus

A corpus of capability triples and known-bad inputs beyond the negotiate example's EDIDs.

### Fuzzing

Fuzz targets for the constraint engine and enumerator covering panic-safety, memory bounds,
and pipeline invariants under adversarial input.

### Broader constraint coverage

More built-in `ConstraintRule` implementations for cases currently left to callers, such as
Deep Color bandwidth margins, and QMS, which neither the checks nor the configuration know
yet. The configuration does not say which 3D structure to signal either.

### Facts not read yet

- VRR stated by vendor blocks (FreeSync, NVIDIA) or by range limits alone.
- The audio sample rates a mode's blanking can carry.
- The sink's facts from an EDID without `alloc`: `SinkCapabilities::from_display` needs it.

### Compositor policy knobs

Compositors managing per-output policy may want finer control than `NegotiationPolicy`
gives, without replacing the ranker. Planned additions:

- A target refresh rate of the caller's, for content-rate matching (e.g. integer multiples of
  24 Hz for film playback). `prefer_preferred_refresh` reads the sink's preferred mode only.
- `max_resolution_pixels: Option<u32>` — soft ceiling on total pixel count; modes above the
  ceiling rank lower without being hard-rejected. Complements `with_extra_rule` for callers
  who want a preference rather than a hard filter.
- `exclude_interlaced: bool` — hard-reject interlaced modes. The ranker puts progressive
  first; rejecting them takes a custom `with_extra_rule`.

Hard go/no-go filters (resolution floor, aspect ratio, refresh ceiling) are already
expressible today via `with_extra_rule`; that pattern is documented in
`doc/architecture.md`. The additions above cover the soft-preference cases where a rule
would be too blunt.

### Multi-output model gaps

The current API is per-output: one `SinkCapabilities`, one negotiation result. Three
compositor use cases require cross-output reasoning:

- **Clone / mirror mode** — no call takes two sinks. A caller can step down one sink's list
  (`best_after`) and ask of each mode and format whether the other sink takes it
  (`resolve`, which reads a mode as a sink lists it: see its documentation for one that was
  already resolved). Finding what is best for both at once is not built.
- **Cross-output bandwidth budget** — GPU memory bandwidth is shared across all active
  outputs. A per-output negotiation cannot know what headroom the other outputs are
  consuming.
- **Portrait / rotation** — `VideoMode` and `NegotiationPolicy` carry no rotation
  information. A rotated output's effective resolution (swapped width/height) is invisible
  to the constraint engine.

These are scope expansions rather than policy knob additions. The likely solution is a
multi-output negotiation entry point that receives all active sink/source/cable triples and
returns a jointly valid configuration set.

### DSC parameter resolution

`DscCapabilities` holds `max_slices` and `max_bpp_x16` from the source, but `DscCheck` reads
neither, and `DscConfig` in the output holds no parameters. Completing this requires
validating slice count and BPP against source and sink limits and resolving them into
`DscConfig`, so that kernel drivers and firmware have what to program the encoder with. The
FRL capacity check comes with it: DSC candidates are reported unverified until then (amdgpu's
`dml1_frl_cap_chk_compressed` is the public reference).

### Dropping candidates by policy

`NegotiationPolicy` can deprioritize FRL candidates with a capacity warning, not drop them:
the ranker has no channel to report a candidate it removes, and accepted candidates are
never discarded silently. A "rejected by policy" entry in the negotiation log would allow a
`Drop` option (and a "safe" preset) without breaking that rule.
