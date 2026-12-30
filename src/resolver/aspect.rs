//! The picture aspect: what is asked for, else what the sink's permitting declarations state.

use display_types::cea861::vic_to_mode;
use display_types::{PictureAspect, VideoMode};

use crate::output::warning::Warning;
use crate::resolver::{Derived, Recorder};
use crate::types::slot::VicPair;
use crate::types::{Declarations, Inputs};

/// The aspect taken where the permitting declarations of a mode state several and none is
/// asked for: [`RuleOptions::aspect_choice`][crate::RuleOptions::aspect_choice].
///
/// Where both members of a VIC pair are declared, Amlogic's driver takes the 16:9 one, and
/// the other where the sink does not take that (CoreELEC/common_drivers `44c281f03228`,
/// `drivers/media/vout/hdmitx_common/hdmitx_common.c:549`–`:626`). A lookup that is given no
/// aspect takes the first VIC with the timing, the lower one, without looking at what the
/// sink declares (torvalds/linux `4dce97c6c265`,
/// `drivers/gpu/drm/drm_edid.c:4424`–`:4453`).
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AspectChoice {
    /// 16:9 where it is declared, else as [`LowerVic`][Self::LowerVic]. The default is
    /// chosen, after Amlogic's driver.
    #[default]
    Widescreen,
    /// The aspect of the lowest VIC of the mode whose aspect is declared: 4:3 for the SD
    /// modes declared in both.
    LowerVic,
}

/// Why a configuration's picture aspect is what it is.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectReason {
    /// It was asked for.
    Requested,
    /// Several are declared, 16:9 among them, and
    /// [`AspectChoice::Widescreen`] takes that one.
    Widescreen,
    /// Several are declared, and the lowest VIC of the mode that has one of them decided.
    LowerVic,
    /// Several are declared and no VIC of the mode has any of them, so none is taken.
    NoneOfAVic,
}

/// The picture aspect of the VIC `vic`; none for 0, which is no VIC.
fn aspect_of(vic: u8) -> Option<PictureAspect> {
    vic_to_mode(vic)?.picture_aspect
}

/// The picture aspect of `mode`, as the link carries it, permitted by `permitting`, with what
/// there is to say about it recorded.
pub(super) fn derive<W: From<Warning>>(
    inputs: Inputs<'_>,
    mode: &VideoMode,
    permitting: Declarations<'_>,
    record: &mut dyn Recorder<W>,
) -> Option<PictureAspect> {
    // The VIC and the other member of its aspect pair, the lower first.
    let mut vics = VicPair::of(mode).vics();
    vics.sort_unstable();
    if let Some(aspect) = inputs.request.picture_aspect {
        // Without a VIC there is nothing it could differ from.
        let listed = vics.iter().all(|&vic| vic == 0)
            || vics.iter().any(|&vic| aspect_of(vic) == Some(aspect));
        if !listed {
            record.warn(Warning::AspectNotListed { aspect }.into());
        }
        record.derived(Derived::PictureAspect {
            value: Some(aspect),
            reason: AspectReason::Requested,
        });
        return Some(aspect);
    }
    let mut declared = permitting.iter().filter_map(|entry| entry.picture_aspect);
    let first = declared.next()?;
    if declared.all(|aspect| aspect == first) {
        return Some(first);
    }
    let is_declared = |aspect| {
        permitting
            .iter()
            .any(|entry| entry.picture_aspect == Some(aspect))
    };
    let widescreen =
        inputs.rules.aspect_choice == AspectChoice::Widescreen && is_declared(PictureAspect::R16_9);
    let (value, reason) = if widescreen {
        (Some(PictureAspect::R16_9), AspectReason::Widescreen)
    } else {
        let lower = vics
            .into_iter()
            .filter_map(aspect_of)
            .find(|&aspect| is_declared(aspect));
        let reason = if lower.is_some() {
            AspectReason::LowerVic
        } else {
            AspectReason::NoneOfAVic
        };
        (lower, reason)
    };
    record.derived(Derived::PictureAspect { value, reason });
    value
}
