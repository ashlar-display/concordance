use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::{Violation, Warning};
use crate::types::source::QuirkFlags;
use crate::types::{CandidateConfig, Inputs};

/// Refuses a mode the sink does not list
/// ([`Declarations::is_listed`][crate::Declarations::is_listed]), unless the source sets
/// [`QuirkFlags::ACCEPT_UNLISTED_MODES`].
///
/// Refusing is chosen: one driver was found to do it, Amlogic's (`CoreELEC/common_drivers`
/// `44c281f03228`, `drivers/media/vout/hdmitx_common/hdmitx_mode_set.c:193`–`:200`). The
/// Linux DRM drivers accept a mode userspace supplies, which the flag does: userspace's mode
/// becomes the CRTC's (torvalds/linux `4dce97c6c265`,
/// `drivers/gpu/drm/drm_atomic_uapi.c:147`–`:148`), and it is validated by the encoder, the
/// bridges and the CRTC, against no list of the sink's
/// (`drivers/gpu/drm/drm_atomic_helper.c:514`–`:547`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModeListedCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for ModeListedCheck {
    fn display_name(&self) -> &'static str {
        "mode_listed"
    }

    fn warnings(&self, _: Inputs<'_>, _: &CandidateConfig<'_>, _: &mut dyn FnMut(Warning)) {}

    fn check(&self, inputs: Inputs<'_>, config: &CandidateConfig<'_>) -> Option<V> {
        let accepted = inputs
            .source
            .quirks
            .contains(QuirkFlags::ACCEPT_UNLISTED_MODES);
        (!accepted && !config.declarations.is_listed()).then(|| Violation::ModeNotListed.into())
    }
}
