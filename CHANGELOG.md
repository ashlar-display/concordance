# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Breaking changes

#### Inputs

- **The next display-types is required**, for now pinned to a commit of its develop. Its
  `ResolvedDisplayConfig` is what `NegotiatedConfig::resolved` holds: `frl_rate` and
  `dsc_required` are now `link`, `mode` is read with `mode()`, and `vrr_applicable` is
  `vrr`. `range` is new: the default of the mode and encoding on the sink's interface, unless
  asked for or set otherwise (below). A
  720-pixel-wide mode sent with its pixels repeated is reported at the width and clock the
  link carries, and the TMDS clock, pixel clock and FRL capacity checks count it so: they
  counted the unrepeated clock.
- **The sink, source and cable are one `Inputs` value.** `is_config_viable`,
  `NegotiatorBuilder::negotiate` and `negotiate_with_log`, `ConstraintEngine::check`,
  `ConstraintRule::check` and `warnings`, `CandidateEnumerator::enumerate` and
  `FrlCapacityCheck::report` take `Inputs` in place of the three references (`report` took the
  sink alone). A call:

  ```text
  // before
  builder.negotiate(&sink, &source, &cable);
  is_config_viable(&sink, &source, &cable, &config);
  // after
  let configs = builder.negotiate(Inputs::new(&sink, &source, &cable)).configs;
  is_config_viable(Inputs::new(&sink, &source, &cable), &config);
  ```
- **`SinkCapabilities` borrows its lists and is the same in every build.** It is
  `SinkCapabilities<'a>`, has no `Default` and no `serde`; `OwnedSinkCapabilities` holds the
  lists and serializes. What was written in 0.6.0, and what is now:

  | 0.6.0                                              | Now |
  |----------------------------------------------------|-----|
  | `SinkCapabilities::default()`                      | `SinkCapabilities::new(interface, modes)` |
  | `supported_modes: SupportedModes`                  | `modes: SinkModes<'a>` |
  | `SupportedModes`, `from_vec`                       | gone: `SinkModes::listed` or `slots`, without deduplication |
  | `ycbcr420_only_vics: Vec<Vic>`                     | `ycbcr420_only: VicSet` |
  | `ycbcr420_capable_vics: Vec<Vic>`                  | `ycbcr420_capable: VicSet` |
  | `hdmi_vsdb: Option<HdmiVsdb>`                      | `hdmi_vsdb: bool`, `vsdb_max_tmds_mhz`; its deep colour is in `color_capabilities` |
  | `hdmi_forum: Option<HdmiForumSinkCap>`             | `forum: Option<ForumFacts>` |
  | `hdr_static: Option<HdrStaticMetadata>`            | `Option<&'a HdrStaticMetadata>` |
  | `audio_loads`, `unmodelled_audio`                  | `audio` (the Short Audio Descriptors, borrowed), `basic_audio`, `multi_streams`, `audio_3d_descriptors` |
  | `frl_audio()`                                      | `FrlAudio::Descriptors` over `audio` |
  | `sink_capabilities_from_display(&caps)`            | `SinkCapabilities::from_display(&caps, interface, SinkConversion::new())` |
  | serializing `SinkCapabilities`                     | `OwnedSinkCapabilities::from(sink)`; read with `as_sink` |
  | `SinkBuildWarning::DuplicateModes`                 | gone: grouping merges equal entries, and the trace shows them |

  Every check reads the sink the same in every build, its audio too: a build without alloc
  gives it its modes. Without alloc 0.6.0 took a mode as listed where it named a source, and
  read 4:2:0 from the display-level depths alone.
- **The sink's interface is the caller's and is required.** `SinkCapabilities::new` and
  `SinkCapabilities::from_display` take it, there is no `Default`, and it is not guessed from
  the EDID: the documentation of `from_display` says how drivers tell it (HDMI where there is
  an HDMI VSDB, else DVI). A DVI sink is offered RGB at 8 bits, on TMDS only;
  `RuleOptions::dvi_frl` set to `DviFrl::AsStated` gives it the FRL rates its Forum block
  states. A DVI sink that states no TMDS rate is held to 165 MHz, which can leave nothing of
  a mode list that starts above it.
- **`CableCapabilities::hdmi_spec` and `HdmiSpec` are removed.** Nothing read them, so a
  cable stated as HDMI 1.4 limited nothing: state the ceilings themselves.
  `CableCapabilities::new(max_frl_rate, max_tmds_clock)` replaces
  `new(hdmi_spec, max_frl_rate, max_tmds_clock)`.
- **`SourceCapabilities` can say that a limit is unknown**, with `Limit` and `Support`, and
  an unknown limit refuses nothing. **`Default` changed meaning**: it was a source with no
  TMDS limit, no FRL and no DSC, and is now `unknown()`, which states nothing, so it is
  offered FRL and compression where the sink and cable take them. State what your source
  lacks.

  | 0.6.0                              | Now                                                    |
  |------------------------------------|--------------------------------------------------------|
  | `new(tmds_khz, frl, dsc)`          | `new(tmds_khz, frl).with_dsc(...)`                     |
  | `max_tmds_clock: khz`              | `max_tmds_clock_khz: Limit::Known(khz)`                |
  | `max_tmds_clock: 0` (no limit)     | `Limit::Known(u32::MAX)`, or `Limit::Unknown`          |
  | `max_frl_rate: rate`               | `max_frl_rate: Limit::Known(rate)`                     |
  | `dsc: None`                        | `dsc: Support::No`                                     |
  | `dsc: Some(caps)`                  | `dsc: Support::Yes(caps)`                              |
  | (none)                             | `formats`, `scrambling`, `stereo`, `interlace`         |
  | `Default`                          | `new(u32::MAX, HdmiForumFrl::NotSupported).with_dsc(Support::No)`, with `formats` as known |

  A `max_tmds_clock_khz` of `Known(0)` is now a limit of 0, a source that sends no TMDS. The
  cable's 0 still states no limit.

  A candidate that depends on a limit the source does not state carries
  `Warning::SourceUnknown`, from the new `SourceUnknownCheck` in `DEFAULT_CHECKS`. `new`
  leaves `formats` and `dsc` unknown, so a source built with it alone warns on anything but
  RGB at 8 bits, and on compression.
- **The settings of the built-in rules are fields of `RuleOptions`**, which `Inputs` borrows:
  `Inputs::new` takes the defaults, and `with_rules` sets others, which `is_config_viable`, an
  engine and a negotiation then read alike. `RefreshRateCheck` and `TmdsClockCheck` are unit
  structs, without `new`, `with_*` or fields: a check list writes `&RefreshRateCheck` and
  `&TmdsClockCheck`, and is needed only to add or leave out a rule.

  | 0.6.0                                                        | `RuleOptions` field       |
  |--------------------------------------------------------------|---------------------------|
  | `RefreshRateCheck::comparison`, `with_comparison`            | `refresh_rate_comparison` |
  | `RefreshRateCheck::inverted_range`, `with_inverted_range`    | `inverted_range`          |
  | `TmdsClockCheck::scdc`, `with_scdc`                          | `scdc_requirement`        |
  | `TmdsClockCheck::unstated_hdmi_tmds_mhz` and its `with_`     | `unstated_hdmi_tmds_mhz`  |
  | `TmdsClockCheck::rate_choice`, `with_rate_choice`            | `tmds_rate_choice`        |

  ```text
  // before: a copy of DEFAULT_CHECKS with one check replaced
  &TmdsClockCheck::new().with_scdc(ScdcRequirement::Above340Mhz),
  // after: the default checks
  let rules = RuleOptions::new().with_scdc_requirement(ScdcRequirement::Above340Mhz);
  is_config_viable(Inputs::new(&sink, &source, &cable).with_rules(&rules), &config);
  ```
- **`NegotiationPolicy::penalize_dsc` is gone**: `dsc_order` (`DscOrder`) and
  `trust_unverified_dsc` take its place. `penalize_dsc: true` was close to
  `DscOrder::UncompressedFirst`, `false` to `CompeteWhenVerified`. A compressed configuration
  whose capacity is unverified now comes after every other one, under every preset, and with
  the built-in checks that is every compressed configuration: set `trust_unverified_dsc` if you
  compute the capacity yourself. So `BEST_PERFORMANCE` no longer puts a compressed mode ahead of
  an uncompressed one. A policy saved by 0.6.0 reads as `CompeteWhenVerified` where its
  `penalize_dsc` was `false` and as `UncompressedFirst` where it was `true`, with
  `trust_unverified_dsc` `false`. A saved `dsc_order` wins over a `penalize_dsc`.
- **A candidate states its link**, as display-types' `LinkMode`. `CandidateConfig::link` and
  `RejectedConfig::link` replace `frl_rate` and `dsc_enabled`, and `CandidateConfig::new`
  takes the link as its last argument. A link compresses on FRL only, so a candidate can no
  longer be compressed on TMDS; `Violation::DscUnsupported` is about the sink's and source's
  declarations alone. A custom
  engine that accepts any candidate is offered none compressed on TMDS.

  | 0.6.0                                     | Now                                                |
  |-------------------------------------------|----------------------------------------------------|
  | `HdmiForumFrl::NotSupported`, no DSC      | `LinkMode::Tmds`                                   |
  | an FRL rate, `dsc_enabled` false          | `LinkMode::Frl { rate: FrlRate::..., dsc: None }`  |
  | an FRL rate, `dsc_enabled` true           | `dsc: Some(DscConfig::new())`                      |
- **A candidate's declarations are every entry of the sink's list that is its mode**, not the
  enumerator's group: those equal to it, one mode with it under the grouping rule, or of the
  same VIC with the same stereo signalling. `negotiate` and `is_config_viable` set them,
  whatever a candidate holds; a caller of a constraint engine alone sets them itself.
  `Declarations::group` is gone:

  ```text
  // before
  candidate.declarations = Declarations::group(entries).unwrap();
  // after
  let same = |a: &VideoMode, b: &VideoMode| SameTiming.same(a, b);
  candidate.declarations = Declarations::matching(sink.modes, None, candidate.mode, &same);
  ```

  `Declarations` is `Copy` and there without `alloc`. It borrows the rule, which must be
  `Sync`, so that it and `CandidateConfig` stay `Send` and `Sync`. So must an enumerator that
  `negotiate` drives, and the rule and order of a `DefaultEnumerator`: one that holds a
  `Cell` holds an atomic instead. A configuration can name more `sources`,
  and `Grouped` in its trace counts the matching entries.

#### Components of your own

- **A rule and an enumerator of your own take `Inputs`**.

  A rule:

  ```text
  // before
  fn check(&self, sink: &SinkCapabilities, source: &SourceCapabilities,
           cable: &CableCapabilities, config: &CandidateConfig<'_>) -> Option<V>;
  fn warnings(&self, sink: &SinkCapabilities, source: &SourceCapabilities,
              cable: &CableCapabilities, config: &CandidateConfig<'_>,
              warn: &mut dyn FnMut(W));
  // after: `inputs.sink`, `inputs.source`, `inputs.cable`
  fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V>;
  fn warnings(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>,
              warn: &mut dyn FnMut(W));
  ```

  An enumerator:

  ```text
  // before
  type Iter<'a>: Iterator<Item = CandidateConfig<'a>> where Self: 'a;
  fn enumerate<'a>(&'a self, sink: &'a SinkCapabilities, source: &'a SourceCapabilities,
                   cable: &'a CableCapabilities) -> Self::Iter<'a>;
  // after: the iterator is `Clone`, and `slots` are those `group` filled
  type Iter<'a>: Iterator<Item = CandidateConfig<'a>> + Clone where Self: 'a;
  fn enumerate<'a>(&'a self, inputs: Inputs<'a>, slots: &'a [ModeSlot]) -> Self::Iter<'a>;
  ```
- **`DEFAULT_CHECKS` has seven new rules.** A check list of your own, copied from 0.6.0's,
  lacks them: `ModeListedCheck`, `InterlaceCheck` and `StereoCheck` at its start,
  `ScramblingCheck` after `TmdsClockCheck`, `SourceFormatCheck` after `BitDepthCheck`, and at
  its end `AudioDeclaredCheck` and `SourceUnknownCheck`. Without the last two a
  configuration carries no `Warning::AudioNotDeclared` or `Warning::SourceUnknown`.
- **The sink's declarations are grouped into slots the caller lends**, one `ModeSlot` each, so
  that every build groups them alike. A caller that enumerates by hand groups first;
  `negotiate` does both itself:

  ```text
  // before
  let candidates = enumerator.enumerate(&sink, &source, &cable);
  // after
  let mut slots = [ModeSlot::EMPTY; 64];
  enumerator.group(sink.modes, &mut slots)?;
  let candidates = enumerator.enumerate(Inputs::new(&sink, &source, &cable), &slots);
  ```

  `CandidateEnumerator` has `group`, which by default leaves every entry by itself, and
  `one_mode`, its grouping rule, by default `SameTiming`. An enumerator of your own that
  does not group needs neither.
- **A `ConfigRanker` compares two configurations.** `rank` is gone:

  ```text
  // before
  fn rank<V>(&self, configs: Vec<NegotiatedConfig<Self::Warning, V>>,
             policy: &NegotiationPolicy) -> Vec<NegotiatedConfig<Self::Warning, V>>;
  // after: the negotiator sorts
  fn compare(&self, a: &Ranked<'_>, b: &Ranked<'_>, context: &RankingContext<'_>) -> Ordering;
  fn explain<V>(&self, config: &Ranked<'_>, context: &RankingContext<'_>,
                trace: &mut ReasoningTrace<V>);
  ```

  A ranker is used without alloc too: `explain` records with `trace.push`, and a ranker that
  needs an allocator serves only builds that have one.
  `compare` is a total preorder, `Less` first; equal configurations stay in the order of
  enumeration. A ranker that wrapped `DefaultRanker` forwards both and reorders in `compare`.
  A caller that called `rank` makes a `RankingContext::new(&policy, &sink, accepted)` and sorts
  by `compare`; there is no order without the sink.
- **A warning type of your own is a `ConfigWarning`**: it states what ranking must know of each
  warning, as `RankFacts`. `ConstraintEngine::Warning` and `ConfigResolver::Warning` are bounded
  by it, and `ConfigRanker` has no `Warning` type: it reads the facts alone. There is no default,
  so that a type wrapping `Warning` forwards it:

  ```text
  impl ConfigWarning for MyWarning {
      fn facts(&self) -> RankFacts {
          match self {
              Self::BuiltIn(warning) => warning.facts(),
              Self::Mine => RankFacts::empty(),
          }
      }
  }
  ```
- **`Warnings::push` asks for a `ConfigWarning`** (above), since `Warnings` keeps what ranking
  knows of every warning pushed, as `Warnings::facts()`, also of those that do not fit without
  alloc, so that an overflow never changes the order.
- **A configuration's signalling is worked out by a `ConfigResolver`**, the builder's new
  fourth component, `DefaultResolver` unless `with_resolver` replaces it. The negotiator and
  the resolver add warnings of their own, so `negotiate` needs an engine whose warning type
  is `From<Warning>`, and a resolver for that type. An engine with a warning type of its own
  gives it that conversion and names the resolver:

  ```text
  // before
  NegotiatorBuilder::default().with_engine(MyEngine).with_ranker(MyRanker)
  // after, with `impl From<Warning> for MyWarning`
  NegotiatorBuilder::default()
      .with_engine(MyEngine)
      .with_ranker(MyRanker)
      .with_resolver(DefaultResolver::new())
  ```

  A function generic over the builder's components adds
  `E::Warning: From<Warning>` and `Re: ConfigResolver<Warning = E::Warning>` to its bounds.

#### Results

- **`negotiate` returns a `Negotiation`**: the configurations, now `configs`, and a `summary`.

  | 0.6.0 | Now |
  |---|---|
  | `let configs = builder.negotiate(..);` | `let configs = builder.negotiate(..).configs;` |
  | `for config in builder.negotiate(..)` | `for config in builder.negotiate(..).configs`, or `.configs.iter()` |
  | `let (configs, rejected) = builder.negotiate_with_log(..);` | `let (negotiation, rejected) = ..;` and `negotiation.configs` |

  `Summary` has the number of candidates accepted and rejected, and in `preferred`
  (`PreferredMode`) what became of the sink's preferred mode: not declared, accepted, not
  offered, or rejected, with a violation of its least demanding candidate.
- **The lists of a `NegotiatedConfig` and of its trace have private storage**, so that a
  configuration can be held without alloc:

  | Before | Now |
  |---|---|
  | `sources: Vec<ModeSource>` | `sources: PermittingSources` |
  | `warnings: Vec<W>` | `warnings: Warnings<W>` |
  | `&config.warnings`, `config.warnings[0]` | `config.warnings.iter()`, `config.warnings.iter().next()` |
  | `trace.steps`, `trace.steps.push(step)` | `trace.iter()`, `trace.push(step)` |

  Each has `iter`, `len`, `is_empty`, `push` and `dropped`. With alloc they hold everything;
  without, 8 sources, 8 warnings and `MAX_TRACE_STEPS` steps, and count the rest. A caller
  that needs a `Vec` or a slice writes `config.sources.iter().copied().collect::<Vec<_>>()`.
- **`DecisionStep::DeclarationLeftOut::violations` is an `Option<Violations<V>>`**, not a
  `Vec<V>`: `None` where the declaration is not rejected but is past the 128th, and
  `violations.iter()` over the `Some`. Only the first 128 of a mode's declarations can permit a
  configuration; each later one has such a step.
- **`DecisionStep::Accepted`, `DecisionStep::Rejected` and `Adjustment` are removed.** Nothing
  recorded them: delete the arms that matched them. A custom component that recorded one itself
  has no replacement; rejected candidates and their violations are what `negotiate_with_log`
  returns.
- **`DecisionStep::Grouped` and `DecisionStep::DeclarationLeftOut` are `#[non_exhaustive]`**, so
  that they can gain fields. A pattern that takes one apart needs `..`, and code outside the
  crate can no longer build one: use `matches!` where a test compared with one.
- **`DecisionStep::PreferenceApplied` holds a `Preference`**, not a `String`: `rule` is now
  `preference`, and its `Display` gives the same text. A ranker of your own records
  `Preference::Custom { name }`.
- **A configuration states its pixel repetition and its picture aspect.**
  `resolved.pixel_repetition` is always `Some`, 0 where each pixel is sent once. The aspect
  in `resolved.mode()` is the one asked for, else what the declarations that permit the
  configuration state, so it can differ from that of the sink's entry, and the mode can
  differ from every entry: find the declarations by `sources`, not by comparing modes.
- **`resolved.vrr` is no longer always `Vrr::No`.** Every configuration says whether it could
  run with a variable refresh rate: `Vrr::Permitted` with the range, or `Vrr::Enabled` where
  `SignalRequest::vrr` asks. A caller that programs VRR acts on `Enabled` only.
- **The rates a violation or warning names on a candidate are `FrlRate`**, not `HdmiForumFrl`:
  `FrlRateExceeded::requested`, `FrlCapacityExceeded::rate`, and the `rate` of
  `FrlCapacityMarginal` and `FrlCapacityUnverified`. `FrlRateExceeded::limit` stays
  `HdmiForumFrl`, since a limit can be no FRL at all. The names are the same, so a serialized
  value and a message read as before.
- **`Violation::TmdsClockExceeded` states its rate and limit in kHz**, as `required_khz` and
  `limit_khz`, which were `required_mhz` and `limit_mhz` with the rest cut off. The message
  still shows MHz, now with decimals where there are any: 340.001 MHz against a limit of 340.
- **`Violation::PixelClockExceeded` states its clock and limit in kHz**, as `required_khz`
  and `limit_khz`, which were `required_mhz` and `limit_mhz`. The message still shows MHz,
  now with decimals where there are any.
- **A TMDS limit the sink's EDID does not state is `LimitSource::SinkAssumed`**, not `Sink`:
  the ceiling of an HDMI sink that states none, DVI's 165 MHz, the 340 MHz of
  `TmdsRateChoice::Nvidia` where neither block states that number, and that of
  `ScdcRequirement::Above340Mhz`. The message says "assumed sink limit". `LimitSource` is
  `#[non_exhaustive]`, so a `match` on it needs a wildcard arm.
- **`FrlCapacityInput::rate`, `new` and `from_mode` take an `FrlRate`**, not an
  `HdmiForumFrl`, and `FrlUnverified::Tmds` is gone.
- **`FrlAudio` changed.** `Load` and `Descriptors` are new, `AtMost` and
  `Assumptions::AUDIO_LOAD` are gone, `loads` returns an iterator in place of a slice, and the
  enum is `#[non_exhaustive]`.

- **`Error` is removed**, and the `error` module with it: no call returned it. Delete the
  import, and any `From<concordance::Error>` conversion of your own.
- **`Warning::DscActive` is removed**: no built-in part reported it, and `resolved.link` says
  whether a link is compressed. Delete the arms that matched it. A rule of your own that
  reported it reports a warning of your own type.

#### What is negotiated differently

- **The default order changed**, so the first entry differs for many sinks. The native size
  is now what the sink states, not the largest accepted; sizes taller than it follow the
  others; `BEST_QUALITY` puts modes at least as fast as the sink's preferred one first; and
  color format and refresh rate come before bit depth. In the high-refresh mode progressive
  now comes right after the refresh rate. `BEST_PERFORMANCE` and `POWER_SAVING` picks change
  too, through the native size and the taller sizes. For the previous order set
  `native_size` to `NativeSize::LargestAccepted`, `fidelity_order` to
  `FidelityOrder::DepthFirst` and `prefer_preferred_refresh` to `false`. That does not undo
  the criteria that no setting turns off (a stated timing before an estimated one, fewer
  unmet requests first), nor the place of an unverified compressed configuration, which only
  `trust_unverified_dsc` changes (above).
- **A sink built by hand gets YCbCr 4:2:0 only for the modes it marks**, as one from
  `SinkCapabilities::from_display` does. 0.6.0 gave every mode the depths under
  `color_capabilities.ycbcr420` where no list and no mode's `y420` named a mode. List the
  modes' VICs in `ycbcr420_capable`, or in `ycbcr420_only` for those that take nothing else.
  A marked mode takes 4:2:0 at 8 bits whatever `color_capabilities.ycbcr420` states, which
  says what it takes above 8: 0.6.0 offered none where that was empty.
- **High refresh and power saving weigh color as the desktop order does**, under
  `FidelityOrder::Desktop`. `BEST_PERFORMANCE` takes the fuller color before the deeper one,
  once the depth is at its floor: RGB at 10 bits before 4:2:2 at 12. `POWER_SAVING` takes, at
  the lowest refresh rate, what needs the fewest bits per pixel on the link and then RGB first:
  RGB at 8 bits before 4:2:2, which takes the same. `FidelityOrder::DepthFirst` keeps the
  order of 0.6.0 for both.
- **The default order has a depth floor**, under `FidelityOrder::Desktop`: a configuration with
  an HDR transfer function and fewer than `hdr_depth_floor` bits per component (10), or an SDR
  one with fewer than 8, comes after one that is not below its floor.
- **The default order puts a stated timing before an estimated one, and fewer unmet requests
  first**, under every policy: after the preferred refresh rate and before the order of the
  sizes other than the native one. An estimated timing is one with `Warning::TimingEstimated`
  or `TimingUnknown`; the requests are colorimetry, HDR, ALLM, VRR and audio. So the first
  entry can be a smaller or slower mode that sends what was asked for.
- **Two accepted candidates are one configuration where `resolved` and what ranking knows of
  their warnings (`Warnings::facts`) are equal**, and the first enumerated stands. Where
  `resolved` alone is equal and the facts differ, the list has both.
- **A mode the sink does not list is refused** with `Violation::ModeNotListed`, by the new
  first rule `ModeListedCheck` (`mode_listed`). Set `QuirkFlags::ACCEPT_UNLISTED_MODES` for a
  custom mode, a fallback for a sink with no readable EDID, or a list of your own in
  `SliceEnumerator`:

  ```text
  source.quirks |= QuirkFlags::ACCEPT_UNLISTED_MODES;
  ```

  An accepted unlisted mode has no `sources`. Listed is now what the candidate's declarations
  say, for `RangeLimitScope::Unlisted` too: a mode of a listed VIC at another of its rates is
  listed, and so is one the grouping rule calls one mode with an entry.
- **The range limits no longer remove a mode the sink lists.** `RefreshRateCheck` and
  `PixelClockCheck` hold only other modes to them, so a television declaring 56–76 Hz keeps
  its 24, 25, 30 and 50 Hz modes; `RuleOptions::refresh_rate_scope` and `pixel_clock_scope`
  set to `RangeLimitScope::All` hold every mode to them, as before. Since the enumerator
  offers only listed modes, a negotiation over the sink's own list no longer rejects by
  these limits or reports `RefreshRateRangeInverted`, and `InvertedRange::AsWritten` and
  `SixtyHz` need `RangeLimitScope::All` to reach a listed mode. A listed mode outside the
  limits can now be picked first, one that states no timing among them. A mode of the
  caller's own is listed only if it matches the sink's entry, pixel clock included.
- **The mode that is checked is the one driven.** `negotiate` and `is_config_viable` take a
  mode listed with its pixels unrepeated (720x480i) in the form the link carries, so a
  configuration and a rejection hold it 1440 wide. A mode without a pixel clock takes the
  timing of a matching declaration that has one.
- **`DefaultEnumerator` groups by `SameTiming`**, not `ExactTiming`: it compares both modes in
  the form the link carries, reads a pixel clock of 0 as none, and leaves out the stated
  refresh rate where the two clocks and blankings agree. So 480i listed 720 and 1440 wide is
  one mode, and so is an SD mode listed by its VIC (60 Hz) and by a detailed timing of the
  same clock (59.94 Hz): one candidate, driven with the first entry's values, the detailed
  timing's. The configuration's picture aspect is worked out from both entries (below). A
  stereo entry and a plain
  one of the same timing are two modes, where 0.6.0 made a `type_ix_stereo` entry and a
  plain one one mode: a source without stereo is offered the plain one and has the stereo
  one refused, and a source with stereo is offered both. For the grouping of 0.6.0 write
  `DefaultEnumerator::new(ExactTiming, DetailOrder)`, or another rule of your own: where one
  groups a stereo entry with a plain one, the entry driven for a source whose `stereo` is
  `false` is one that is not stereo.
- **The pixel clock limit is held exactly**, in kHz: 0.6.0 cut the mode's clock to whole
  megahertz, so 148.999 MHz passed a limit of 148. Nothing is added to the sink's
  `max_pixel_clock_mhz`. Where the EDID does not state CVT support, Linux and the X server
  allow about 5 MHz more; a caller who wants that raises the field.
- **A pixel clock of 0 states none.** 0.6.0 checked a `pixel_clock_khz` of `Some(0)` as a
  clock, which passed every rate limit: a 165 MHz source was offered 4K60. Such a mode is now
  read as one with `None`: it takes the timing of a matching declaration that has a clock,
  else it is checked at an estimate and carries `Warning::TimingEstimated` (or
  `TimingUnknown`, below), and a configuration states `None`.
- **A source that cannot output a mode refuses it.** `interlace` set to `false` refuses
  interlaced modes (`Violation::InterlaceUnsupported`).
- **Stereo timings are refused unless the source signals 3D.** A timing the sink declares as
  stereo (`VideoMode::stereo`, or `type_ix_stereo` `Stereo`) was offered like any other; now
  `Violation::StereoUnsupported` refuses it. Set `stereo` if your source adds the 3D
  signalling itself, which no configuration carries.
- **A source that cannot scramble** (`scrambling` `false`) refuses TMDS rates above 340 MHz
  (`Violation::ScramblingUnsupported`).
- **Known `formats` are a limit**: an encoding or depth they lack is refused with
  `Violation::SourceFormatUnsupported`.
- **`SinkCapabilities::from_display` takes the colour depth from the EDID base block.** A
  depth a DisplayID block states replaced it before, higher or lower;
  `ColorDepthSource::DisplayId` reads the one of a DisplayID 2.x Display Parameters block. A
  `DisplayCapabilities` built by hand, or stored before the field existed, states the depth
  in `base_color_bit_depth`, or gets 8.
- **`SinkCapabilities::from_display` reads YCbCr 4:4:4 and 4:2:2 from the CTA extension's
  flags**, from extension revision 2, as well as the base block, so an ordinary HDMI
  television now yields them, and the list holds those configurations.
- **YCbCr 4:2:2 is offered above 8 bits**, up to 12: on EDID 1.4 up to the base block's depth,
  otherwise as deep as RGB. `BitDepthCheck` reads this from the new
  `SinkCapabilities::edid_version` and `base_depth`; `color_capabilities.ycbcr422` now says
  only whether 4:2:2 is taken, so a hand-built sink's own 4:2:2 depths no longer limit it, and
  the default enumerator offers 8, 10 and 12. `RuleOptions::ycbcr422_depth` can be
  `Ycbcr422Depth::Twelve` (12 whatever the sink declares) or `SourceLimit` (the source's own
  limit, which also refuses 4:2:2 at every depth where an EDID 1.4 base block is known not to
  declare it).
- **YCbCr 4:2:2 is counted at the 8-bit TMDS rate**, which is what is sent, not multiplied
  by the depth. `RuleOptions::ycbcr422_sink_rate` set to `Ycbcr422SinkRate::ByDepth` holds
  the sink's limit against the multiplied rate, as before, except the 340 MHz of a sink that
  cannot be scrambled (`ScdcRequirement::Above340Mhz`), which is held against the rate sent.
  So 4:2:2 at 10 or 12 bits now fits more limits, and a policy with
  `FidelityOrder::DepthFirst` that prefers color fidelity or high refresh, as policies saved
  with 0.6.0 read back, places it above RGB at 8 bits.
- **The TMDS rate is display-types' `tmds_character_rate_khz`**, rounded up to the next kHz
  where it was rounded down, so a rate a fraction above a limit is refused. A TMDS candidate it
  gives no rate (6 or 14 bits, YCbCr 4:2:2 at 16, or a rate too large for a `u32` of kHz) is
  refused with the new `Violation::NoTmdsRate`, whatever the limits; 6 and 14 bits were counted
  as 8, and 4:2:2 at 16 at twice the pixel clock.
- **6 and 14 bits are refused on FRL as on TMDS**, by `BitDepthCheck`
  (`Violation::BitDepthUnsupported`): HDMI sends neither. The default enumerator offered
  neither, so only a candidate of the caller's own reaches this.
- **An HDMI sink that states no TMDS rate is held to `unstated_hdmi_tmds_mhz`** (340 MHz by
  default), also where it has neither HDMI block: such a sink had no TMDS ceiling.
- **Both HDMI Forum blocks count.** A sink with an HF-SCDB and an HF-VSDB was read by the
  HF-SCDB alone. It now has SCDC if either declares it, the larger TMDS and FRL rates, the
  4:2:0 deep colour of both, and the HF-SCDB's DSC section where that declares DSC 1.2, else
  the HF-VSDB's where that does, else whichever block has one, the HF-SCDB's first.
  `SinkConversion::forum_blocks` set to `ForumBlocks::PreferScdb` reads the HF-SCDB alone,
  as before.
- **`TmdsRateChoice::Nvidia` is NVIDIA's rule throughout**: with an HF-SCDB, its rate alone;
  and an HF-VSDB without an HDMI VSDB gives 340 MHz, not its own rate. Both at least
  340 MHz.
- **The audio counted against FRL capacity.** `FrlCapacityCheck` judged each candidate both
  with and without the sink's audio and warned where only the audio decided. It now counts one
  load, `RuleOptions::frl_audio_load`: the stream `SignalRequest::audio` states, else the
  sink's highest channel count and highest sample rate. Where that does not fit and the video
  does, `RuleOptions::frl_audio_overflow` decides: by default a stated stream rejects, and the
  sink's load is accepted with `Warning::AudioExceedsLink` in place of the marginal warning.
  A caller that filters on `FrlCapacityMarginal` matches `AudioExceedsLink` as well.
  `Violation::FrlCapacityExceeded` has an `audio` field. With `FrlAudioOverflow::ReduceThenReject`
  a configuration can carry `Warning::AudioReduced`, and the source sends no more than that.
- **A compressed format needs the sink's DSC flags.** 10, 12 and 16 bits need its DSC flag for
  that depth and 4:2:0 its native 4:2:0 flag, else `Violation::DscFlagMissing`;
  `RuleOptions::dsc_sink_flags` set to `DscSinkFlags::Ignored` asks for none. A compressed
  link's rate is held to the sink's link maximum as well as to its DSC maximum.

#### Serialized data

- **The serialized shape of a configuration changed**: `sources`, `warnings` and the trace are
  each their entries with a `dropped` count (`{"sources": [..], "dropped": 0}`), the warnings
  also with their facts, and the violations of a left-out declaration are written with
  `dropped` and `complete`. `Warnings` and `Violations` serialize, which they did not.
- **A `NegotiationPolicy` serialized by an earlier release keeps that release's settings**:
  without the new fields it takes `NativeSize::LargestAccepted`, `FidelityOrder::DepthFirst`,
  `prefer_preferred_refresh` off and the `DscOrder` its `penalize_dsc` stands for:
  `CompeteWhenVerified` for `false`, `UncompressedFirst` for `true`. The criteria no setting
  turns off apply to it too. Save it again from a preset to get the new order.
- **Unknown names in saved inputs are errors.** `SourceCapabilities`, `CableCapabilities`, a
  sink, a `NegotiationPolicy` and the other values a caller gives back refuse a field they do
  not have, where 0.6.0 ignored it. Sources, sinks and cables saved by 0.6.0 have to be
  written anew; a policy it saved is still read. An older release does not read a file with
  the fields of a newer one. Values that display-types defines are read as it reads them.
- **`SinkCapabilities` and `NegotiationPolicy` have new fields**, which a positional format
  (postcard) does not read from data saved by an earlier release.

### Added

- `Warning`, `Violation` and `TaggedViolation` are `Clone`, `PartialEq` and `Eq`, so that a
  `NegotiatedConfig`, a `Negotiation` and a `BestAfter` with the default types can be cloned,
  and a `Summary` compared. Without alloc, `clone` is how a warning is taken out of
  `Warnings`.
- `NegotiatorBuilder`, `NegotiatedConfig`, `ReasoningTrace`, `ConfigRanker` and `DefaultRanker`
  are in builds without alloc too; 0.6.0 had them with alloc only. So are `DefaultEnumerator`
  and `enumerator::SameTiming`, the new grouping rule, with `ModeSlot` and `SlotsTooSmall`.
- `NegotiatorBuilder::rank_into`, in every build: writes the first configurations of the order
  into a slice of the caller's, and returns the `Summary`. With an empty slice it gives the
  summary alone. It takes the slots for the sink's mode list.
- `NegotiatorBuilder::best_after`, in every build: the configuration that follows a `Cursor`
  in the order, or the first without one, as a `BestAfter` with the next cursor and the
  `Summary`. It steps down the order with no storage but the slots.
- `NegotiatorBuilder::check` and `resolve`, which judge and complete one configuration by the
  negotiator's rules, and the free `resolve`, the default negotiator's.
- `SignalRequest`, what the caller wants sent: `range`, `picture_aspect`,
  `pixel_repetition`, `transfer`, `colorimetry`, `allm`, `vrr` and `audio`. `Inputs` borrows one, and
  `Inputs::with_request` sets it.
- An HDR transfer function, BT.2020 and ALLM are sent only where the sink permits them; else
  the configuration has SDR, standard colorimetry or no ALLM, and a warning:
  `HdrNotPermitted`, which names each condition that failed (`HdrMissing`),
  `ColorimetryRefused` or `AllmNotDeclared`. The settings are `RuleOptions::hdr_eotf_gate`,
  `hdr_bt2020`, `hdr_metadata_type1`, `hdr_at_8_bits`, `bt2020_gate` and `hdr_colorimetry`.
- `Warning::ColorimetryUndeclared`, `ColorimetryNotOfFormat` and `ColorimetryNotSignallable`,
  on a requested colorimetry that is kept.
- `Warning::RangeNotSignallable`, `RepetitionNotAllowed` and `AspectNotListed`.
- `ForumFacts::allm`, `vrr_min_hz` and `vrr_max_hz`.
- `SourceCapabilities::vrr` (`Support<SourceVrr>`) and `with_vrr`: whether the source can vary
  the refresh rate, and the most lines it gives a frame.
- `Warning::VrrNotPossible`, with the `VrrObstacle`, and `UnknownLimits::VRR`, where VRR is
  asked for.
- The settings `RuleOptions::vrr_range_values`, `vrr_on_tmds`, `vrr_interlaced`,
  `vrr_below_720_lines`, `vrr_below_50_hz`, `vrr_at_minimum`, `vrr_above_maximum`,
  `vrr_margin`, `vrr_no_maximum`, `vrr_minimum` and `allm_follows_vrr`.
- `ConfigResolver`, `DefaultResolver`, `Recorder` and `Derived`, with the reasons in
  `resolver`: `DecisionStep::Derived` says why a derived value is what it is.
- The settings `RuleOptions::rgb_range`, `dvi_ce_range`, `ycbcr_range`, `repetition_vic35`
  and `aspect_choice`.
- `CandidateConfig::widened_repetition`, the copies that widening a mode added.
- `pcm_capabilities`, the PCM streams a sink takes, and `check_audio`, whether it takes one
  stream, with `RuleOptions::audio_limits`, `pcm_channels` and `compressed_formats`. A
  configuration carries `Warning::AudioNotDeclared` where the stream asked for does not pass.
- `AudioLoad::from_stream`, the load of a stream the source sends.
- `NegotiationPolicy::native_size` (`NativeSize`), `prefer_preferred_refresh` and
  `fidelity_order` (`FidelityOrder`).
- `NegotiationPolicy::hdr_depth_floor`, 10 in every preset.
- `NegotiationPolicy::prefer_vrr`, off in every preset: configurations that could run with a
  variable refresh rate come first.
- `ranker::Ranked`, `RankingContext`, `NativeSizeFound`, `NativeFrom` and `Preference`. A
  caller with a list of its own, built with `resolve`, orders it with these and
  `ConfigRanker::compare`.
- `SinkModes`, `ForumFacts` and `OwnedSinkCapabilities` with `OwnedSinkPreference`.
  `SinkCapabilities`, `SinkPreference` and `ForumFacts` are `Copy`, and `SinkCapabilities::new`
  is a `const fn`.
- `SinkCapabilities::new` and a `with_*` method for each other field, and the new fields
  `interface`, `edid_version`, `base_depth` and `base_encoding`.
- `SinkCapabilities::rgb_range_selectable` and `ycc_range_selectable`, which `from_display`
  fills from the Video Capability Data Block.
- `SinkCapabilities::preference` (`SinkPreference`: the preferred mode, the DisplayID marks and
  the native size), which `SinkCapabilities::from_display` fills.
- `SinkConversion`, the choices of `SinkCapabilities::from_display`:
  `ycbcr_flags` (`YcbcrFlagsRevision`), from which CTA extension revision the YCbCr flags are
  read, from 2 by default; and `color_depth` (`ColorDepthSource`), the base block's by
  default, or a DisplayID 2.x block's; `forum_blocks` (`ForumBlocks`); `deep_color_bound`
  (`DeepColorBound`), whether the base block's depth on EDID 1.4 bounds the deep colour of
  RGB, YCbCr 4:4:4 and 4:2:0, which it does not by default; and `ycbcr444_deep_color`
  (`Ycbcr444DeepColor`), whether 4:4:4 needs the HDMI VSDB's flag for it to go as deep as RGB,
  which it does by default.
- `SinkBuildWarning::DisplayIdPreferredDropped`, when the parser kept only some of the
  DisplayID timings marked preferred.
- `Inputs` and `RuleOptions` (both above). Besides those named elsewhere in this release,
  `RuleOptions` has these settings that 0.6.0 had not: `refresh_rate_scope` and
  `pixel_clock_scope` (`RangeLimitScope`), `ycbcr422_sink_rate` (`Ycbcr422SinkRate`),
  `ycbcr422_sd_interlaced` (`Ycbcr422SdInterlaced`), `ycbcr422_depth` (`Ycbcr422Depth`) and
  `dvi_frl` (`DviFrl`).
- `Limit`, `Support`, `UnknownLimits` and `SourceUnknownCheck`; `SourceCapabilities::unknown`
  and its `with_*` methods; `DscCapabilities::new`.
- `InterlaceCheck`, `StereoCheck`, `ScramblingCheck`, `SourceFormatCheck` and
  `AudioDeclaredCheck`.
- `Violation::NoTmdsRate`.
- `Warning::TimingEstimated`, on a configuration whose mode states no pixel clock: its
  rates were checked at an estimate. Where no estimate can be made, as for a mode with no
  refresh rate either, it carries `Warning::TimingUnknown` instead: its rates were not
  checked.
- `Warning::RefreshRateUnknown`, on a configuration whose mode states no refresh rate where
  the sink's refresh range would have applied to it: it was not held to the range.
- With the `serde` feature, `RuleOptions` and the types of its settings serialize, as do
  `SinkConversion`, `YcbcrFlagsRevision`, `ColorDepthSource`, `DeepColorBound` and
  `Ycbcr444DeepColor`; a field absent from the data of `RuleOptions`, `SinkConversion` or
  `SourceCapabilities` takes its default, which for a source's limit is unknown.

### Fixed

- **YCbCr 4:2:0 is no longer offered on every mode** of a sink that declares 4:2:0 deep color
  and lists no mode that takes it, where it could rank first. That includes a capability map
  naming no mode. `SinkCapabilities::from_display` leaves `color_capabilities.ycbcr420` empty
  and reports `SinkBuildWarning::Ycbcr420DepthsWithoutModes`.
- A `TaggedViolation` read back from serialized data has the name of its built-in rule, where
  0.6.0 gave `""`. Any other name reads as `"unknown"`, and a `rule` that is not text is an
  error.

## [0.6.0] - 2026-12-26

### Breaking changes

- **`TmdsClockCheck` is a struct with a setting**, not a unit struct. A check list that names
  it writes `TmdsClockCheck::new()` (the default) or
  `TmdsClockCheck::new().with_scdc(…)`.
- **The limits in `Violation::RefreshRateOutOfRange` are `Option<u16>`**, `None` for an end
  the sink does not declare, and `RangeRateComparison::contains` takes them the same way.
- **`RefreshRateCheck` has a second setting**, `inverted_range`, and is `#[non_exhaustive]`.
  A check list that wrote it as a struct literal writes `RefreshRateCheck::new()` with
  `with_comparison`.
- **A sink that declares only one end of its refresh range is held to that end.** The refresh
  rate check needed both, so a maximum with no minimum, or a minimum with no maximum, was not
  checked at all. Modes outside it, ones the sink lists among them, are now refused. piaf
  0.11 reports one end alone for a DisplayID 2.x range block (tag 25h) with a 0 for the
  other, and a piaf that reads a rate of 0 in the base block as no value does so there too.
  The message says `none` for the missing end.

### Added

- **`ScdcRequirement`** chooses whether `TmdsClockCheck` asks a sink for SCDC before allowing
  it more than 340 MHz: `NotRequired` (the default: the rate the sink states is its limit) or
  `Above340Mhz` (a sink whose HDMI Forum block does not declare SCDC and a rate is held to
  340 MHz).
- `Warning::RefreshRateRangeInverted`.
- **`InvertedRange`** chooses what `RefreshRateCheck` does with a range whose minimum is
  above its maximum: `NotApplied` (the default), `AsWritten` or `SixtyHz`.
- **`TmdsClockCheck::unstated_hdmi_tmds_mhz`** is the ceiling of an HDMI sink that states no
  maximum TMDS rate: `Some(340)` by default, `Some(300)` or `None` for no ceiling.
- **`TmdsRateChoice`** chooses which of a sink's two TMDS rates is its limit, the HDMI
  VSDB's or the HDMI Forum block's: `ForumWhereStated` (the default), `ForumAbove340Mhz`,
  `Nvidia` or `ForumIncludingZero`, each as a driver reads them.

### Fixed

- **A sink's TMDS limit is its HDMI Forum rate where it states one, else its HDMI VSDB
  value**, not the smaller of the two. A television stating 300 MHz in the VSDB and 600 MHz
  in the Forum block was refused 4K60 RGB. This also raises the limit where the Forum block
  declares no SCDC, and a Forum rate of 0 no longer holds a higher VSDB value to 340 MHz;
  `ScdcRequirement::Above340Mhz` holds both to 340 MHz.

  Accepting more changes the ranked list, and its first entry need not be 4K60 RGB: the
  default ranker prefers bit depth to colour format and refresh rate, so a sink with Deep
  Color can get 4K30 RGB at 12 bits, or 4K60 4:2:0 at 12 bits, first, at 445.5 MHz. A newly
  accepted mode larger than any accepted before also becomes the native size, which
  reorders the smaller ones.
- **An HDMI VSDB maximum TMDS clock of 0 is not a limit of 0 MHz.** It was taken as one,
  which refused every TMDS configuration. It now counts as no value.
- **An HDMI sink that states no maximum TMDS rate is held to 340 MHz.** With no value in the
  VSDB and no HDMI Forum block it had no limit, so higher rates were accepted; they are now
  refused. A sink with neither block is treated as before.
- **A compressed (DSC) configuration needs an FRL rate.** One over TMDS was accepted, and
  offered by the default pipeline where source and sink both declare DSC. It is now refused
  as `Violation::DscUnsupported`.
- **A refresh range with its minimum above its maximum is not applied.** Every mode with a
  refresh rate was refused, or all but those within the comparison's tolerance. An accepted
  configuration now carries `Warning::RefreshRateRangeInverted`.
  `InvertedRange::AsWritten` compares the two as written, as before.

### Internal

- Mutation testing (cargo-mutants) runs the shared workflow in `ashlar-display/.github`: on
  pull requests for the changed lines, weekly in full.

## [0.5.1] - 2026-12-21

### Internal

- The negotiate example uses piaf 0.11 and display-types 0.8.1.
- Coverage runs the shared steps in `ashlar-display/.github`, and the ratchet commit is signed.

## [0.5.0] - 2026-12-18

### Breaking changes

- **Requires display-types 0.8** (was 0.6). Also updates piaf to v0.10 in the example. This allows for support for providing provenance to each mode.
- **One candidate per mode, not per declaration.** A sink's mode list can declare one timing
  several times; `DefaultEnumerator` now groups those declarations with display-types'
  `group_modes` and yields each mode once, driving the entry with the most timing detail.
- **`DefaultEnumerator` is no longer a unit struct.** It holds the match rule and the order
  that picks the driven entry (`DefaultEnumerator::new(rule, order)`; `ExactTiming` and
  `DetailOrder` by default), so code that wrote it as a value writes
  `DefaultEnumerator::default()`.
- **`CandidateConfig` has a `declarations` field**, every declaration of its mode
  (`Declarations`). `CandidateConfig::new` sets it to the mode alone; its `serde` form gains
  the field.
- **The sink lists 4:2:0 by VIC.** `SinkCapabilities::ycbcr420_exclusive_modes` and
  `ycbcr420_capable_modes` are replaced by `ycbcr420_only_vics` and
  `ycbcr420_capable_vics` (`Vec<Vic>`).
- **`Violation::EncodingRestrictedToYCbCr420` carries the restricting VIC** (`{ vic }`).
- **The violation type is a parameter of the accepted output**, so the trace can hold typed
  violations: `NegotiatedConfig<W, V>`, `ReasoningTrace<V>` and `DecisionStep<V>`, `V`
  defaulting to `TaggedViolation<Violation>`, the default engine's. Code that names the
  types without `V` is unchanged, except that a `ReasoningTrace::new()` or `default()`
  whose type nothing else fixes now needs an annotation.
- **`ConfigRanker::rank` is generic over the violation type** (`fn rank<V>(…)`), so a ranker
  works with any engine; a custom ranker adds the parameter to its signature. The trait is
  no longer usable as `dyn ConfigRanker`.

### Added

- **`NegotiatedConfig::sources`**: the sources of the mode's declarations that permit the
  configuration, so a caller picking a VIC to send picks one that is valid for its color
  format.
- **Trace steps for grouping**: `DecisionStep::Grouped` (the match rule, the order and the
  number of declarations) and `DecisionStep::DeclarationLeftOut` (a declaration that does
  not permit the configuration, with its violations). `CandidateEnumerator::grouping`
  reports the rule and order; it returns `None` unless an enumerator says otherwise.
- **`RejectedConfig::sources`**: the sources of every declaration of the rejected mode.
- **`Violation` is `Clone`.**
- **`SinkBuildWarning::ContradictoryYcbcr420`**: a VIC the sink lists both as a normal Short
  Video Descriptor and in the Y420 Video Data Block, taken as 4:2:0-only.

### Fixed

- **A reserved Short Video Descriptor byte is not read as a VIC.** A parser keeps an entry
  in `vics` and `y420_vics` for a byte that names no VIC, for its position. Such entries are
  in neither YCbCr 4:2:0 VIC list and raise no `ContradictoryYcbcr420`, and a 4:2:0 list
  holding only them adds no 4:2:0 support.
- **`serde` builds without `std`**: the `serde` feature pulled in `serde`'s standard
  library support, so `alloc,serde` and `serde` did not build for a target without one.
- **The documentation builds without `alloc`**: links to items that need it are plain
  text there.
- **4:2:0 restrictions and support reach every declaration of a mode.** Both were matched by
  whole-`VideoMode` equality, so a detailed timing descriptor repeating a VIC lost YCbCr
  4:2:0, or was offered in RGB and YCbCr 4:4:4 on a sink that takes the timing only in
  4:2:0 (no picture). A declaration now takes the facts of the VIC it names, or else of the
  lowest VIC the sink lists with its timing (the 1000/1001 rate included, sync polarities
  ignored), and a colour format is offered if any declaration of the mode permits it.
  Beside a driven mode that has a timing, a declaration without one decides nothing.
- **A mode's `y420` flag is read**: such a mode is offered in YCbCr 4:2:0, with or without
  the CTA 4:2:0 blocks.
- **`TaggedViolation`, and so `RejectedConfig`, deserializes from borrowed input** (a local
  string, a reader); it required `'static` input.
- **A Capability Map with no bitmap offers every Short Video Descriptor's mode in YCbCr
  4:2:0**; it was read as no map, and offered none.

### Internal

- Coverage runs in its own `coverage.yml`.
- Release Tag and Publish use the shared workflows from `ashlar-display/.github`. Release
  Tag waits for CI and coverage; publish runs `ci.yml` itself on the release tag and refuses
  a git dependency. Releases verify with `gh attestation verify` as before.
- **Release Prep calls the shared workflow in `ashlar-display/.github`** (pinned to v1.0.0),
  which the crates keep in one place. Besides `cargo semver-checks`, it finds breaking changes
  that the check cannot see: a public dependency whose requirement no longer accepts a release
  the last one accepted, and a `### Breaking changes` heading under `[Unreleased]`; either one
  makes the release at least minor. A requested minor bump is no longer refused for a breaking
  change, and the checkout keeps no git credentials while the crate builds.

## [0.4.0] - 2026-11-29

### Breaking changes

- **Requires display-types 0.6** (was 0.5). concordance's API takes and returns
  display-types' `VideoMode` (`SupportedModes`, the enumerator, `Rejection::mode`), so a
  crate that uses both moves to display-types 0.6 with concordance 0.4. `VideoMode::interlaced`
  is replaced by `scan`; the ranker and the examples read `is_interlaced()`.
- **`RefreshRateCheck` is a struct with a `comparison`**, not a unit struct, and rounds the
  rate to the nearest hertz by default. Exact rates (a DTD's 144.028 Hz) are within limits
  written in whole hertz (60–144 Hz) as Linux compares them, and DMT 0x0F, now 87 Hz, passes
  typical range limits. A check list that names `RefreshRateCheck` writes
  `RefreshRateCheck::new()` (the default comparison) or
  `RefreshRateCheck::new().with_comparison(…)`.

### Added

- **`RangeRateComparison`** chooses how `RefreshRateCheck` compares a mode's refresh rate
  with the sink's range limits: `RoundedHz` (the default: the rate rounded to the nearest
  hertz, as Linux DRM and edid-decode compare it), `OnePercent` (the exact rate within 1 % of
  the limits, as the X server and NVIDIA do) or `TruncatedHz` (as fbdev does).
- **docs.rs marks the items that need a feature** (`alloc`, `std`, `serde`) with the
  `doc_cfg` badge, enabled only in docs.rs builds.

### Changed

- **`RefreshRateOutOfRange`'s message prints the rate in hertz with three decimals** (it
  printed an exact rate as a reduced fraction, `36007/250`).
- **A DTD 1080i mode has the frame's height (1080)**, so it no longer takes the SD-lines audio
  layout assumption in `FrlCapacityInput`, and the ranker counts its full area. An interlaced
  mode's `v_border` counts per field, so `v_active` adds four borders to the height for an
  interlaced mode, two for a progressive one.
- **More interlaced candidates pass**: interlaced DTDs now match their VICs and pass the
  range checks at their field rate.
- **The README's Ashlar block links the stack's crate list** instead of naming every crate,
  so it no longer goes stale on crates.io when a crate is added.

### Fixed

- **The custom rule example in the crate documentation compiles without `alloc`**: it uses
  `NegotiatorBuilder`, which needs `alloc`, so `cargo test --no-default-features` failed on
  it; it is now compiled only where that type exists.
- **The README's examples compile against the current API.** The ranked pipeline example
  printed `mode.refresh_rate` with `{}`, but it is an `Option<RefreshRate>`.

### Internal

- **The negotiate example uses piaf 0.8 and display-types 0.6**, the releases that carry the
  interlaced convention.
- **The README's Rust examples run as doctests** (`ReadmeDoctests` in `lib.rs`, compiled
  only for `cargo test`), against a hidden sink that takes 4K60 RGB at 8 bpc: the probe
  example runs once with it and once with a sink that declares nothing, so both arms run,
  and hidden asserts check the outcomes and the ranked pipeline's one configuration. The
  examples that need `alloc` run only with it. That is how the error above was found.
- **The tests pass `clippy --all-targets`**: struct update syntax instead of assigning fields
  after `Default::default()`, `slice::from_ref` instead of a cloned one-element slice, and
  `#[expect]` with a reason where a lint does not fit (the test of the hand-written
  `Clone`, a ranking-test helper with one argument per field).
- **Tests for the paths Rust 1.100 counts as uncovered**: a cable TMDS limit of 0 is no
  limit (as for the source); under the performance and power saving policies, configs
  equal on every quality criterion fall through to the progressive-before-interlaced
  tiebreak; a warning other than an FRL capacity warning does not deprioritize a config.
  Rust 1.100 counts the same code's lines differently from 1.99 (1592 lines instead of
  1624, measured from a clean `target/`), which put line coverage below the baseline
  (98.87% against 99.08%) without a code change; with these it is 99.12%.
- **The published `.crate` holds only what the crate needs**: `include` in `Cargo.toml`
  limits it to the sources, `doc/`, the README, changelog and license; it also shipped the
  CI workflows, Dependabot configuration, coverage baseline, `.gitignore`, `CONTRIBUTING.md` and the tests.
- **The documentation is built as docs.rs builds it, weekly**: `docs.yml` runs
  `cargo doc --all-features` with nightly and `--cfg docsrs` (and `-D warnings`), so a
  nightly change to the `doc_cfg` feature badges shows up before it breaks a docs.rs build.
- **CI runs with a read-only token by default**: `ci.yml` sets `permissions: contents: read`;
  the coverage job keeps the write permissions it needs to open its ratchet PR. The test job
  ran with the repository's default token permissions.
- **CI's test job does not keep the checkout's git credentials** (`persist-credentials:
  false`); it never pushes. The coverage job keeps them to push its ratchet branch.
- **CI fails on `main` when `Cargo.toml` has a `[patch]` section**: `cargo package` drops
  it, so a release built with one would not build from crates.io.
- **Clippy lints the tests too, in every feature set**: `--all-targets`, once each with the
  default features, none, `alloc` only and `serde`, in CI and in the publish workflow's
  `verify` job; it linted only the library with the default features.
- **rustdoc runs with every feature and `-D warnings`**, as docs.rs builds, in CI and in
  the publish workflow's `verify` job: `-D missing_docs` alone let broken intra-doc links
  through, and the `serde` items were not checked.
- **The tests run in every feature set**: also with `alloc` only and with no default
  features, in CI and in the publish workflow's `verify` job; those builds were only
  compiled, which is how the custom rule example's failure went unnoticed.
- **The `no_std` builds target a bare-metal target** (`thumbv7em-none-eabi`), in CI and in
  the publish workflow's `verify` job; on the host, `std` was still there for a dependency
  that pulls it in, so the builds did not show that the crate needs none.
- **The MSRV is checked**: an `MSRV` job in CI and in the publish workflow (which waits for
  it) runs the tests in every feature set and the bare-metal builds on the `rust-version`
  from `Cargo.toml` (1.85) with `cargo msrv verify`; the crate declared it, and nothing
  checked it.
- **`doc/setup.md` lists the checks CI runs**: clippy and the tests in every feature set,
  rustdoc with every feature, the bare-metal `no_std` builds and the MSRV check.
- **`doc/testing.md` describes the feature sets** CI runs the tests in, and how the
  README's and the crate documentation's examples are compiled as doctests.
- **`CONTRIBUTING.md` matches the CI checks**: clippy over all targets, rustdoc with
  `-D warnings`, every feature set, the bare-metal builds and the MSRV.
- **The coverage job's cache is keyed on the Rust version** as well as `Cargo.lock`, so a
  `target/` built by an older Rust is not restored: `cargo llvm-cov clean --workspace`
  leaves its instrumented binaries behind, and the report would count their lines as
  uncovered (it did so in other Ashlar crates after the update to Rust 1.100).
- **The publish workflow's `verify` job fails on a `[patch]` section** too, as `ci.yml`
  does on `main`: the release does not wait for `main`'s CI.
- **`CONTRIBUTING.md` states the provenance rule** for claims about HDMI behaviour (two
  independent public implementations, cited), and gives the coverage tolerance as 0.1
  percentage points, as CI checks it, not 0.1%.
- **The coverage job runs cargo with `--locked`**, as the other jobs do, so it measures
  the build the tests ran; `doc/setup.md`'s commands match.
- **The negotiate example is format-checked and linted**, in CI and in the publish
  workflow's `verify` job; as its own workspace, the root `cargo fmt` and `clippy` did not
  reach it.
- **`doc/setup.md` describes the negotiate example** and when to refresh its lock file, and
  the README has a `no_std` builds section.
- **The MSRV job shows why it failed**: `cargo msrv verify` runs without
  `--output-format minimal`, which printed only `true` or `false` and dropped the compiler
  error.
- **`doc/setup.md` lists the negotiate example's format and lint checks** with the others,
  and installs the cargo-msrv version CI pins (0.19.6).
- **`doc/setup.md` says to measure the coverage baseline with the Rust version CI uses**:
  Rust versions count lines differently, so a baseline measured with another version can
  fail CI without a change in coverage.

## [0.3.0] - 2026-10-30

### Breaking changes

- **Requires display-types 0.5.** concordance's public types (`VideoMode` and the colour
  and audio types in `SinkCapabilities`, `CandidateConfig` and `NegotiatedConfig`) are
  display-types', so callers move to 0.5 with it. The FRL capacity check reads
  `VideoMode::h_blank`, and `sink_capabilities_from_display` reads 0.5's
  `HdmiAudioBlock` (stream count and 3D audio).
- **Constraint check results have private storage and the same type in every build.**
  `CheckResult<W, V>` is now `Result<Warnings<W>, Violations<V>>` (it was
  `Result<Vec<W>, Vec<V>>` with alloc and `Result<[Option<W>; MAX_WARNINGS], V>`
  without). `Warnings` and `Violations` offer `iter`, `len`, `push` and `dropped` in every
  build, `Violations` also `first`, `is_complete` and `stopped_early`, and with alloc
  `into_vec`. Without alloc, warnings beyond `MAX_WARNINGS` are counted in
  `Warnings::dropped` instead of lost, and the default engine marks a rejection
  `stopped_early` (it stops at the first violation). Custom engines construct their
  results with `Warnings::new`/`Violations::new`. The no-alloc result `is_config_viable`
  returns by value is 144 bytes (8 warnings of 16 bytes and the counters).
- **`ConstraintRule` takes a warning type and reports warnings:
  `ConstraintRule<V, W = Warning>` with a required `warnings` method** (an empty body for
  a rule with nothing to report). Every rule implementation must add it; a rule that wraps
  another must forward it, which the requirement makes impossible to forget.
  `TaggingAdapter` and both `Layered` forms forward warnings.
- **`Layered<E, R>` requires `R: ConstraintRule<E::Violation, E::Warning>`**, and
  `with_extra_rule` requires its rule to be one for the engine's warning type (`W =
  E::Warning`; the built-in `Warning` for the default engine). Generic code bounding
  `R: ConstraintRule<E::Violation>` must add `E::Warning`. A rule for the built-in
  `Warning` no longer combines with an engine that has its own warning type: implement it
  for that type.
- **The default engine rejects FRL rates too slow for the timing** (`FrlCapacityCheck`,
  last in `DEFAULT_CHECKS`). Configurations accepted before can now be rejected.

### Added

- **`frl` module: FRL capacity.** `frl_capacity` decides whether an HDMI 2.1 FRL rate can
  carry an uncompressed timing: audio in the blanking, borrowing from the blanking (at most
  400 tribytes), and the line's characters with the link overhead. It follows the public
  implementations (amdgpu's `dml1_frl_cap_chk`, i915's FRL DFM). Where they disagree and neither is visibly wrong, the point is an
  `Assumptions` flag; every combination is evaluated, and the `FrlCapacityReport` gives the
  strict and permissive evaluations, a `Fits`/`Marginal`/`Exceeded` verdict and the
  deciding assumptions. Exact integer arithmetic, `no_std`, no allocation.
- **Audio for the FRL capacity check.** `FrlAudio` borrows the audio loads to count (none,
  a bound such as the sink's, or what the source may send); `AudioLoad::from_descriptor`
  maps a Short Audio Descriptor to the heaviest load a source may send for it (IEC 61937
  rates: E-AC-3 at four times the declared rate, as High Bit Rate audio above 192 kHz;
  TrueHD and DTS-HD as High Bit Rate audio whatever the declared rate). One Bit Audio,
  DST, extended and reserved formats have no corroborated packet model and are
  `UnmodelledAudio`, as are HDMI Multi-Stream Audio and HDMI 3D Audio. `SinkCapabilities`
  gains `audio_loads: Option<Vec<AudioLoad>>` (`None` = unknown, the default and what
  deserializing older data gives; `sink_capabilities_from_display` fills it from the CTA
  Audio Data Block and the basic audio flag), `unmodelled_audio`, and `frl_audio()`
  (alloc only); `SinkBuildWarning` gains `AudioDescriptorWithoutSampleRate`. Unknown audio
  (`None`, or a bare `no_std` build) is reported as `FrlUnverified::AudioUnknown`, never
  counted as none; `frl_capacity` takes a caller's own loads directly.
- **`FrlCapacityCheck`** in the default rules: rejects with
  `Violation::FrlCapacityExceeded` only when the timing fits under no reading; accepts
  with `Warning::FrlCapacityMarginal` (naming the deciding assumptions) when it fits under
  some, and with `Warning::FrlCapacityUnverified` when the capacity cannot be checked, or
  not fully (no blanking or pixel clock, DSC, an unmodelled audio format, or no audio data
  without alloc), each with its `FrlUnverified` reason. The
  violation and the marginal warning carry the shortfall (and the deciding assumptions);
  `FrlCapacityCheck::report` gives the full report for a candidate.
- **A settled DTD border reading is not an assumption.** `FrlCapacityInput` gains
  `dtd_border_reading` (with `with_dtd_border_reading`), which `from_mode` takes from
  `VideoMode::dtd_border_reading` (display-types 0.5; piaf sets it when its caller fixes
  the reading with `DtdBorderPolicy::Fixed`). When it is `Some`, `h_blank` already follows
  that reading, so `DTD_BORDER_READING` does not apply and the borders are not counted a
  second time; the verdict rests on the one reading.
- **`NegotiationPolicy::frl_marginal` and `frl_unverified`** (`FrlCandidateHandling::Keep`
  or `Deprioritize`): the default ranker puts deprioritized FRL candidates after every
  configuration without such a warning (right after the DSC penalty) and records it in
  their trace. All presets deprioritize marginal candidates and keep unverified ones.
  There is no option to drop them: accepted candidates are never discarded silently;
  filter on the warnings instead.

### Changed

- **Part of Ashlar** — the README now opens with a block naming the
  [Ashlar](https://ashlar-display.org) stack and linking the other crates in it. Keywords
  are aligned across the stack, with `ashlar` and `hdmi` on every crate; `ashlar` is added,
  `no_std` is now spelled `no-std`, `embedded` is dropped in favour of more specific
  keywords. Categories: `parser-implementations` is replaced by `no-std` and
  `no-std::no-alloc` (concordance negotiates; it does not parse). The crate's `homepage` is
  now the Ashlar website.

- `doc/roadmap.md` drops its "Shipped" section, a stale copy of what this changelog
  records; the roadmap lists only what is planned.
- **Moved to the `ashlar-display` organization** — the repository is now
  `ashlar-display/concordance` (the old URLs redirect), and `repository` points there.
  Releases are attested and published from the new repository; 0.2.0, attested before the
  move, verifies with `--owner DracoWhitefire --signer-repo DracoWhitefire/concordance`
  (see "Verifying releases" in the README). The code of conduct is now the organization's,
  shared by every Ashlar repository; the repository's own copy is removed.

## [0.2.0] - 2026-10-18

### Added

- **SLSA Build Level 2 provenance** — release artifacts are attested via
  `actions/attest-build-provenance` and verified with
  `gh attestation verify <file> --repo DracoWhitefire/concordance`.

### Changed

- **`display-types` updated to 0.4** — tracks DisplayID 2.x support added in `piaf` 0.4.1.

### Fixed

- **TMDS clock check overflow** — `TmdsClockCheck` multiplied the pixel clock by the
  deep-color factor in `u32`. A sink-supplied pixel clock above ~537 GHz (reachable from
  EDID via the clock estimate for a large CTA Type X timing) panicked with overflow checks enabled and wrapped
  to a small value otherwise, letting an impossible TMDS mode pass. The rate is now
  computed in `u64`.

### Internal

- Fixed coverage ratchet CI: added `LC_NUMERIC=C` to the baseline `printf` to prevent
  locale-dependent decimal separators from corrupting `.coverage-baseline` on non-C locales.
- **The `negotiate` example builds again, and CI builds it** — it took piaf from a path
  outside the repository and display-types 0.3, and its lock file was stale; it now uses
  piaf 0.4.1 from crates.io and display-types 0.4, prints a mode's refresh rate as "-" when
  there is none (display-types 0.4 made it optional), and CI and the publish workflow
  build it with `--locked`.
- **Publishing uses crates.io trusted publishing** — `publish.yml` obtains a short-lived
  token through OIDC (`rust-lang/crates-io-auth-action`, revoked at the end of the job, and
  short-lived regardless) instead of the long-lived `CARGO_REGISTRY_TOKEN` secret. The
  upload job runs in the `release` environment, which only `v*` tags can deploy to and
  which requires a maintainer's approval. Quality gates moved to a separate `verify` job,
  so no dependency build scripts run and no cache is restored where publishing credentials
  exist. The attested `.crate` is kept as a separate copy; after upload the job fails if
  crates.io's checksum differs from it, and that same copy is attached to the GitHub
  release. Re-running a partially failed publish reuses an existing GitHub release.
  `publish.yml` refuses tags that do not match the `Cargo.toml` version, and gains a
  `workflow_dispatch` trigger for `release-tag` (tags pushed with `GITHUB_TOKEN` start no
  push-triggered workflows); dispatches against a non-tag ref are skipped.
- **Release summary before approval** — `publish.yml` gains a `summary` job that shows the
  crate, version and commit, changes since the previous published release (ignoring
  pre-release or malformed tags, and flagging a baseline that is not on crates.io), changes
  to workflow, toolchain and build configuration, manifest changes, the changelog section,
  and the `.crate` sha256 with a command to reproduce it, on the run page while the publish
  job waits for approval. The publish job refuses to attest a package whose sha256 differs
  from the reviewed one.
- **Release workflows** — `release-prep` picks the version bump with `cargo-semver-checks`
  (`auto`, or checks an explicit bump), stamps the changelog, refreshes `Cargo.lock` and
  `examples/negotiate/Cargo.lock` and opens a `Release vX.Y.Z` PR. `release-tag` checks that
  CI passed on `develop` (and says so when the run has not finished yet), promotes
  `develop` to `main` through a `release-promote/v*` branch and PR, fails if that merge
  fails, tags only when `main` holds exactly the promoted tree, and dispatches
  `publish.yml` for the tag; it also accepts a squash-merged release commit
  (`Release vX.Y.Z (#N)`). Both fail when started from a branch other than `develop`.
  Releases were previously tagged by hand. The version bumped on `develop` ahead of a
  release (0.2.0) is back at the published 0.1.0, so release-prep stamps it.
- **No CI run on promotion PRs** — CI no longer runs on pull requests into `main`. The only
  ones are `release-tag`'s `release-promote/*` PRs, whose content already passed CI on
  `develop`; opened by `github-actions[bot]`, their runs would be held for approval and
  listed as `action_required` or failed.
- **Supply-chain hardening for CI** — every third-party action is pinned to a commit SHA
  of a release tag, with `dependabot.yml` keeping the pins and both `Cargo.lock`s (the
  crate's and the `negotiate` example's) current (lockfile-only: version requirements stay
  a deliberate choice). The Rust toolchain itself still follows `stable`.
  `cargo-semver-checks` and `cargo-llvm-cov` are installed as checksum-verified prebuilt
  binaries by the pinned `install-action`. The security audit also runs weekly, with
  read-only repository permissions.
- **README documents release provenance** — a badge shows whether crates.io requires trusted
  publishing for this crate, and "Verifying releases" now states that 0.1.0 was uploaded
  with an API token, without provenance or a GitHub release (it claimed every release was
  attested), that later releases are attested and use trusted publishing, and how to look
  up a version's publishing details on crates.io.

## [0.1.0]

Initial release.

### Added

- Three-stage negotiation pipeline: enumerate candidates, check constraints, rank results
- `is_config_viable` — no-alloc constraint probe for firmware and embedded targets
- `NegotiatorBuilder` — ranked pipeline for `alloc`/`std` targets
- `DefaultConstraintEngine` — HDMI 2.1 constraint checks
- `DefaultEnumerator` and `SliceEnumerator` — Cartesian product candidate generation
- `DefaultRanker` with `NegotiationPolicy` presets (`BestQuality`, `BestPerformance`,
  `PowerSaving`)
- `ReasoningTrace` — per-config audit log of constraint decisions and ranking criteria
- `ConstraintRule` trait and `Layered` combinator for additive rule injection
- `sink_capabilities_from_display` — bridge from `DisplayCapabilities` (piaf) to
  `SinkCapabilities`
- `CableCapabilities::unconstrained()` — optimistic fallback for callers without cable
  information
- `serde` feature flag: `Serialize`/`Deserialize` on all public types
- `no_std` support at all three resource tiers (no-alloc, alloc, std)

### Internal

- Coverage ratchet: CI measures line coverage across the `std` and `std + serde` feature
  sets using `cargo-llvm-cov`. The baseline is stored in `.coverage-baseline`; CI fails if
  coverage drops more than 0.1% below it. On pushes to `main` or `develop`, coverage
  improvements are committed automatically via a `ci/coverage-ratchet` PR.
