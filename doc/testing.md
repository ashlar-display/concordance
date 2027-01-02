# Testing strategy

Negotiation logic benefits from a testing approach that combines small deterministic tests
with larger corpus-based validation.

## Test categories

### Unit tests

Unit tests cover narrow pieces of logic and live next to the code they test. Constraint
engine tests call `check` directly on handcrafted capability structs without going through
the full pipeline. Enumerator tests assert on the candidate set produced from a given
capability triple. Ranker tests assert on sort order given a fixed accepted set.

This keeps failures localized: a failing test in the engine can only mean the engine is
broken.

### Integration tests

The tests in `tests/` use the public API alone:

- `negotiate.rs`: the whole pipeline of `NegotiatorBuilder::default()`, from capabilities to
  the ranked list.
- `declarations.rs`: sinks that declare one timing more than once, by several descriptors
  and blocks.
- `grouping.rs`: grouping the sink's list into the caller's slots, the modes driven, and the
  probe's verdicts. It runs in every build.
- `parity.rs`: the same verdicts and order in every build (below).

The negotiate example has tests over real displays' EDIDs: the snapshot (below) and
[`examples/negotiate/tests/order.rs`](https://github.com/ashlar-display/concordance/blob/develop/examples/negotiate/tests/order.rs).
The latter holds the ranked lists to a total order, holds the calls that take no storage
(`best_after`, `rank_into`) to the order of `negotiate`, and holds the first pick of each
preset for a television, a monitor and a DVI monitor, from several sources.

### Parity between the builds

`tests/parity.rs` negotiates sinks it builds itself, for several sources, in every build:
through `check`, `best_after` and `rank_into`, and through `negotiate` where there is
`alloc`. Every build compares with the same files in `tests/parity/`, so a difference between
the builds fails one of them. A file holds, for one sink and source:

- for each mode, encoding and depth, its links by verdict: the first violation, or the facts
  the ranker reads of an accepted candidate;
- the list in order: its summary and its first eight configurations, with their sources,
  warnings and traces.

Only a build with `alloc` writes the files. To update them after an intended change:

```sh
UPDATE_SNAPSHOTS=1 cargo test --test parity
```

The file has also the cases where a fixed capacity is passed (warnings, permitting sources
and trace steps), with expected values written in the test.

### Negotiation snapshot

The snapshot shows what a change does to the negotiation of real displays: which
configurations are offered, in which order, and how many candidates each rule rejects. It is
a test of the negotiate example,
[`examples/negotiate/tests/snapshot.rs`](https://github.com/ashlar-display/concordance/blob/develop/examples/negotiate/tests/snapshot.rs),
and CI runs it.

It negotiates each EDID in `examples/negotiate/edids/` for up to eight sources, over an
unconstrained cable, and compares the result with
`examples/negotiate/snapshots/<edid>.<source>.txt`. Three sources state everything and do
not compress (`hdmi21`: 600 MHz TMDS and FRL at 12 Gbps on four lanes; `tmds340` and
`tmds165`: TMDS to 340 and 165 MHz, no FRL), and have VRR with no stated limit. `frl24dsc`
states 600 MHz TMDS, FRL at 6 Gbps on four lanes, every format and DSC; `unknown` states
nothing (`SourceCapabilities::unknown()`). `hdmi21-hdr10` is `hdmi21` with a request for
PQ, BT.2020 and ALLM, negotiated only for the EDIDs whose HDR static block declares an HDR
transfer function; its lists hold `hdmi21`'s configurations in the same order. `hdmi21-vrr`
is `hdmi21` with VRR asked for, negotiated only for the EDIDs whose HDMI Forum block states
a minimum rate above 0; its lists too hold `hdmi21`'s configurations in the same order.
`hdmi21-audio` is `hdmi21` with 8 channels of Dolby TrueHD stated, negotiated only for the
EDIDs whose HDMI Forum block states an FRL rate; its lists are cut. The
EDIDs are real displays', and `made_*` ones made by hand for a case none of them has
([`edids/README.md`](../examples/negotiate/edids/README.md)). Every one is negotiated as an
HDMI sink. `auo_978f_auo` and the `qemu_*` three have no HDMI VSDB and state DisplayPort: a
driver would take them as DVI. As HDMI they stay of use, and show a sink that states no
TMDS rate and has no HDMI block.
A file holds:

- the warnings of the conversion from the EDID, one per line;
- the rejected candidates counted by the first rule that rejected them, which no preset
  changes;
- for each preset its name, the number of configurations and the list in order: the whole
  list, or for `frl24dsc` and `unknown` its first 60 lines and how many follow.

A configuration's line is the mode (size, `p` or `i`, rate in Hz, pixel clock in kHz or `-`),
encoding, depth, link and range; then each value that differs from what
`ResolvedDisplayConfig::new` gives, and the mode's stereo and aspect where it has them; then
its sources in brackets, as kind, block, index and code, counted from 0; then each warning,
after a `!`, with the values it holds, and each derived value the trace gives a reason for,
after `derived=`. All of it is written by the test itself, so that a file
changes only when what is negotiated changes.

To read a change, read the diff of the files. To update them after an intended change:

```sh
UPDATE_SNAPSHOTS=1 cargo test --manifest-path examples/negotiate/Cargo.toml
```

A pull request that changes a snapshot explains every kind of difference in it. A difference
nobody meant is a defect. A value the test has no text for fails it: give it one there. So
does a value of `ResolvedDisplayConfig` or `DscConfig` beyond those the test writes. A field
added to `NegotiatedConfig` or to `VideoMode` is not noticed: add its text to the test by
hand.

### Fuzzing

There are no fuzz targets yet. The constraint engine and the enumerator are the first to
want them. Important expectations:

- no panics,
- no uncontrolled memory growth,
- any input produces controlled output (violations, warnings) rather than undefined behaviour,
- unknown or conflicting capability values do not break pipeline invariants.

## Feature sets

CI runs the tests with the default features, with `serde`, with `alloc` only and with no
default features, on stable and on the MSRV, and with `serde` and no `alloc` on stable.
Without `alloc` there is no `negotiate`, no `negotiate_with_log` and no conversion from a
parsed EDID or owned form of the sink, and their tests are gated on `alloc` like them, as are
`tests/negotiate.rs` and `tests/declarations.rs`. The tests of the engine as a whole, of
`ConstraintRule` adapters and of `is_config_viable` and `resolve` are gated on it too. The
builder's calls for one mode and over slots, the ranker, the enumerator, the individual
constraint checks (the FRL capacity check among them), the FRL model and most input types
are tested in every build, as are `tests/grouping.rs`, `tests/parity.rs` and the README's
probe example, which runs `is_config_viable` without an allocator. A test that needs a list
builds it with `alloc` in every build: the unit tests link it. The bare `no_std` and
`alloc`-only builds are compiled for `thumbv7em-none-eabi`, which has no `std`.

The README's Rust examples run as doctests (`ReadmeDoctests` in `src/lib.rs`), against a
sink that takes 4K60 RGB at 8 bpc, with hidden asserts on the outcomes; the probe
example also runs against a sink that declares nothing, so both of its arms run. The
examples in the crate documentation (`doc/architecture.md`) and on the items run as
doctests too; those that need `alloc` are wrapped in a hidden `#[cfg(feature = "alloc")]`.

## Test philosophy

Concordance should be strict about HDMI compliance, but practical about
real-world hardware inconsistencies.

The test suite should reflect that balance by checking both:

- outright rejection of structurally invalid configurations,
- graceful handling of conflicting or incomplete capability declarations.

## Long-term goal

As the fixture corpus grows, it should become a source of confidence for refactoring the
constraint engine, adjusting ranking policy, and extending the pipeline without
unintentionally changing behaviour.

## Mutation testing

Coverage shows which lines the tests run; mutation testing shows whether they would notice
those lines being wrong. [`cargo-mutants`](https://mutants.rs) makes one small change at a
time and runs the tests again: a change no test fails on is a missed mutant.

On a pull request CI tests the mutants in the changed lines and fails on a miss. Weekly, and
by hand, it tests all of them and keeps the misses in one issue labelled `mutants`. A mutant
that no test can catch is excluded in `.cargo/mutants.toml`, with the reason, and listed in
`.cargo/mutants-excluded.txt`.
