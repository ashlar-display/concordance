//! Modes sent with their pixels repeated.

/// Whether widths `a` and `b` differ as a pixel-repeated mode's two widths do: one is a
/// multiple of the other. Where they do not, the two are no two forms of one mode, and the
/// VIC lookup that would say so is not made.
pub(crate) fn may_repeat(a: u16, b: u16) -> bool {
    let (narrow, wide) = (a.min(b), a.max(b));
    narrow != wide && narrow != 0 && wide % narrow == 0
}

#[cfg(test)]
mod tests {
    use super::may_repeat;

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
