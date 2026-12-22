//! The values a group draws: shares of a 100% stack, the bottom and top
//! of each point in a stack, and the extremes the value axis must show.

use super::read::{Group, Grouping};

/// The lowest and highest values drawn, stacks summed.
pub(super) fn extent<'g>(groups: impl IntoIterator<Item = &'g Group>, count: usize) -> (f64, f64) {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for group in groups {
        let stacked = matches!(group.grouping, Grouping::Stacked | Grouping::Percent);
        if stacked {
            for i in 0..count {
                let (mut up, mut down) = (0.0, 0.0);
                for s in &group.series {
                    match s.values.get(i).copied().flatten() {
                        Some(v) if v >= 0.0 => up += v,
                        Some(v) => down += v,
                        None => {}
                    }
                }
                low = low.min(down);
                high = high.max(up);
            }
        } else {
            for v in group.series.iter().flat_map(|s| s.values.iter().flatten()) {
                low = low.min(*v);
                high = high.max(*v);
            }
        }
    }
    if low > high { (0.0, 1.0) } else { (low, high) }
}

/// Values of a group's series, made shares for a 100% stack.
pub(super) fn shares(group: &Group, count: usize) -> Vec<Vec<Option<f64>>> {
    let values: Vec<Vec<Option<f64>>> = group
        .series
        .iter()
        .map(|s| {
            (0..count)
                .map(|i| s.values.get(i).copied().flatten())
                .collect()
        })
        .collect();
    if group.grouping != Grouping::Percent {
        return values;
    }
    let totals: Vec<f64> = (0..count)
        .map(|i| values.iter().filter_map(|v| v[i]).map(f64::abs).sum())
        .collect();
    values
        .into_iter()
        .map(|v| {
            v.into_iter()
                .enumerate()
                .map(|(i, x)| x.map(|x| if totals[i] > 0.0 { x / totals[i] } else { 0.0 }))
                .collect()
        })
        .collect()
}

/// Bottom and top of each point in a stack (or from zero).
pub(super) fn spans(
    group: &Group,
    values: &[Vec<Option<f64>>],
    count: usize,
) -> Vec<Vec<Option<(f64, f64)>>> {
    let stacked = matches!(group.grouping, Grouping::Stacked | Grouping::Percent);
    let mut up = vec![0.0; count];
    let mut down = vec![0.0; count];
    values
        .iter()
        .map(|series| {
            (0..count)
                .map(|i| {
                    let v = series[i]?;
                    if !stacked {
                        return Some((0.0, v));
                    }
                    let base = if v >= 0.0 { &mut up[i] } else { &mut down[i] };
                    let from = *base;
                    *base += v;
                    Some((from, *base))
                })
                .collect()
        })
        .collect()
}
