use super::*;

#[test]
fn a_list_keeps_the_order_pushed() {
    let mut list = Bounded::<u8, 3>::new();
    assert!(list.is_empty());
    list.push(2);
    list.push(1);
    assert!(!list.is_empty());
    assert!(list.iter().eq(&[2, 1]));
    assert_eq!((list.len(), list.dropped()), (2, 0));
}

#[cfg(any(feature = "alloc", feature = "std"))]
#[test]
fn with_alloc_every_entry_is_kept() {
    let mut list = Bounded::<u8, 1>::new();
    list.push(1);
    list.push(2);
    assert_eq!((list.len(), list.dropped()), (2, 0));
    assert_eq!(list.into_vec(), [1, 2]);
}

#[cfg(not(any(feature = "alloc", feature = "std")))]
#[test]
fn without_alloc_what_does_not_fit_is_counted() {
    let mut list = Bounded::<u8, 2>::new();
    for item in 1..=4 {
        list.push(item);
    }
    assert!(list.iter().eq(&[1, 2]));
    assert_eq!((list.len(), list.dropped()), (2, 2));
    list.add_dropped(u16::MAX);
    assert_eq!(list.dropped(), u16::MAX);
}

#[cfg(not(any(feature = "alloc", feature = "std")))]
#[test]
fn a_list_of_none_that_dropped_is_not_empty() {
    let mut list = Bounded::<u8, 0>::new();
    list.push(1);
    assert!(!list.is_empty());
    assert_eq!((list.len(), list.dropped()), (0, 1));
}

#[cfg(feature = "serde")]
#[test]
fn what_is_read_is_a_sequence() {
    let refused = serde_json::from_str::<Bounded<u8, 2>>("1").unwrap_err();
    assert!(alloc::format!("{refused}").contains("expected a sequence"));
}
