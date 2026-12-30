//! The mode a candidate is checked at, where it is not the mode that was enumerated.

use display_types::{DetailOrder, ModeOrder, VideoMode};

use crate::repetition::link_form;
use crate::types::{Declarations, ModeSlot, SinkModes};

/// The mode a candidate of `mode` is checked and driven at, where it is not `mode` itself:
/// with the timing of a declaration where `mode` states no pixel clock, and as the link
/// carries it. `modes`, `slots` and `one_mode` say which declarations speak for `mode`
/// ([`Declarations::matching`]).
pub(crate) fn checked_mode(
    modes: SinkModes<'_>,
    slots: Option<&[ModeSlot]>,
    mode: &VideoMode,
    one_mode: &(dyn Fn(&VideoMode, &VideoMode) -> bool + Sync),
) -> Option<VideoMode> {
    let timed = mode
        .pixel_clock_khz
        .is_none()
        .then(|| {
            let declarations = Declarations::matching(modes, slots, mode, one_mode);
            declared_timing(mode, declarations.iter())
        })
        .flatten();
    link_form(timed.as_ref().unwrap_or(mode)).or(timed)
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
        .filter(|declaration| declaration.pixel_clock_khz.is_some())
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
