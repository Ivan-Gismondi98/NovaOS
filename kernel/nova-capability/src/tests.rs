use alloc::sync::Arc;

use super::*;

const ALL: Rights = Rights(u32::MAX);

#[test]
fn closed_handles_never_come_back() {
    let mut table = HandleTable::new(4);
    let mut old = Vec::new();
    for value in 0..100 {
        let handle = table.insert(Capability::new(value, ALL)).unwrap();
        assert_ne!(handle, 0);
        assert!(!old.contains(&handle));
        assert_eq!(table.get(handle).unwrap().check(ALL), Ok(&value));
        assert_eq!(*table.remove(handle).unwrap().object(), value);
        old.push(handle);
        for handle in &old {
            assert_eq!(table.get(*handle).err(), Some(CapabilityError::Invalid));
            assert_eq!(table.remove(*handle).err(), Some(CapabilityError::Invalid));
        }
    }
    for handle in [0, 1, u64::MAX, 1 << 16 | 3] {
        assert_eq!(table.get(handle).err(), Some(CapabilityError::Invalid));
    }
}

#[test]
fn the_limit_counts_open_handles() {
    let object = Arc::new(());
    let mut table = HandleTable::new(3);
    let handles: Vec<_> = (0..3)
        .map(|_| {
            table
                .insert(Capability::new(Arc::clone(&object), ALL))
                .unwrap()
        })
        .collect();
    assert_eq!(table.available(), 0);
    let refused = Capability::new(Arc::clone(&object), ALL);
    assert_eq!(table.insert(refused), Err(CapabilityError::Limit));
    table.remove(handles[1]).unwrap();
    assert_eq!(table.available(), 1);
    assert_eq!(Arc::strong_count(&object), 3);
    drop(table);
    assert_eq!(Arc::strong_count(&object), 1);
}

#[test]
fn rights_only_shrink() {
    let original = Capability::new(1, Rights::DUPLICATE | Rights::WAIT);
    assert_eq!(original.check(Rights::SIGNAL), Err(CapabilityError::Rights));
    assert_eq!(
        original.derive(Rights::WAIT | Rights::SIGNAL).err(),
        Some(CapabilityError::Rights)
    );
    let copy = original.derive(Rights::WAIT).unwrap();
    assert_eq!(copy.check(Rights::WAIT), Ok(&1));
    assert_eq!(
        copy.derive(Rights::NONE).err(),
        Some(CapabilityError::Rights)
    );
}

#[test]
fn revocation_reaches_every_descendant_and_nobody_else() {
    let original = Capability::new(1, ALL);
    let sibling = original.derive(ALL).unwrap();
    let child = original.derive(ALL).unwrap();
    let grandchild = child.derive(ALL).unwrap();

    child.revoke_derived();
    assert_eq!(
        grandchild.check(Rights::NONE),
        Err(CapabilityError::Revoked)
    );
    assert_eq!(grandchild.derive(ALL).err(), Some(CapabilityError::Revoked));
    assert!(child.check(ALL).is_ok());
    // Le derivazioni successive alla revoca sono valide.
    let next = child.derive(ALL).unwrap();
    assert!(next.check(ALL).is_ok());

    original.revoke_derived();
    for capability in [&sibling, &child, &next] {
        assert_eq!(capability.check(ALL), Err(CapabilityError::Revoked));
    }
    // Vale anche dopo la scomparsa degli intermediari.
    drop(child);
    assert_eq!(next.check(ALL), Err(CapabilityError::Revoked));
    assert!(original.check(ALL).is_ok());
}

#[test]
fn derivation_depth_is_limited() {
    let mut capability = Capability::new(1, ALL);
    for _ in 0..MAX_DEPTH {
        capability = capability.derive(ALL).unwrap();
    }
    assert_eq!(capability.derive(ALL).err(), Some(CapabilityError::Limit));
}

#[test]
fn unwanted_objects_leave_together_and_their_handles_die() {
    let mut table = HandleTable::new(4);
    let handles = [1, 2, 3, 4].map(|object| table.insert(Capability::new(object, ALL)).unwrap());
    let removed = table.remove_unless(|object| object % 2 == 0).unwrap();
    assert!(removed.iter().map(Capability::object).eq(&[1, 3]));
    assert_eq!(table.available(), 2);
    assert!(table.get(handles[1]).is_ok() && table.get(handles[3]).is_ok());
    // Il posto si riusa, il numero no.
    let next = table.insert(Capability::new(6, ALL)).unwrap();
    assert_ne!(next, handles[0]);
    for lost in [handles[0], handles[2]] {
        assert_eq!(table.get(lost).err(), Some(CapabilityError::Invalid));
    }
}
