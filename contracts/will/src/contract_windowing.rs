//! Time-window contract operations (#975).
//!
//! Windows are half-open `[start, end)` in unix seconds, so adjacent windows
//! never double-count an event on the boundary.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    Tumbling,
    Sliding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub start: u64,
    pub end: u64,
    pub kind: WindowKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowAggregate {
    pub count: u32,
    pub sum: i128,
    pub min: Option<i128>,
    pub max: Option<i128>,
}

/// Align `ts` into a tumbling window of `size` seconds (> 0).
pub fn tumbling_window(ts: u64, size: u64) -> Option<Window> {
    if size == 0 {
        return None;
    }
    let start = (ts / size) * size;
    Some(Window {
        start,
        end: start.saturating_add(size),
        kind: WindowKind::Tumbling,
    })
}

/// Build a sliding window of `size` seconds ending at `ts` (clamped at 0).
pub fn sliding_window(ts: u64, size: u64) -> Option<Window> {
    if size == 0 {
        return None;
    }
    Some(Window {
        start: ts.saturating_sub(size),
        end: ts,
        kind: WindowKind::Sliding,
    })
}

/// Half-open membership: `start <= ts < end` (empty windows match nothing).
pub fn contains(window: Window, ts: u64) -> bool {
    window.start <= ts && ts < window.end
}

/// Aggregate observations whose timestamps fall in `window`.
pub fn aggregate_window(rows: &[(u64, i128)], window: Window) -> WindowAggregate {
    let mut count = 0u32;
    let mut sum = 0i128;
    let mut min: Option<i128> = None;
    let mut max: Option<i128> = None;
    for &(ts, value) in rows {
        if !contains(window, ts) {
            continue;
        }
        count = count.saturating_add(1);
        sum = sum.saturating_add(value);
        min = Some(min.map_or(value, |m| m.min(value)));
        max = Some(max.map_or(value, |m| m.max(value)));
    }
    WindowAggregate {
        count,
        sum,
        min,
        max,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tumbling_and_sliding_windows_handle_boundaries_and_zero_size() {
        assert_eq!(tumbling_window(10, 0), None);
        assert_eq!(sliding_window(10, 0), None);
        assert_eq!(
            tumbling_window(95, 10),
            Some(Window {
                start: 90,
                end: 100,
                kind: WindowKind::Tumbling
            })
        );
        assert_eq!(
            sliding_window(5, 20),
            Some(Window {
                start: 0,
                end: 5,
                kind: WindowKind::Sliding
            })
        );
    }

    #[test]
    fn aggregate_respects_half_open_edges_and_empty_windows() {
        let rows = [(90u64, 5i128), (99, 10), (100, 99)];
        let window = tumbling_window(95, 10).unwrap();
        let agg = aggregate_window(&rows, window);
        assert_eq!(
            agg,
            WindowAggregate {
                count: 2,
                sum: 15,
                min: Some(5),
                max: Some(10)
            }
        );
        let empty = Window {
            start: 10,
            end: 10,
            kind: WindowKind::Sliding,
        };
        assert!(!contains(empty, 10));
        assert_eq!(aggregate_window(&rows, empty).count, 0);
    }
}
