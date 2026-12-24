//! Offset and cursor pagination with total count for will listings (#973).
use soroban_sdk::{Env, IntoVal, TryFromVal, Val, Vec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffsetPage<T: Clone + IntoVal<Env, Val> + TryFromVal<Env, Val>> {
    pub items: Vec<T>,
    pub total: u32,
    pub offset: u32,
    pub limit: u32,
    pub has_more: bool,
}

/// Return one offset-based page plus the total catalog count.
pub fn paginate_offset<T: Clone + IntoVal<Env, Val> + TryFromVal<Env, Val>>(
    env: &Env,
    items: &[T],
    offset: u32,
    limit: u32,
) -> OffsetPage<T> {
    let total = items.len() as u32;
    let start = (offset as usize).min(items.len());
    let end = start.saturating_add(limit as usize).min(items.len());
    let mut page = Vec::new(env);
    for item in &items[start..end] {
        page.push_back(item.clone());
    }
    OffsetPage {
        items: page,
        total,
        offset,
        limit,
        has_more: end < items.len(),
    }
}

/// Return up to `limit` items strictly after `cursor` (by `key`), or the first
/// page when `cursor` is `None`. Cursors are stable under appends.
pub fn paginate_cursor<T: Clone + IntoVal<Env, Val> + TryFromVal<Env, Val>, K: Ord>(
    env: &Env,
    items: &[T],
    cursor: Option<&K>,
    limit: u32,
    key: impl Fn(&T) -> K,
) -> Vec<T> {
    // `items` must be ordered by `key` (as will catalogs are); continuation
    // starts at the first item strictly greater than `cursor`.
    let mut out = Vec::new(env);
    let mut started = cursor.is_none();
    for item in items {
        if !started {
            if cursor.is_none_or(|c| key(item) > *c) {
                started = true;
            } else {
                continue;
            }
        }
        if out.len() >= limit {
            break;
        }
        out.push_back(item.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::Env;

    #[test]
    fn offset_pages_cover_catalog_with_total_count() {
        let env = Env::default();
        let items = [10u32, 20, 30, 40, 50];
        let p1 = paginate_offset(&env, &items, 0, 2);
        assert_eq!(p1.total, 5);
        assert_eq!(p1.items.len(), 2);
        assert!(p1.has_more);
        let p2 = paginate_offset(&env, &items, 2, 2);
        assert_eq!(p2.items.get(0), Some(30));
        assert!(p2.has_more);
        let p3 = paginate_offset(&env, &items, 4, 2);
        assert_eq!(p3.items.len(), 1);
        assert!(!p3.has_more);
    }

    #[test]
    fn cursor_pagination_is_gap_free_and_handles_overflow_offsets() {
        let env = Env::default();
        let items = [1u32, 2, 3, 4, 5];
        let page1 = paginate_cursor(&env, &items, None, 2, |x| *x);
        assert_eq!(page1.len(), 2);
        let last = page1.get(1).unwrap();
        let page2 = paginate_cursor(&env, &items, Some(&last), 2, |x| *x);
        assert_eq!(page2.get(0), Some(3));
        assert_eq!(page2.get(1), Some(4));
        let empty = paginate_offset(&env, &items, u32::MAX, 10);
        assert_eq!(empty.items.len(), 0);
        assert_eq!(empty.total, 5);
    }
}
