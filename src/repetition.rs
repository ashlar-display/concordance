//! Modes sent with their pixels repeated.

use display_types::{VideoMode, repeated_form};

/// The width of every pixel-repeated format's unrepeated form.
const UNREPEATED_WIDTH: u16 = 720;

/// The active heights of those forms.
const UNREPEATED_HEIGHTS: [u16; 4] = [240, 288, 480, 576];

/// `mode` as the link carries it, where that is not `mode` itself: the [`repeated_form`] of
/// an unrepeated form of a pixel-repeated VIC. The VIC lookup is made only for a size some
/// such format has, since this runs for every candidate.
pub(crate) fn link_form(mode: &VideoMode) -> Option<VideoMode> {
    if mode.width != UNREPEATED_WIDTH || !UNREPEATED_HEIGHTS.contains(&mode.height) {
        return None;
    }
    let form = repeated_form(mode);
    (form != *mode).then_some(form)
}

/// Whether widths `a` and `b` differ as a pixel-repeated mode's two widths do: one is a
/// multiple of the other. Where they do not, the two are no two forms of one mode, and the
/// VIC lookup that would say so is not made.
pub(crate) fn may_repeat(a: u16, b: u16) -> bool {
    let (narrow, wide) = (a.min(b), a.max(b));
    narrow != wide && narrow != 0 && wide % narrow == 0
}

#[cfg(test)]
mod tests {
    use super::{link_form, may_repeat};
    use display_types::cea861::vic_to_mode;
    use display_types::{VideoMode, repeated_form};

    /// `mode` with its horizontal values and clock divided by `factor`.
    fn narrowed(mode: &VideoMode, factor: u16) -> VideoMode {
        let mut narrow = mode.clone();
        narrow.width /= factor;
        narrow.h_front_porch /= factor;
        narrow.h_sync_width /= factor;
        narrow.h_blank = narrow.h_blank.map(|blank| blank / factor);
        narrow.pixel_clock_khz = narrow
            .pixel_clock_khz
            .map(|clock| clock / u32::from(factor));
        narrow
    }

    /// The sizes the helper looks up are those some VIC's unrepeated form has.
    #[test]
    fn the_helper_is_repeated_form_for_every_vic_in_both_forms() {
        let mut widened = 0;
        for vic in 0..=u8::MAX {
            let Some(listed) = vic_to_mode(vic) else {
                continue;
            };
            let narrow = (2..=12)
                .filter(|factor| listed.width % factor == 0)
                .map(|factor| narrowed(&listed, factor));
            for mode in narrow.chain([listed.clone()]) {
                let form = repeated_form(&mode);
                assert_eq!(link_form(&mode).unwrap_or(mode.clone()), form, "VIC {vic}");
                assert_eq!(link_form(&mode).is_some(), form != mode, "VIC {vic}");
                widened += usize::from(form != mode);
            }
        }
        assert!(widened >= 32, "{widened}");
    }

    #[test]
    fn only_a_width_and_a_multiple_of_it_can_be_two_forms() {
        assert!(may_repeat(720, 1440));
        assert!(may_repeat(1440, 720));
        assert!(may_repeat(720, 2880));
        assert!(!may_repeat(1440, 1440));
        assert!(!may_repeat(1280, 1920));
        assert!(!may_repeat(0, 1440));
        assert!(!may_repeat(1440, 0));
        assert!(!may_repeat(0, 0));
    }
}
