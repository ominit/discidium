use std::collections::BTreeSet;

use super::*;

#[test]
fn each_permission_is_listed_once() {
    let bits: BTreeSet<u64> = PERMISSIONS.iter().map(|known| known.bit.0).collect();
    let labels: BTreeSet<&str> = PERMISSIONS.iter().map(|known| known.label).collect();
    assert_eq!(bits.len(), PERMISSIONS.len());
    assert_eq!(labels.len(), PERMISSIONS.len());
}
