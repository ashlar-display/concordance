//! Whether the sink takes the audio stream asked for.

use crate::audio::check_audio;
use crate::diagnostic::Diagnostic;
use crate::engine::rule::ConstraintRule;
use crate::output::warning::{Violation, Warning};
use crate::types::{CandidateConfig, Inputs};

/// Warns on every configuration where the audio stream asked for
/// ([`SignalRequest::audio`][crate::SignalRequest::audio]) does not pass
/// [`check_audio`] ([`Warning::AudioNotDeclared`]). It rejects nothing: a sink that does not
/// declare the audio still takes the video mode.
pub struct AudioDeclaredCheck;

impl<V: Diagnostic + From<Violation>> ConstraintRule<V> for AudioDeclaredCheck {
    fn display_name(&self) -> &'static str {
        "audio_declared"
    }

    fn check(&self, _: Inputs<'_>, _: &CandidateConfig<'_>) -> Option<V> {
        None
    }

    fn warnings(&self, inputs: Inputs<'_>, _: &CandidateConfig<'_>, warn: &mut dyn FnMut(Warning)) {
        let Some(stream) = inputs.request.audio else {
            return;
        };
        if let Err(why) = check_audio(inputs.sink, &stream, inputs.rules) {
            warn(Warning::AudioNotDeclared { why });
        }
    }
}
