//! The ranked calls that need no storage of their own: they walk the candidates as a
//! negotiation does, and keep what the caller has room for.

use core::cmp::Ordering;
use core::ops::ControlFlow;

use display_types::VideoMode;

use super::tally::Tally;
use super::{Judged, NegotiatorBuilder};
use crate::engine::{ConstraintEngine, Warnings};
use crate::enumerator::CandidateEnumerator;
use crate::output::best_after::{BestAfter, Cursor};
use crate::output::config::NegotiatedConfig;
use crate::output::summary::Summary;
use crate::output::warning::Warning;
use crate::ranker::{
    ConfigRanker, NativeFold, NativeSizeFound, Ranked, RankingContext, explain, ranked,
};
use crate::resolver::ConfigResolver;
use crate::types::{CandidateConfig, Inputs, ModeSlot, SignalRequest, SlotsTooSmall};

/// A configuration with its candidate's place in the enumeration.
type Placed<W, V> = (usize, NegotiatedConfig<W, V>);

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
    /// Without alloc each list of a configuration holds what fits and counts the rest
    /// ([`NegotiatedConfig`]), so the traces, warnings and sources agree with those of a
    /// build with alloc as far as they are stored. The order does not depend on it.
    ///
    /// `slots` are for the sink's mode list, one for each entry.
    ///
    /// Every candidate is walked twice, once for an empty `out`.
    ///
    /// # Stack
    ///
    /// Without alloc a configuration is large ([`NegotiatedConfig`], 1172 bytes on
    /// thumbv7em) and is moved by value on its way into `out`. Beside `out` the code holds
    /// up to five at once: the one just completed, its move into the insertion, the value
    /// put in the slot, and two while the slots are rotated. Built optimised for
    /// thumbv7em-none-eabi with the default components (Rust 1.99), the call takes about
    /// 8 KiB of stack, the size of seven configurations; an unoptimised build takes more.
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
            explain(&self.ranker, config, &context);
        }
        Ok(summary)
    }

    /// The configuration that follows `previous` in the order, or the first without one, with
    /// its cursor and the [`Summary`] of all the candidates. It needs no storage but the
    /// caller's slots.
    ///
    /// A caller that wants the first few calls [`rank_into`][Self::rank_into], which gives them
    /// together for the walks of one call.
    ///
    /// Called again with each cursor it returns, it gives the configurations of `negotiate`'s
    /// list in order, traces included, and then none: the way to step down the order where a
    /// sink or a source refuses a configuration. A [`Cursor`] belongs to the inputs and the
    /// negotiator it was made with.
    ///
    /// Without alloc each list of a configuration holds what fits and counts the rest
    /// ([`NegotiatedConfig`]), so the traces, warnings and sources agree with those of a
    /// build with alloc as far as they are stored. The order does not depend on it.
    ///
    /// A call with a cursor walks the candidates once, and the first call twice. A candidate
    /// the ranker calls equal to the cursor's and that is enumerated after it costs a further
    /// walk, which tells a repeat of an earlier configuration from a new one. A ranker that
    /// calls many configurations equal therefore makes a call slow.
    ///
    /// # Stack
    ///
    /// Without alloc a configuration is large ([`NegotiatedConfig`], 1172 bytes on
    /// thumbv7em). The code holds up to three while it walks (the best so far, the one
    /// compared with it and, looking for a repeat, a third) and then moves the best into the
    /// [`BestAfter`] it returns, and the compiler keeps several copies on the way. Built
    /// optimised for thumbv7em-none-eabi with the default components (Rust 1.99), the first
    /// call takes about 12 KiB of stack, the size of eleven configurations, and a call with
    /// a cursor about 10 KiB, the size of nine; an unoptimised build takes more. The
    /// returned [`BestAfter`] is in the caller's frame besides.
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
    /// let inputs = Inputs::new(&sink, &source, &cable);
    ///
    /// let builder = NegotiatorBuilder::default();
    /// let mut slots = [ModeSlot::EMPTY; 8];
    /// let mut cursor = None;
    /// let mut widths = [0; 2];
    /// for width in &mut widths {
    ///     let step = builder.best_after(inputs, &mut slots, cursor.as_ref())?;
    ///     let (config, next) = step.next.expect("a configuration");
    ///     *width = config.resolved.mode().width;
    ///     cursor = Some(next);
    /// }
    /// assert_eq!(widths, [1920, 1280]);
    /// assert!(builder.best_after(inputs, &mut slots, cursor.as_ref())?.next.is_none());
    /// # Ok::<(), SlotsTooSmall>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`SlotsTooSmall`] where there are fewer slots than the sink has modes.
    pub fn best_after(
        &self,
        inputs: Inputs<'_>,
        slots: &mut [ModeSlot],
        previous: Option<&Cursor>,
    ) -> Result<BestAfter<E::Warning, E::Violation>, SlotsTooSmall> {
        self.enumerator.group(inputs.sink.modes, slots)?;
        let native = match previous {
            Some(cursor) => cursor.native,
            None => self.survey(inputs, slots, true).1,
        };
        let context = self.context(inputs, native);
        let enumerator = &self.enumerator;
        let one_mode = |a: &VideoMode, b: &VideoMode| enumerator.one_mode(a, b);
        let mut tally = Tally::new(inputs, slots, &one_mode);
        let mut best: Option<Placed<E::Warning, E::Violation>> = None;
        self.walk(inputs, slots, |position, config| {
            let Some(judged) = self.count(inputs, config, &mut tally, &one_mode) else {
                return ControlFlow::Continue(());
            };
            let new = self.finish(inputs, config, judged);
            let better = best
                .as_ref()
                .is_none_or(|(_, best)| self.compare(&new, best, &context) == Ordering::Less);
            if better
                && previous.is_none_or(|cursor| {
                    self.follows(inputs, slots, (position, &new), cursor, &context)
                })
            {
                best = Some((position, new));
            }
            ControlFlow::Continue(())
        });
        let next = best.map(|(position, mut config)| {
            explain(&self.ranker, &mut config, &context);
            let cursor = Cursor {
                config: config.resolved.clone(),
                facts: config.warnings.facts(),
                position,
                native,
            };
            (config, cursor)
        });
        Ok(BestAfter {
            next,
            summary: tally.summary(),
        })
    }

    /// Whether `new`, the configuration of the candidate at `position`, comes after `cursor`
    /// and is not one that the order had before it.
    fn follows(
        &self,
        inputs: Inputs<'_>,
        slots: &[ModeSlot],
        (position, new): (usize, &NegotiatedConfig<E::Warning, E::Violation>),
        cursor: &Cursor,
        context: &RankingContext<'_>,
    ) -> bool {
        let at_cursor = Ranked::new(&cursor.config, cursor.facts);
        match self.ranker.compare(&ranked(new), &at_cursor, context) {
            Ordering::Less => false,
            Ordering::Greater => true,
            // Among equal ones the enumeration orders. One that is the cursor's again, or
            // that an earlier candidate gave, has been had.
            Ordering::Equal => {
                position.cmp(&cursor.position).is_gt()
                    && !(new.resolved == cursor.config && new.warnings.facts() == cursor.facts)
                    && !self.given_before(inputs, slots, cursor.position, new)
            }
        }
    }

    /// Whether a candidate before `end` in the enumeration gives the configuration `new`.
    fn given_before(
        &self,
        inputs: Inputs<'_>,
        slots: &[ModeSlot],
        end: usize,
        new: &NegotiatedConfig<E::Warning, E::Violation>,
    ) -> bool {
        let mut given = false;
        self.walk(inputs, slots, |position, config| {
            if position >= end {
                return ControlFlow::Break(());
            }
            if let Ok(judged) = self.judge(inputs, config) {
                given = same(&self.finish(inputs, config, judged), new);
            }
            if given {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        given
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
}

#[cfg(test)]
#[path = "ranked_tests.rs"]
mod tests;
