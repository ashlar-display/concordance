//! What a ranker says it applied to a configuration.

use core::fmt;

use crate::ranker::NativeSizeFound;

/// The type of [`Preference::Custom`]'s name, behind an alias because serde's derive takes a
/// field written `&'static str` to borrow from its input.
type Name = &'static str;

/// A preference a ranker applied to a configuration, recorded in its trace
/// ([`DecisionStep::PreferenceApplied`]).
///
/// [`DecisionStep::PreferenceApplied`]: crate::output::trace::DecisionStep::PreferenceApplied
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preference {
    /// A compressed configuration whose capacity is unverified, ranked after every other.
    DscUnverified,
    /// A compressed configuration ranked after the uncompressed ones.
    DscPenalized,
    /// Ranked after the others for an FRL capacity warning.
    FrlDeprioritized,
    /// It has the native size.
    NativeResolution,
    /// Which size is the native one, and why.
    NativeSize(NativeSizeFound),
    /// It has at least the sink's preferred refresh rate.
    PreferredRefresh,
    /// Moved back as taller than the native size.
    TallerThanNative(NativeSizeFound),
    /// Its rates were checked at an estimate, so it follows the stated timings.
    EstimatedTiming,
    /// Moved back for the requests it does not meet, this many.
    RequestsNotMet(u32),
    /// It could run with a variable refresh rate, which is preferred.
    VariableRefresh,
    /// It has fewer bits per component than its depth floor, so it follows those that do not.
    BelowDepthFloor,
    /// The quality dimension is color fidelity.
    ColorFidelity,
    /// The quality dimension is a high refresh rate.
    HighRefresh,
    /// The quality dimension is power saving.
    PowerSaving,
    /// It is progressive.
    Progressive,
    /// One of a ranker of the caller's own.
    Custom {
        /// The ranker's name for it. It deserializes as `"unknown"`: a `&'static str` cannot
        /// be made from data.
        #[cfg_attr(feature = "serde", serde(deserialize_with = "unknown_name"))]
        name: Name,
    },
}

/// The preference in words.
impl fmt::Display for Preference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DscUnverified => f.write_str("compressed and unverified, ranked last"),
            Self::DscPenalized => f.write_str("DSC penalized"),
            Self::FrlDeprioritized => f.write_str("FRL capacity warning deprioritized"),
            Self::NativeResolution => f.write_str("native resolution preferred"),
            Self::NativeSize(native) => write!(f, "native size {native}"),
            Self::PreferredRefresh => f.write_str("at least the preferred refresh rate"),
            Self::TallerThanNative(native) => {
                write!(f, "moved back as taller than the native size {native}")
            }
            Self::EstimatedTiming => f.write_str("estimated timing ranked after stated ones"),
            Self::RequestsNotMet(count) => write!(f, "requests not met: {count}"),
            Self::VariableRefresh => f.write_str("variable refresh rate preferred"),
            Self::BelowDepthFloor => f.write_str("below the depth floor"),
            Self::ColorFidelity => f.write_str("color fidelity preferred"),
            Self::HighRefresh => f.write_str("high refresh rate preferred"),
            Self::PowerSaving => f.write_str("power saving ordering applied"),
            Self::Progressive => f.write_str("progressive mode preferred"),
            Self::Custom { name } => f.write_str(name),
        }
    }
}

#[cfg(feature = "serde")]
fn unknown_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    use serde::Deserialize as _;
    serde::de::IgnoredAny::deserialize(d)?;
    Ok("unknown")
}

#[cfg(test)]
#[path = "preference_tests.rs"]
mod tests;
