//! Pipeline builder for wiring together the four negotiation components.

#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::vec;
#[cfg(any(feature = "alloc", feature = "std"))]
use alloc::vec::Vec;

#[cfg(any(feature = "alloc", feature = "std"))]
use core::ops::ControlFlow;

use display_types::VideoMode;

#[cfg(any(feature = "alloc", feature = "std"))]
use crate::checked_mode::Driven;
use crate::checked_mode::for_one_mode;
use crate::diagnostic::ConfigWarning;
use crate::engine::rule::{ConstraintRule, Layered, TaggingAdapter};
use crate::engine::{CheckResult, ConstraintEngine, DefaultConstraintEngine, Violations, Warnings};
use crate::enumerator::{CandidateEnumerator, DefaultEnumerator};
use crate::output::config::NegotiatedConfig;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::output::negotiation::Negotiation;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::output::rejection::RejectedConfig;
use crate::output::sources::PermittingSources;
use crate::output::trace::{DecisionStep, ReasoningTrace};
use crate::output::warning::TaggedViolation;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::output::warning::Warning;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::types::slot::VicPair;

/// Return type of [`NegotiatorBuilder::negotiate_with_log`].
#[cfg(any(feature = "alloc", feature = "std"))]
pub type NegotiationLog<W, V> = (Negotiation<W, V>, Vec<RejectedConfig<V>>);
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::ranker::order;
use crate::ranker::policy::NegotiationPolicy;
use crate::ranker::{ConfigRanker, DefaultRanker};
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::resolver::allows;
use crate::resolver::{ConfigResolver, DefaultResolver, Derived, Recorder};
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::types::SignalRequest;
use crate::types::{CandidateConfig, Declarations, Inputs};
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::types::{ModeSlot, SinkCapabilities};

#[cfg(any(feature = "alloc", feature = "std"))]
mod tally;
#[cfg(any(feature = "alloc", feature = "std"))]
use tally::Tally;

/// An accepted candidate's warnings, and the request its resolver reads.
#[cfg(any(feature = "alloc", feature = "std"))]
type Judged<W, V> = Result<(Warnings<W>, SignalRequest), Violations<V>>;

/// Wires the four pipeline components together and drives the negotiation run.
///
/// Default implementations are used for any slot not explicitly configured.
/// Callers can substitute any component without forking the crate.
///
/// # Example
///
/// ```
/// # #[cfg(feature = "alloc")] {
/// # use concordance::{CableCapabilities, Inputs, NegotiatorBuilder, SinkCapabilities, SinkModes, SourceCapabilities};
/// # use display_types::SinkInterface;
/// # let sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::default());
/// # let source = SourceCapabilities::default();
/// # let cable = CableCapabilities::default();
/// let configs = NegotiatorBuilder::default()
///     .negotiate(Inputs::new(&sink, &source, &cable)).configs;
/// # }
/// ```
pub struct NegotiatorBuilder<
    E = DefaultConstraintEngine,
    En = DefaultEnumerator,
    R = DefaultRanker,
    Re = DefaultResolver,
> {
    engine: E,
    enumerator: En,
    ranker: R,
    resolver: Re,
    policy: NegotiationPolicy,
}

impl Default for NegotiatorBuilder {
    fn default() -> Self {
        Self {
            engine: DefaultConstraintEngine::default(),
            enumerator: DefaultEnumerator::default(),
            ranker: DefaultRanker,
            resolver: DefaultResolver::new(),
            policy: NegotiationPolicy::default(),
        }
    }
}

impl<E, En, R, Re> NegotiatorBuilder<E, En, R, Re> {
    /// Overrides the constraint engine.
    pub fn with_engine<E2: ConstraintEngine>(self, engine: E2) -> NegotiatorBuilder<E2, En, R, Re> {
        NegotiatorBuilder {
            engine,
            enumerator: self.enumerator,
            ranker: self.ranker,
            resolver: self.resolver,
            policy: self.policy,
        }
    }

    /// Overrides the candidate enumerator.
    pub fn with_enumerator<En2: CandidateEnumerator>(
        self,
        enumerator: En2,
    ) -> NegotiatorBuilder<E, En2, R, Re> {
        NegotiatorBuilder {
            engine: self.engine,
            enumerator,
            ranker: self.ranker,
            resolver: self.resolver,
            policy: self.policy,
        }
    }

    /// Overrides the configuration ranker.
    pub fn with_ranker<R2: ConfigRanker>(self, ranker: R2) -> NegotiatorBuilder<E, En, R2, Re> {
        NegotiatorBuilder {
            engine: self.engine,
            enumerator: self.enumerator,
            ranker,
            resolver: self.resolver,
            policy: self.policy,
        }
    }

    /// Overrides the resolver, which works out what is not enumerated. Its warnings are the
    /// engine's: with an engine whose warnings are its own,
    /// [`DefaultResolver::new`] gives the built-in resolver for that type.
    pub fn with_resolver<Re2: ConfigResolver>(
        self,
        resolver: Re2,
    ) -> NegotiatorBuilder<E, En, R, Re2> {
        NegotiatorBuilder {
            engine: self.engine,
            enumerator: self.enumerator,
            ranker: self.ranker,
            resolver,
            policy: self.policy,
        }
    }

    /// Appends an extra constraint rule to the engine without replacing it.
    ///
    /// The rule returns `Option<V>` (the inner violation type); it is automatically
    /// wrapped in [`TaggedViolation`] with the rule's
    /// [`display_name`][crate::engine::rule::ConstraintRule::display_name] when a
    /// violation is emitted.
    ///
    /// The rule is evaluated after all built-in checks. In alloc mode,
    /// violations from both the base engine and the extra rule are collected;
    /// in no-alloc mode the engine short-circuits on the first failure, so
    /// the extra rule is only reached if all built-in checks pass.
    pub fn with_extra_rule<X, InnerV>(
        self,
        rule: X,
    ) -> NegotiatorBuilder<Layered<E, TaggingAdapter<X>>, En, R, Re>
    where
        E: ConstraintEngine<Violation = TaggedViolation<InnerV>>,
        X: ConstraintRule<InnerV, E::Warning>,
        InnerV: crate::diagnostic::Diagnostic + 'static,
    {
        NegotiatorBuilder {
            engine: Layered::new(self.engine, TaggingAdapter(rule)),
            enumerator: self.enumerator,
            ranker: self.ranker,
            resolver: self.resolver,
            policy: self.policy,
        }
    }

    /// Overrides the negotiation policy.
    pub fn with_policy(mut self, policy: NegotiationPolicy) -> Self {
        self.policy = policy;
        self
    }
}

/// The warnings and the trace of a configuration, for the resolver to add to.
struct Record<'a, W, V> {
    warnings: Warnings<W>,
    trace: &'a mut ReasoningTrace<V>,
}

impl<W: ConfigWarning, V> Recorder<W> for Record<'_, W, V> {
    fn warn(&mut self, warning: W) {
        self.warnings.push(warning);
    }

    fn derived(&mut self, step: Derived) {
        self.trace.push(DecisionStep::Derived(step));
    }
}

/// The sink's entries among `declarations`: none for a mode it does not list.
fn listed<'s, 'a: 's>(
    declarations: &'s Declarations<'a>,
) -> impl Iterator<Item = &'a VideoMode> + 's {
    let is_listed = declarations.is_listed();
    declarations.iter().filter(move |_| is_listed)
}

impl<E, En, R, Re> NegotiatorBuilder<E, En, R, Re>
where
    E: ConstraintEngine,
    En: CandidateEnumerator + Sync,
    Re: ConfigResolver<Warning = E::Warning>,
{
    /// Judges one candidate by this negotiator's rules and grouping rule, without completing
    /// it: [`resolve`][Self::resolve] without the configuration.
    ///
    /// The candidate is prepared as a negotiation prepares one, against `inputs.sink`'s
    /// list, whatever `candidate` holds in
    /// [`declarations`][CandidateConfig::declarations]; the enumerator's own list, where it
    /// has one, plays no part. Where `inputs.request` asks for no picture aspect, the one
    /// `candidate.mode` states is asked for.
    ///
    /// # Errors
    ///
    /// The violations of a rejected candidate.
    pub fn check(
        &self,
        inputs: Inputs<'_>,
        candidate: &CandidateConfig<'_>,
    ) -> CheckResult<E::Warning, E::Violation> {
        let enumerator = &self.enumerator;
        let one_mode = |a: &VideoMode, b: &VideoMode| enumerator.one_mode(a, b);
        for_one_mode(inputs, candidate, &one_mode, |inputs, candidate| {
            self.engine.check(inputs, candidate)
        })
    }

    /// Judges one candidate and, where it is viable, completes it as a negotiation does: the
    /// resolver's values and warnings, the declarations that permit it and the trace. A caller
    /// with a list and an order of its own gets each configuration from here.
    ///
    /// The candidate is prepared as for [`check`][Self::check], and the configuration's mode
    /// is the one that was checked. Against a negotiation of the same inputs, two things
    /// differ, both because the request and the mode are this one candidate's: the picture
    /// aspect `candidate.mode` states is asked for where the request has none, and a requested
    /// pixel repetition is carried also where the mode's VIC does not allow it, with a
    /// warning.
    ///
    /// No ranker takes part, so the trace has none of a ranker's steps.
    ///
    /// `candidate.mode` is a mode as the sink or the caller lists it. The mode of a
    /// configuration that was already resolved no longer shows how it was widened, and the
    /// aspect it holds counts as asked for. To get the same values from it, state them in the
    /// request
    /// ([`SignalRequest::pixel_repetition`][crate::SignalRequest::pixel_repetition],
    /// [`picture_aspect`][crate::SignalRequest::picture_aspect]).
    ///
    /// # Errors
    ///
    /// The violations of a rejected candidate.
    // The two halves are the types a caller names; an alias would add a name to the API.
    #[allow(clippy::type_complexity)]
    pub fn resolve(
        &self,
        inputs: Inputs<'_>,
        candidate: &CandidateConfig<'_>,
    ) -> Result<NegotiatedConfig<E::Warning, E::Violation>, Violations<E::Violation>> {
        let enumerator = &self.enumerator;
        let one_mode = |a: &VideoMode, b: &VideoMode| enumerator.one_mode(a, b);
        for_one_mode(inputs, candidate, &one_mode, |inputs, candidate| {
            let warnings = self.engine.check(inputs, candidate)?;
            Ok(self.complete(inputs, inputs, candidate, warnings))
        })
    }

    #[cfg(any(feature = "alloc", feature = "std"))]
    /// Calls `visit` with each candidate of `inputs`, prepared as it is checked, and its
    /// place in the enumeration, until `visit` says to stop. `slots` are those the enumerator
    /// filled for the sink's list.
    fn walk(
        &self,
        inputs: Inputs<'_>,
        slots: &[ModeSlot],
        mut visit: impl FnMut(usize, &CandidateConfig<'_>) -> ControlFlow<()>,
    ) {
        let modes = inputs.sink.modes;
        let enumerator = &self.enumerator;
        let one_mode = |a: &VideoMode, b: &VideoMode| enumerator.one_mode(a, b);
        let mut candidates = self.enumerator.enumerate(inputs, slots).peekable();
        let mut position = 0;
        // An enumerator yields a mode's candidates together, so the mode that is checked and
        // its declarations are worked out once for each run of them.
        while let Some(first) = candidates.next() {
            let mode = first.mode;
            let driven = Driven::of(modes, Some(slots), mode, &one_mode);
            let prepared = driven.prepare(modes, Some(slots), mode, &one_mode);
            let mut next = Some(first);
            while let Some(candidate) = next {
                if visit(position, &prepared.apply(&candidate)).is_break() {
                    return;
                }
                position += 1;
                next = candidates.next_if(|candidate| core::ptr::eq(candidate.mode, mode));
            }
        }
    }

    /// The engine's verdict on `config`, a prepared candidate, with the request its resolver
    /// reads.
    #[cfg(any(feature = "alloc", feature = "std"))]
    fn judge(
        &self,
        inputs: Inputs<'_>,
        config: &CandidateConfig<'_>,
    ) -> Judged<E::Warning, E::Violation>
    where
        E::Warning: From<Warning>,
    {
        let mut warnings = self.engine.check(inputs, config)?;
        // One request stands for every mode: a repetition applies to the modes whose VIC
        // allows it, and the resolver does not see it for the others.
        let mut request = *inputs.request;
        let vic35 = inputs.rules.repetition_vic35;
        let refused = request
            .pixel_repetition
            .filter(|&repetition| !allows(VicPair::of(config.mode).vic(), repetition, vic35));
        if let Some(repetition) = refused {
            request.pixel_repetition = None;
            warnings.push(Warning::RepetitionNotAllowed { repetition }.into());
        }
        Ok((warnings, request))
    }

    /// The declarations of `config`, an accepted candidate, that the engine also accepts on
    /// their own; each other declaration is pushed to `trace` with why not. A declaration
    /// that says nothing about the driven signal is taken without a check. For a mode the sink
    /// does not list, the mode itself.
    fn permitting<'c>(
        &self,
        inputs: Inputs<'_>,
        config: &CandidateConfig<'c>,
        trace: &mut ReasoningTrace<E::Violation>,
    ) -> Declarations<'c> {
        if !config.declarations.is_listed() {
            return config.declarations;
        }
        // A candidate with one declaration has been checked already.
        let several = config.declarations.iter().nth(1).is_some();
        let mut mask = 0u128;
        for (position, declaration) in config.declarations.iter().enumerate() {
            let checked = (several && config.describes_signal(declaration)).then(|| {
                let mut alone = config.clone();
                alone.declarations = Declarations::of(declaration);
                self.engine.check(inputs, &alone)
            });
            let refused = checked.and_then(Result::err);
            match (refused, Declarations::mask_bit(position)) {
                // A bit of its own for each entry, so adding sets it.
                (None, Some(bit)) => mask += bit,
                (refused, _) => trace.push(DecisionStep::DeclarationLeftOut {
                    source: declaration.source,
                    violations: refused,
                }),
            }
        }
        config.declarations.restricted(mask)
    }

    /// The configuration of `config`, an accepted candidate with `warnings`. Its declarations
    /// are judged under `inputs`, as it was; the resolver reads `for_resolver`.
    fn complete(
        &self,
        inputs: Inputs<'_>,
        for_resolver: Inputs<'_>,
        config: &CandidateConfig<'_>,
        warnings: Warnings<E::Warning>,
    ) -> NegotiatedConfig<E::Warning, E::Violation> {
        let mut trace = ReasoningTrace::new();
        if let Some((rule, order)) = self.enumerator.grouping() {
            trace.push(DecisionStep::Grouped {
                rule,
                order,
                declarations: listed(&config.declarations).count(),
            });
        }
        let permitting = self.permitting(inputs, config, &mut trace);
        let mut sources = PermittingSources::new();
        listed(&permitting)
            .filter_map(|declaration| declaration.source)
            .for_each(|source| sources.push(source));
        let mut record = Record {
            warnings,
            trace: &mut trace,
        };
        let resolved = self
            .resolver
            .resolve(for_resolver, config, permitting, &mut record);
        NegotiatedConfig {
            resolved,
            sources,
            warnings: record.warnings,
            trace,
        }
    }
}

#[cfg(any(feature = "alloc", feature = "std"))]
impl<E, En, R, Re> NegotiatorBuilder<E, En, R, Re>
where
    E: ConstraintEngine,
    E::Warning: From<Warning>,
    En: CandidateEnumerator + Sync,
    R: ConfigRanker,
    Re: ConfigResolver<Warning = E::Warning>,
{
    /// Runs the negotiation pipeline and returns the viable configurations, the most
    /// preferred first, with a [`Summary`][crate::Summary] of all the candidates.
    ///
    /// Candidates are enumerated, validated by the constraint engine, deduplicated,
    /// and ranked according to the policy.
    ///
    /// To also capture why each rejected candidate failed, use
    /// [`negotiate_with_log`][Self::negotiate_with_log] instead.
    pub fn negotiate(&self, inputs: Inputs<'_>) -> Negotiation<E::Warning, E::Violation> {
        let (negotiation, _) = self.negotiate_inner(inputs, false);
        negotiation
    }

    /// Runs the negotiation pipeline and returns both what [`negotiate`][Self::negotiate]
    /// returns and a per-candidate rejection log.
    ///
    /// The rejection log contains one [`RejectedConfig`] entry for every candidate that
    /// failed the constraint engine, in enumeration order. Each entry records the same
    /// fields as [`CandidateConfig`] plus the violations that
    /// caused the rejection.
    ///
    /// Use this in diagnostic tools or test harnesses where you need to explain why a
    /// specific mode was excluded. The allocation cost is non-trivial on large mode lists;
    /// prefer [`negotiate`][Self::negotiate] when the rejection detail is not needed.
    pub fn negotiate_with_log(
        &self,
        inputs: Inputs<'_>,
    ) -> NegotiationLog<E::Warning, E::Violation> {
        self.negotiate_inner(inputs, true)
    }

    fn negotiate_inner(
        &self,
        inputs: Inputs<'_>,
        collect_rejections: bool,
    ) -> NegotiationLog<E::Warning, E::Violation> {
        let sink: &SinkCapabilities<'_> = inputs.sink;
        let mut accepted: Vec<NegotiatedConfig<E::Warning, E::Violation>> = Vec::new();
        let mut rejected: Vec<RejectedConfig<E::Violation>> = Vec::new();

        let mut slots = vec![ModeSlot::EMPTY; sink.modes.len()];
        // A slot for each mode, so there is no shortage to report.
        let grouped = self.enumerator.group(sink.modes, &mut slots);
        debug_assert!(grouped.is_ok(), "{grouped:?} with a slot for each mode");

        // Taken by itself, so that only the enumerator need be `Sync`.
        let enumerator = &self.enumerator;
        let one_mode = |a: &VideoMode, b: &VideoMode| enumerator.one_mode(a, b);
        let mut tally = Tally::new(inputs, &slots, &one_mode);
        self.walk(inputs, &slots, |_, config| {
            match self.judge(inputs, config) {
                Ok((warnings, request)) => {
                    tally.accept(config.mode, &one_mode);
                    let negotiated =
                        self.complete(inputs, inputs.with_request(&request), config, warnings);

                    // O(n²) dedup — candidate lists are small enough that this is
                    // acceptable.
                    let is_dup = accepted.iter().any(|c| c.resolved == negotiated.resolved);
                    if !is_dup {
                        accepted.push(negotiated);
                    }
                }
                Err(violations) => {
                    let wanted = tally.reject(inputs, config, &one_mode);
                    if !collect_rejections {
                        if let Some(demand) = wanted {
                            tally.keep(demand, violations);
                        }
                        return ControlFlow::Continue(());
                    }
                    rejected.push(RejectedConfig {
                        mode: config.mode.clone(),
                        color_encoding: config.color_encoding,
                        bit_depth: config.bit_depth,
                        link: config.link,
                        violations: violations.into_vec(),
                        sources: listed(&config.declarations)
                            .filter_map(|declaration| declaration.source)
                            .collect(),
                    });
                    // The log holds the violations, so the summary asks for its own.
                    if let Some(demand) = wanted {
                        if let Err(again) = self.engine.check(inputs, config) {
                            tally.keep(demand, again);
                        }
                    }
                }
            }
            ControlFlow::Continue(())
        });

        let negotiation = Negotiation {
            configs: order(&self.ranker, accepted, &self.policy, sink),
            summary: tally.summary(),
        };
        (negotiation, rejected)
    }
}

#[cfg(test)]
#[path = "builder_tests.rs"]
mod tests;
