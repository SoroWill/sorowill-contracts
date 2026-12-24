//! Aggregation, grouping and sorting helpers for contract data (#974).
use soroban_sdk::{Env, Vec};

/// Sum an integer slice with checked arithmetic (returns `None` on overflow).
pub fn checked_sum(values: &[i128]) -> Option<i128> {
    values.iter().try_fold(0i128, |acc, v| acc.checked_add(*v))
}

/// Average of the values, or `None` when empty.
pub fn mean(values: &[i128]) -> Option<i128> {
    if values.is_empty() {
        return None;
    }
    checked_sum(values).map(|s| s / values.len() as i128)
}

/// Group `(key, value)` pairs by key, returning one `(key, count, sum)` per group
/// in first-seen order (deterministic without a hasher).
pub fn group_and_sum(env: &Env, rows: &[(u32, i128)]) -> Vec<(u32, u32, i128)> {
    let mut out: Vec<(u32, u32, i128)> = Vec::new(env);
    for &(key, value) in rows {
        let mut found = false;
        for i in 0..out.len() {
            let (k, count, sum) = out.get(i).unwrap();
            if k == key {
                out.set(i, (key, count.saturating_add(1), sum.saturating_add(value)));
                found = true;
                break;
            }
        }
        if !found {
            out.push_back((key, 1, value));
        }
    }
    out
}

/// Sort a mutable slice by `(key, id)` ascending for a deterministic order.
pub fn sort_rows(rows: &mut [(u32, u32, i128)]) {
    rows.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::Env;

    #[test]
    fn sum_and_mean_handle_empty_and_values() {
        assert_eq!(checked_sum(&[]), Some(0));
        assert_eq!(checked_sum(&[1, 2, 3]), Some(6));
        assert_eq!(mean(&[2, 4, 6]), Some(4));
        assert_eq!(mean(&[]), None);
        assert_eq!(checked_sum(&[i128::MAX, 1]), None);
    }

    #[test]
    fn group_sum_and_sort_are_deterministic() {
        let env = Env::default();
        let rows = [(2u32, 10i128), (1, 5), (2, 20), (1, 15)];
        let mut grouped: std::vec::Vec<(u32, u32, i128)> =
            group_and_sum(&env, &rows).iter().collect();
        sort_rows(&mut grouped);
        assert_eq!(grouped, vec![(1, 2, 20), (2, 2, 30)]);
    }
}
