//! The mode a candidate is checked at, where it is not the mode that was enumerated.

use display_types::{DetailOrder, ModeOrder, PixelRepetition, VideoMode};

use crate::repetition::link_form;
use crate::types::{CandidateConfig, Declarations, Inputs, ModeSlot, SinkModes};

/// The pixel clock `mode` states, in kHz. A clock of 0 states none.
pub(crate) fn stated_clock_khz(mode: &VideoMode) -> Option<u32> {
    mode.pixel_clock_khz.filter(|&clock| clock > 0)
}

/// `mode` stating no pixel clock, where it states one of 0; `None` for every other mode.
/// display-types tells `Some(0)` from `None`, so a mode is handed to it in this form.
pub(crate) fn without_zero_clock(mode: &VideoMode) -> Option<VideoMode> {
    (mode.pixel_clock_khz == Some(0)).then(|| {
        let mut bare = mode.clone();
        bare.pixel_clock_khz = None;
        bare
    })
}

/// What a candidate's mode becomes before it is checked: without a pixel clock of 0, with the
/// timing of a declaration where it states no pixel clock, and as the link carries it.
pub(crate) struct Driven {
    /// The mode to drive, where it is not the mode itself.
    changed: Option<VideoMode>,
    /// The extra copies of each pixel that widening the mode added.
    widened: Option<PixelRepetition>,
}

impl Driven {
    /// What `mode` becomes. `modes`, `slots` and `one_mode` say which declarations speak for
    /// it ([`Declarations::matching`]).
    pub(crate) fn of(
        modes: SinkModes<'_>,
        slots: Option<&[ModeSlot]>,
        mode: &VideoMode,
        one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    ) -> Self {
        let bare = without_zero_clock(mode);
        let stated = bare.as_ref().unwrap_or(mode);
        let timed = stated_clock_khz(stated)
            .is_none()
            .then(|| {
                let declarations = Declarations::matching(modes, slots, stated, one_mode);
                declared_timing(stated, declarations.iter())
            })
            .flatten();
        let changed = link_form(timed.as_ref().unwrap_or(stated))
            .or(timed)
            .or(bare);
        let widened = changed.as_ref().and_then(|to| added_copies(mode, to));
        Self { changed, widened }
    }

    /// The mode that is driven for `mode`, which this was made of.
    pub(crate) fn mode<'a>(&'a self, mode: &'a VideoMode) -> &'a VideoMode {
        self.changed.as_ref().unwrap_or(mode)
    }

    /// `mode`, which this was made of, prepared: the mode that is driven, and the
    /// declarations that speak for it.
    pub(crate) fn prepare<'a>(
        &'a self,
        modes: SinkModes<'a>,
        slots: Option<&'a [ModeSlot]>,
        mode: &'a VideoMode,
        one_mode: &'a (dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    ) -> Prepared<'a> {
        let driven = self.mode(mode);
        Prepared {
            mode: driven,
            declarations: Declarations::matching(modes, slots, driven, one_mode),
            widened: self.widened,
        }
    }
}

/// What every candidate of one mode is given before it is checked.
pub(crate) struct Prepared<'a> {
    mode: &'a VideoMode,
    declarations: Declarations<'a>,
    widened: Option<PixelRepetition>,
}

impl<'a> Prepared<'a> {
    /// `candidate`, of the prepared mode, as it is checked.
    pub(crate) fn apply(&self, candidate: &CandidateConfig<'a>) -> CandidateConfig<'a> {
        CandidateConfig {
            mode: self.mode,
            declarations: self.declarations,
            // A candidate that came widened keeps what it says.
            widened_repetition: self.widened.or(candidate.widened_repetition),
            ..*candidate
        }
    }
}

/// `candidate`, prepared as a call for one mode judges it: the mode as [`Driven`] makes it,
/// with its declarations, and the request with the aspect the caller's mode states, where the
/// request has none. `judge` takes both.
///
/// A negotiation prepares its candidates by [`Driven`] too, and takes no aspect from a
/// candidate's mode: there the permitting declarations decide.
pub(crate) fn for_one_mode<T>(
    inputs: Inputs<'_>,
    candidate: &CandidateConfig<'_>,
    one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
    judge: impl FnOnce(Inputs<'_>, &CandidateConfig<'_>) -> T,
) -> T {
    let modes = inputs.sink.modes;
    let driven = Driven::of(modes, None, candidate.mode, one_mode);
    let prepared = driven
        .prepare(modes, None, candidate.mode, one_mode)
        .apply(candidate);
    let mut request = *inputs.request;
    request.picture_aspect = request.picture_aspect.or(candidate.mode.picture_aspect);
    judge(inputs.with_request(&request), &prepared)
}

/// The extra copies of each pixel that make `to` out of `from`: none where their widths are
/// the same.
pub(crate) fn added_copies(from: &VideoMode, to: &VideoMode) -> Option<PixelRepetition> {
    let copies = to.width.checked_div(from.width)?.checked_sub(1)?;
    let copies = u8::try_from(copies).ok().filter(|&copies| copies > 0)?;
    PixelRepetition::new(copies)
}

/// `mode` with the timing of the declaration among `declarations` to take it from: one at the
/// mode's exact rate first, then, for a 2D mode, a 2D one, then one of the VIC the mode
/// carries, then the first by [`DetailOrder`]. What `mode` says of itself, its source, its
/// stereo signalling, its 4:2:0 flag and an aspect it states, is kept.
fn declared_timing<'a>(
    mode: &VideoMode,
    declarations: impl Iterator<Item = &'a VideoMode>,
) -> Option<VideoMode> {
    let vic = |of: &VideoMode| of.source.and_then(|source| source.vic());
    let carried = vic(mode);
    let ranks = |of: &VideoMode| {
        (
            of.refresh_rate != mode.refresh_rate,
            !mode.is_stereo() && of.is_stereo(),
            carried.is_some() && vic(of) != carried,
        )
    };
    let declared = declarations
        .filter(|declaration| stated_clock_khz(declaration).is_some())
        .min_by(|a, b| ranks(a).cmp(&ranks(b)).then_with(|| DetailOrder.cmp(a, b)))?;
    let mut timed = declared.clone();
    timed.source = mode.source;
    timed.stereo = mode.stereo;
    timed.type_ix_stereo = mode.type_ix_stereo;
    timed.y420 = mode.y420;
    timed.picture_aspect = mode.picture_aspect.or(declared.picture_aspect);
    Some(timed)
}

#[cfg(test)]
#[path = "checked_mode_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "zero_clock_tests.rs"]
mod zero_clock_tests;
