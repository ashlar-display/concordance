//! The ranked calls that need no storage of their own: they walk the candidates as a
//! negotiation does, and keep what the caller has room for.

use core::cmp::Ordering;
use core::ops::ControlFlow;

use display_types::VideoMode;

use super::tally::Tally;
use super::{Judged, NegotiatorBuilder};
use crate::engine::{ConstraintEngine, Warnings};
use crate::enumerator::CandidateEnumerator;
use crate::output::config::NegotiatedConfig;
use crate::output::summary::Summary;
use crate::output::warning::Warning;
use crate::ranker::{ConfigRanker, NativeFold, NativeSizeFound, RankingContext, ranked};
use crate::resolver::ConfigResolver;
use crate::types::{CandidateConfig, Inputs, ModeSlot, SignalRequest, SlotsTooSmall};

/// Whether two accepted candidates are one configuration: what is driven is the same, and
/// so is what ranking knows of their warnings. The first enumerated stands for both.
pub(super) fn same<W, V>(a: &NegotiatedConfig<W, V>, b: &NegotiatedConfig<W, V>) -> bool {
    a.resolved == b.resolved && a.warnings.facts() == b.warnings.facts()
}

/// Puts `new`, enumerated after all that the first `len` of `out` hold, in its place among
/// them, by `compare`. A repeat of one of them is left out, and so is the last where there is
/// no room.
fn insert<W, V>(
    out: &mut [Option<NegotiatedConfig<W, V>>],
    len: &mut usize,
    new: NegotiatedConfig<W, V>,
    compare: impl Fn(&NegotiatedConfig<W, V>, &NegotiatedConfig<W, V>) -> Ordering,
) {
    let held = &out[..*len];
    if held.iter().flatten().any(|held| same(held, &new)) {
        return;
    }
    // After those it is equal to, which were enumerated before it.
    let at = held
        .iter()
        .position(|held| {
            held.as_ref()
                .is_some_and(|held| compare(&new, held) == Ordering::Less)
        })
        .unwrap_or(*len);
    if at == out.len() {
        return;
    }
    if *len < out.len() {
        *len += 1;
    }
    // The free slot, or the last one where there is none, comes to `at`.
    out[at..*len].rotate_right(1);
    out[at] = Some(new);
}

impl<E, En, R, Re> NegotiatorBuilder<E, En, R, Re>
where
    E: ConstraintEngine,
    E::Warning: From<Warning>,
    En: CandidateEnumerator + Sync,
    R: ConfigRanker,
    Re: ConfigResolver<Warning = E::Warning>,
{
    /// The first configurations of the order, as many as `out` holds, with no storage but the
    /// caller's. `out` is cleared and then filled from its start, and holds what
    /// `negotiate`'s `configs` would begin with, traces included. The [`Summary`] is of all
    /// the candidates; an empty `out` gives it alone.
    ///
    /// `slots` are for the sink's mode list, one for each entry.
    ///
    /// Every candidate is walked twice, once for an empty `out`. Without alloc a
    /// configuration is large ([`NegotiatedConfig`]); this holds one on the stack beside
    /// those in `out`.
    ///
    /// ```
    /// use concordance::{CableCapabilities, Inputs, ModeSlot, NegotiatorBuilder};
    /// use concordance::{SinkCapabilities, SinkModes, SlotsTooSmall, SourceCapabilities};
    /// use display_types::cea861::vic_to_mode;
    /// use display_types::{ColorBitDepths, SinkInterface};
    ///
    /// let listed = [vic_to_mode(16).unwrap(), vic_to_mode(4).unwrap()];
    /// let mut sink = SinkCapabilities::new(SinkInterface::Hdmi, SinkModes::listed(&listed));
    /// sink.color_capabilities.rgb444 = ColorBitDepths::BPC_8;
    /// let source = SourceCapabilities::default();
    /// let cable = CableCapabilities::unconstrained();
    ///
    /// let mut slots = [ModeSlot::EMPTY; 8];
    /// let mut best = [None];
    /// let summary = NegotiatorBuilder::default().rank_into(
    ///     Inputs::new(&sink, &source, &cable),
    ///     &mut slots,
    ///     &mut best,
    /// )?;
    /// assert_eq!(summary.accepted, 2);
    /// let [Some(first)] = &best else { panic!("a configuration") };
    /// assert_eq!(first.resolved.mode().width, 1920);
    /// # Ok::<(), SlotsTooSmall>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`SlotsTooSmall`] where there are fewer slots than the sink has modes. `out` is then
    /// empty.
    pub fn rank_into(
        &self,
        inputs: Inputs<'_>,
        slots: &mut [ModeSlot],
        out: &mut [Option<NegotiatedConfig<E::Warning, E::Violation>>],
    ) -> Result<Summary<E::Violation>, SlotsTooSmall> {
        out.iter_mut().for_each(|slot| *slot = None);
        self.enumerator.group(inputs.sink.modes, slots)?;
        let (summary, native) = self.survey(inputs, slots, !out.is_empty());
        if out.is_empty() {
            return Ok(summary);
        }
        let context = self.context(inputs, native);
        let mut len = 0;
        self.walk(inputs, slots, |_, config| {
            if let Ok(judged) = self.judge(inputs, config) {
                let new = self.finish(inputs, config, judged);
                insert(out, &mut len, new, |a, b| self.compare(a, b, &context));
            }
            ControlFlow::Continue(())
        });
        for config in out.iter_mut().flatten() {
            self.explain(config, &context);
        }
        Ok(summary)
    }

    /// The summary of every candidate and, where `find_native` says to, the native size of
    /// the accepted ones.
    fn survey(
        &self,
        inputs: Inputs<'_>,
        slots: &[ModeSlot],
        find_native: bool,
    ) -> (Summary<E::Violation>, Option<NativeSizeFound>) {
        let enumerator = &self.enumerator;
        let one_mode = |a: &VideoMode, b: &VideoMode| enumerator.one_mode(a, b);
        let mut tally = Tally::new(inputs, slots, &one_mode);
        let mut native = NativeFold::new(self.policy.native_size, inputs.sink);
        self.walk(inputs, slots, |_, config| {
            if let Some(judged) = self.count(inputs, config, &mut tally, &one_mode) {
                if find_native {
                    let accepted = self.finish(inputs, config, judged);
                    native.add(accepted.resolved.mode());
                }
            }
            ControlFlow::Continue(())
        });
        (tally.summary(), native.finish())
    }

    /// [`judge`][Self::judge], counted in `tally`.
    fn count(
        &self,
        inputs: Inputs<'_>,
        config: &CandidateConfig<'_>,
        tally: &mut Tally<E::Violation>,
        one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    ) -> Option<(Warnings<E::Warning>, SignalRequest)> {
        let judged: Judged<E::Warning, E::Violation> = self.judge(inputs, config);
        match judged {
            Ok(accepted) => {
                tally.accept(config.mode, one_mode);
                Some(accepted)
            }
            Err(violations) => {
                if let Some(demand) = tally.reject(inputs, config, one_mode) {
                    tally.keep(demand, violations);
                }
                None
            }
        }
    }

    /// The configuration of `config`, which [`judge`][Self::judge] accepted with `judged`.
    pub(super) fn finish(
        &self,
        inputs: Inputs<'_>,
        config: &CandidateConfig<'_>,
        (warnings, request): (Warnings<E::Warning>, SignalRequest),
    ) -> NegotiatedConfig<E::Warning, E::Violation> {
        self.complete(inputs, inputs.with_request(&request), config, warnings)
    }

    /// The ranking context of the accepted configurations of `inputs`, whose native size is
    /// `native`.
    fn context<'a>(
        &'a self,
        inputs: Inputs<'a>,
        native: Option<NativeSizeFound>,
    ) -> RankingContext<'a> {
        RankingContext {
            policy: &self.policy,
            native,
            preferred: inputs.sink.preference.preferred,
        }
    }

    /// The ranker's order of two configurations.
    fn compare(
        &self,
        a: &NegotiatedConfig<E::Warning, E::Violation>,
        b: &NegotiatedConfig<E::Warning, E::Violation>,
        context: &RankingContext<'_>,
    ) -> Ordering {
        self.ranker.compare(&ranked(a), &ranked(b), context)
    }

    /// Records in the trace of `config` what the ranker applied to it.
    fn explain(
        &self,
        config: &mut NegotiatedConfig<E::Warning, E::Violation>,
        context: &RankingContext<'_>,
    ) {
        let facts = config.warnings.facts();
        let seen = crate::ranker::Ranked::new(&config.resolved, facts);
        self.ranker.explain(&seen, context, &mut config.trace);
    }
}

#[cfg(test)]
#[path = "ranked_tests.rs"]
mod tests;
