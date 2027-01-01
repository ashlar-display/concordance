use super::*;
use display_types::{TimingCode, Vic};

/// The source of VIC `vic`, which tells entries apart.
fn source(vic: u16) -> ModeSource {
    ModeSource::Table(TimingCode::Vic(Vic::new(vic)))
}

#[test]
fn sources_are_in_the_order_pushed() {
    let mut sources = PermittingSources::default();
    assert!(sources.is_empty());
    sources.push(source(2));
    sources.push(source(1));
    assert!(!sources.is_empty());
    assert!(sources.iter().eq(&[source(2), source(1)]));
    assert_eq!((sources.len(), sources.dropped()), (2, 0));
}

#[cfg(not(any(feature = "alloc", feature = "std")))]
#[test]
fn without_alloc_the_first_eight_are_kept() {
    let mut sources = PermittingSources::new();
    for vic in 1..=10 {
        sources.push(source(vic));
    }
    assert!(sources.iter().eq(&[
        source(1),
        source(2),
        source(3),
        source(4),
        source(5),
        source(6),
        source(7),
        source(8),
    ]));
    assert_eq!((sources.len(), sources.dropped()), (8, 2));
}

#[cfg(feature = "serde")]
mod wire {
    use super::*;

    /// `count` sources as they are written.
    fn written(count: u16) -> serde_json::Value {
        serde_json::to_value((1..=count).map(source).collect::<alloc::vec::Vec<_>>()).unwrap()
    }

    #[test]
    fn the_shape_is_the_same_in_every_build() {
        let mut sources = PermittingSources::new();
        sources.push(source(1));
        let json = serde_json::to_value(&sources).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "sources": written(1), "dropped": 0 })
        );
        let back: PermittingSources = serde_json::from_value(json).unwrap();
        assert_eq!(back, sources);
    }

    #[test]
    fn more_entries_than_fit_are_counted_as_dropped() {
        let json = serde_json::json!({ "sources": written(10), "dropped": 3 });
        let read: PermittingSources = serde_json::from_value(json).unwrap();
        let (kept, dropped) = if cfg!(any(feature = "alloc", feature = "std")) {
            (10, 3)
        } else {
            (8, 5)
        };
        assert_eq!((read.len(), read.dropped()), (kept, dropped));
    }

    #[test]
    fn dropped_defaults_to_zero() {
        let read: PermittingSources = serde_json::from_str(r#"{"sources":[]}"#).unwrap();
        assert_eq!(read, PermittingSources::new());
    }
}
