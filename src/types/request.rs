//! What the caller wants sent.

use display_types::{
    AudioStream, Eotf, PictureAspect, PixelRepetition, SignalColorimetry, SignalRange,
};

/// What the caller wants sent, beside the mode and the format that are negotiated or checked.
///
/// [`Inputs`][crate::Inputs] borrows one. [`Inputs::new`][crate::Inputs::new] takes the
/// default, which asks for nothing; [`Inputs::with_request`][crate::Inputs::with_request]
/// sets another. Each field that is `None` leaves the value to the rule for it, and a transfer
/// function of traditional gamma SDR, a standard colorimetry, and an `allm` and a `vrr` of
/// `false` ask for nothing.
///
/// Serialized data without a field takes that field's default.
///
/// ```
/// use concordance::SignalRequest;
/// use display_types::SignalRange;
///
/// let request = SignalRequest::new().with_range(Some(SignalRange::Full));
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default, deny_unknown_fields)
)]
pub struct SignalRequest {
    /// The quantization range to send.
    pub range: Option<SignalRange>,
    /// The picture aspect of what is sent.
    pub picture_aspect: Option<PictureAspect>,
    /// The extra copies of each pixel to send.
    pub pixel_repetition: Option<PixelRepetition>,
    /// The transfer function of the content. An HDR one is kept only where the sink permits
    /// it.
    pub transfer: Eotf,
    /// The colorimetry of what is sent. BT.2020 is kept only where the sink permits it.
    ///
    /// It does not depend on [`transfer`][Self::transfer]: where an HDR transfer function is
    /// refused ([`Warning::HdrNotPermitted`][crate::Warning::HdrNotPermitted]), a BT.2020
    /// that is permitted stays, and the configuration is SDR in BT.2020. A caller that wants
    /// both or neither asks again without the colorimetry, or leaves it standard and sets
    /// [`HdrColorimetry::Bt2020`][crate::resolver::HdrColorimetry::Bt2020], which follows a
    /// kept transfer function only.
    pub colorimetry: SignalColorimetry,
    /// Whether the sink is to be asked for its low latency mode (ALLM). It is asked only
    /// where it declares it.
    pub allm: bool,
    /// Whether the refresh rate is to vary (VRR). It does only where the configuration can
    /// run so ([`Warning::VrrNotPossible`][crate::Warning::VrrNotPossible] where it cannot).
    /// Whether it could is worked out either way.
    pub vrr: bool,
    /// The audio stream to be sent. On FRL it takes link capacity
    /// ([`RuleOptions::frl_audio_load`][crate::RuleOptions::frl_audio_load]).
    pub audio: Option<AudioStream>,
}

impl SignalRequest {
    /// A request that asks for nothing.
    pub const fn new() -> Self {
        Self {
            range: None,
            picture_aspect: None,
            pixel_repetition: None,
            transfer: Eotf::TraditionalGammaSdr,
            colorimetry: SignalColorimetry::Standard,
            allm: false,
            vrr: false,
            audio: None,
        }
    }

    /// This request with `range` in place of the one it has.
    pub const fn with_range(mut self, range: Option<SignalRange>) -> Self {
        self.range = range;
        self
    }

    /// This request with `picture_aspect` in place of the one it has.
    pub const fn with_picture_aspect(mut self, picture_aspect: Option<PictureAspect>) -> Self {
        self.picture_aspect = picture_aspect;
        self
    }

    /// This request with `pixel_repetition` in place of the one it has.
    pub const fn with_pixel_repetition(
        mut self,
        pixel_repetition: Option<PixelRepetition>,
    ) -> Self {
        self.pixel_repetition = pixel_repetition;
        self
    }

    /// This request with `transfer` in place of the one it has.
    pub const fn with_transfer(mut self, transfer: Eotf) -> Self {
        self.transfer = transfer;
        self
    }

    /// This request with `colorimetry` in place of the one it has.
    pub const fn with_colorimetry(mut self, colorimetry: SignalColorimetry) -> Self {
        self.colorimetry = colorimetry;
        self
    }

    /// This request with `allm` in place of the one it has.
    pub const fn with_allm(mut self, allm: bool) -> Self {
        self.allm = allm;
        self
    }

    /// This request with `vrr` in place of the one it has.
    pub const fn with_vrr(mut self, vrr: bool) -> Self {
        self.vrr = vrr;
        self
    }

    /// This request with `audio` in place of the one it has.
    pub const fn with_audio(mut self, audio: Option<AudioStream>) -> Self {
        self.audio = audio;
        self
    }
}

impl Default for SignalRequest {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
