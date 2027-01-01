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
    assert!(!w.is_empty());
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

#[cfg(feature = "serde")]
mod wire {
    use super::*;
    use serde_json::{Value, json};

    /// Whether this build stores every entry.
    const ALL_STORED: bool = cfg!(any(feature = "alloc", feature = "std"));

    #[test]
    fn warnings_are_written_with_the_count_and_the_facts() {
        let mut warnings: Warnings<u8> = Warnings::new();
        assert_eq!(
            serde_json::to_value(&warnings).unwrap(),
            json!({ "warnings": [], "dropped": 0, "facts": serde_json::to_value(RankFacts::empty()).unwrap() })
        );
        // The facts are read as written, whatever the entries.
        let facts = RankFacts::HDR_NOT_MET.union(RankFacts::CUSTOM);
        let json = json!({
            "warnings": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
            "dropped": 1,
            "facts": serde_json::to_value(facts).unwrap(),
        });
        warnings = serde_json::from_value(json).unwrap();
        assert_eq!(warnings.facts(), facts);
        let (kept, dropped) = if ALL_STORED { (10, 1) } else { (8, 3) };
        assert_eq!((warnings.len(), warnings.dropped()), (kept, dropped));
        assert!(warnings.iter().copied().eq((1..=10).take(kept)));
        let back = serde_json::to_value(&warnings).unwrap();
        assert_eq!(back["dropped"], dropped);
    }

    /// One bit of the caller's own comes back as it was.
    #[test]
    fn a_custom_fact_reads_back() {
        let facts = RankFacts::from_bits_retain(1 << 30).union(RankFacts::FRL_MARGINAL);
        let json = serde_json::to_string(&facts).unwrap();
        assert_eq!(serde_json::from_str::<RankFacts>(&json).unwrap(), facts);
    }

    #[test]
    fn violations_are_written_with_the_count_and_whether_they_are_all() {
        let one = Violations::new(7u8).stopped_early();
        let json = serde_json::to_value(&one).unwrap();
        assert_eq!(
            json,
            json!({ "violations": [7], "dropped": 0, "complete": false })
        );
        assert_eq!(serde_json::from_value::<Violations<u8>>(json).unwrap(), one);

        let json = json!({ "violations": [7, 8, 9], "dropped": 2, "complete": true });
        let read: Violations<u8> = serde_json::from_value(json).unwrap();
        let (kept, dropped) = if ALL_STORED { (3, 2) } else { (1, 4) };
        assert_eq!((read.len(), read.dropped()), (kept, dropped));
        assert_eq!(*read.first(), 7);
        assert!(read.is_complete());
    }

    #[test]
    fn a_rejection_without_a_violation_is_refused() {
        let json: Value = json!({ "violations": [], "dropped": 0, "complete": true });
        assert!(serde_json::from_value::<Violations<u8>>(json).is_err());
    }
}
