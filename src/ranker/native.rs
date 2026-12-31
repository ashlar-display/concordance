//! The size taken as the sink's native one.

use core::fmt;

use display_types::cea861::{mode_to_vic, vic_to_mode};
use display_types::{PictureAspect, VideoMode, repeated_form};

use crate::ranker::policy::NativeSize;
use crate::types::SinkCapabilities;

/// The native size of a list of accepted configurations, and which rule gave it.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeSizeFound {
    /// Width and height, as the link carries them. Under [`NativeFrom::Largest`] every size
    /// of the same pixel count is native.
    pub size: (u16, u16),
    /// The rule of [`NativeSize`] that gave it.
    pub from: NativeFrom,
}

impl NativeSizeFound {
    /// The native size `size`, given by `from`.
    #[must_use]
    pub const fn new(size: (u16, u16), from: NativeFrom) -> Self {
        Self { size, from }
    }
}

/// The size, and where it came from.
impl fmt::Display for NativeSizeFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (width, height) = self.size;
        write!(f, "{width}x{height}: {}", self.from.describe())
    }
}

/// Which rule of [`NativeSize`] gave the native size.
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeFrom {
    /// The sink's stated native size.
    Stated,
    /// The size of the sink's preferred mode.
    Preferred,
    /// A larger CE format than the sink's preferred mode.
    LargerCeFormat,
    /// A mode the sink's DisplayID data marks preferred.
    DisplayIdPreferred,
    /// The largest accepted pixel count.
    Largest,
}

impl NativeFrom {
    fn describe(self) -> &'static str {
        match self {
            Self::Stated => "the sink's stated native size",
            Self::Preferred => "the sink's preferred mode",
            Self::LargerCeFormat => "a larger CE format than the sink's preferred mode",
            Self::DisplayIdPreferred => "a mode the sink's DisplayID marks preferred",
            Self::Largest => "the largest accepted",
        }
    }
}

/// Returns the pixel area of a video mode (`width × height`).
pub(super) fn pixel_area(mode: &VideoMode) -> u32 {
    area(size(mode))
}

fn area((width, height): (u16, u16)) -> u32 {
    u32::from(width) * u32::from(height)
}

pub(super) fn size(mode: &VideoMode) -> (u16, u16) {
    (mode.width, mode.height)
}

/// The modes the sink's DisplayID data marks preferred, in the order the sink lists them.
pub(super) fn displayid_preferred<'s>(
    sink: &'s SinkCapabilities<'s>,
) -> impl Iterator<Item = &'s VideoMode> {
    sink.modes.iter().filter(|mode| {
        mode.source
            .is_some_and(|source| sink.preference.displayid_preferred.contains(&source))
    })
}

/// The panel's size the sink states, at the width the link carries: a configuration's mode is
/// in that form, so a size the sink lists a pixel-repeated mode at is widened as the mode is.
pub(super) fn stated_size(sink: &SinkCapabilities<'_>) -> Option<(u16, u16)> {
    let stated = sink.preference.native?;
    let listed = || {
        sink.preference
            .preferred
            .into_iter()
            .chain(displayid_preferred(sink))
            .chain(sink.modes.iter())
            .filter(|mode| size(mode) == stated)
    };
    // Widened only if every mode listed at the size is: a 720-wide panel that takes a mode
    // sent as listed is matched at its own size, whatever the list's order.
    let carried = || listed().map(|mode| size(&repeated_form(mode)));
    if carried().any(|carried| carried == stated) {
        return Some(stated);
    }
    Some(carried().next().unwrap_or(stated))
}

/// The picture aspect of the CE format `mode` is, or `None` if it has no VIC.
fn ce_aspect(mode: &VideoMode) -> Option<PictureAspect> {
    vic_to_mode(mode_to_vic(mode).ok()?.vic)?.picture_aspect
}

/// A size with what orders it: its pixel count, its height, its width.
type Sized = (u32, u16, u16);

fn sized(of: (u16, u16)) -> Sized {
    (area(of), of.1, of.0)
}

/// Finds the native size among accepted modes fed one at a time, with no storage.
pub(super) struct NativeFold<'s> {
    setting: NativeSize,
    sink: &'s SinkCapabilities<'s>,
    stated: Option<(u16, u16)>,
    /// The sink's preferred mode as the link carries it, which is how accepted modes are held.
    preferred: Option<VideoMode>,
    preferred_aspect: Option<PictureAspect>,
    stated_accepted: bool,
    preferred_accepted: bool,
    /// The largest accepted, ordered by pixel count, then height, so that of equal pixel
    /// counts no size is "taller than native".
    largest: Option<Sized>,
    /// The largest accepted CE format of the preferred mode's aspect that is larger than it.
    larger_ce: Option<Sized>,
    /// The largest accepted size the DisplayID marks preferred, with the mark's place in the
    /// sink's list: of equal pixel counts the later.
    marked: Option<(u32, usize, (u16, u16))>,
}

impl<'s> NativeFold<'s> {
    pub(super) fn new(setting: NativeSize, sink: &'s SinkCapabilities<'s>) -> Self {
        let preferred = sink.preference.preferred.map(repeated_form);
        let preferred_aspect = preferred.as_ref().and_then(ce_aspect);
        Self {
            setting,
            sink,
            stated: stated_size(sink),
            preferred,
            preferred_aspect,
            stated_accepted: false,
            preferred_accepted: false,
            largest: None,
            larger_ce: None,
            marked: None,
        }
    }

    /// Takes the mode of an accepted configuration.
    pub(super) fn add(&mut self, mode: &VideoMode) {
        let added = size(mode);
        self.stated_accepted |= self.stated == Some(added);
        self.preferred_accepted |= self.preferred.as_ref().map(size) == Some(added);
        self.largest = self.largest.max(Some(sized(added)));
        if let (Some(preferred), Some(aspect)) = (&self.preferred, self.preferred_aspect) {
            if area(added) > pixel_area(preferred) && ce_aspect(mode) == Some(aspect) {
                self.larger_ce = self.larger_ce.max(Some(sized(added)));
            }
        }
        for (position, marked) in displayid_preferred(self.sink).enumerate() {
            if size(&repeated_form(marked)) == added {
                self.marked = self.marked.max(Some((area(added), position, added)));
            }
        }
    }

    /// The native size, or `None` if no mode was added.
    pub(super) fn finish(self) -> Option<NativeSizeFound> {
        let (_, height, width) = self.largest?;
        let largest = NativeSizeFound::new((width, height), NativeFrom::Largest);
        let preferred = self.preferred.as_ref().map(size);
        let preferred_accepted = preferred.filter(|_| self.preferred_accepted);

        Some(match self.setting {
            NativeSize::LargestAccepted => largest,
            NativeSize::Preferred => preferred_accepted.map_or(largest, |size| {
                NativeSizeFound::new(size, NativeFrom::Preferred)
            }),
            NativeSize::Derived => {
                if let Some(stated) = self.stated.filter(|_| self.stated_accepted) {
                    return Some(NativeSizeFound::new(stated, NativeFrom::Stated));
                }
                let stated_preference = preferred_accepted.map(|preferred| {
                    self.larger_ce.map_or_else(
                        || NativeSizeFound::new(preferred, NativeFrom::Preferred),
                        |(_, height, width)| {
                            NativeSizeFound::new((width, height), NativeFrom::LargerCeFormat)
                        },
                    )
                });
                // Larger than the preferred mode whether or not that one is accepted: a small
                // marked mode must not take the place of a larger preference the source
                // cannot drive.
                let larger_displayid = self.marked.filter(|&(marked, ..)| {
                    preferred.is_none_or(|other| marked > area(other))
                        && stated_preference.is_none_or(|other| marked > area(other.size))
                });
                larger_displayid
                    .map(|(.., size)| NativeSizeFound::new(size, NativeFrom::DisplayIdPreferred))
                    .or(stated_preference)
                    .unwrap_or(largest)
            }
        })
    }
}
