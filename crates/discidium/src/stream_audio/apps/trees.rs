use std::collections::{BTreeMap, BTreeSet};

pub(super) type Parents = BTreeMap<u32, u32>;

fn ancestors(pid: u32, parents: &Parents) -> impl Iterator<Item = u32> + '_ {
    std::iter::successors(Some(pid), |id| parents.get(id).copied().filter(|p| *p != 0))
        .take(parents.len() + 1)
}

pub(super) fn roots(
    candidates: impl IntoIterator<Item = u32>,
    excluded: &BTreeSet<u32>,
    parents: &Parents,
) -> BTreeSet<u32> {
    let forbidden: BTreeSet<_> = excluded
        .iter()
        .flat_map(|&pid| ancestors(pid, parents))
        .collect();
    let allowed: BTreeSet<_> = candidates
        .into_iter()
        .filter(|&pid| {
            pid != 0
                && !forbidden.contains(&pid)
                && !ancestors(pid, parents).any(|id| excluded.contains(&id))
        })
        .collect();
    allowed
        .iter()
        .copied()
        .filter(|&pid| {
            !ancestors(pid, parents)
                .skip(1)
                .any(|id| allowed.contains(&id))
        })
        .collect()
}

#[cfg(test)]
mod tests;
