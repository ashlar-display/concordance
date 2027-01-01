use super::*;

/// A warning that is a number and the facts it states.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Numbered(usize, RankFacts);

impl core::fmt::Display for Numbered {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl ConfigWarning for Numbered {
    fn facts(&self) -> RankFacts {
        self.1
    }
}

const fn plain(number: usize) -> Numbered {
    Numbered(number, RankFacts::empty())
}

#[test]
fn warnings_keep_order_and_count() {
    let mut w = Warnings::default();
    assert!(w.is_empty());
    assert_eq!(w.facts(), RankFacts::empty());
    w.push(plain(1));
    w.push(plain(2));
    assert!(w.iter().map(|w| w.0).eq([1, 2]));
    assert_eq!((w.len(), w.dropped()), (2, 0));
    assert_eq!(w.facts(), RankFacts::empty());
}

#[test]
fn the_facts_are_those_of_every_warning() {
    let mut w = Warnings::new();
    w.push(Numbered(1, RankFacts::FRL_MARGINAL));
    w.push(plain(2));
    w.push(Numbered(3, RankFacts::HDR_NOT_MET));
    assert_eq!(
        w.facts(),
        RankFacts::FRL_MARGINAL.union(RankFacts::HDR_NOT_MET)
    );
}

#[cfg(not(any(feature = "alloc", feature = "std")))]
#[test]
fn warnings_beyond_capacity_are_counted_and_their_facts_kept() {
    let mut w = Warnings::new();
    for i in 0..MAX_WARNINGS {
        w.push(plain(i));
    }
    assert_eq!(w.facts(), RankFacts::empty());
    w.push(Numbered(8, RankFacts::TIMING_ESTIMATED));
    w.push(plain(9));
    w.push(Numbered(10, RankFacts::VRR_NOT_MET));
    assert_eq!((w.len(), w.dropped()), (MAX_WARNINGS, 3));
    assert_eq!(
        w.facts(),
        RankFacts::TIMING_ESTIMATED.union(RankFacts::VRR_NOT_MET)
    );
}

#[test]
fn violations_first_and_completeness() {
    let mut v = Violations::new('a');
    v.push('b');
    assert_eq!(*v.first(), 'a');
    assert!(!v.is_empty());
    assert!(v.is_complete());
    #[cfg(any(feature = "alloc", feature = "std"))]
    assert_eq!((v.len(), v.dropped()), (2, 0));
    #[cfg(not(any(feature = "alloc", feature = "std")))]
    assert_eq!((v.len(), v.dropped()), (1, 1));
    assert!(!Violations::new('a').stopped_early().is_complete());
}
