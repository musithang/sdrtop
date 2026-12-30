// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A few unknowns from many readings, some of them wrong.
//!
//! Least squares lets one bad reading pull as hard as it is bad. Here a
//! reading pulls by its distance only up to its scale and by a constant from
//! there on (the "soft L1" loss), got by weighing and solving again.

/// Solve `a x = b` for a symmetric positive `a`. `None` where the readings do
/// not settle every unknown.
pub(super) fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for i in 0..N {
        let pivot = (i..N).max_by(|p, q| a[*p][i].abs().total_cmp(&a[*q][i].abs()))?;
        a.swap(i, pivot);
        b.swap(i, pivot);
        if a[i][i].abs() < 1e-12 || !a[i][i].is_finite() {
            return None;
        }
        for r in i + 1..N {
            let f = a[r][i] / a[i][i];
            let row = a[i];
            for (x, y) in a[r].iter_mut().zip(row).skip(i) {
                *x -= f * y;
            }
            b[r] -= f * b[i];
        }
    }
    let mut x = [0.0; N];
    for i in (0..N).rev() {
        let known: f64 = (i + 1..N).map(|k| a[i][k] * x[k]).sum();
        x[i] = (b[i] - known) / a[i][i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// What a reading `r` scales off weighs.
pub(super) fn weight(r: f64) -> f64 {
    1.0 / (1.0 + r * r).sqrt()
}

/// What it costs.
pub(super) fn cost(r: f64) -> f64 {
    (1.0 + r * r).sqrt() - 1.0
}

/// The `x` that makes the readings `off(x)` smallest, each already divided by
/// its scale, from `x` and with `small` the step each unknown is tried by.
/// Every unknown is solved in units of its step.
pub(super) fn robust<const N: usize>(
    mut x: [f64; N],
    small: [f64; N],
    mut off: impl FnMut(&[f64; N], &mut Vec<f64>),
) -> Option<[f64; N]> {
    let total = |r: &[f64]| r.iter().map(|r| cost(*r)).sum::<f64>();
    let mut r = Vec::new();
    let mut beside: [Vec<f64>; N] = std::array::from_fn(|_| Vec::new());
    off(&x, &mut r);
    let mut now = total(&r);
    for _ in 0..40 {
        for (i, b) in beside.iter_mut().enumerate() {
            let mut moved = x;
            moved[i] += small[i];
            off(&moved, b);
        }
        let mut a = [[0.0; N]; N];
        let mut b = [0.0; N];
        for (k, r) in r.iter().enumerate() {
            let w = weight(*r);
            let slope: [f64; N] = std::array::from_fn(|i| beside[i][k] - r);
            for i in 0..N {
                b[i] -= w * slope[i] * r;
                for j in 0..N {
                    a[i][j] += w * slope[i] * slope[j];
                }
            }
        }
        let step = solve(a, b)?;
        // Whole, or half, or a quarter: whatever makes it better.
        let mut part = 1.0;
        let better = loop {
            let moved = std::array::from_fn(|i| x[i] + part * step[i] * small[i]);
            off(&moved, &mut r);
            let then = total(&r);
            if then <= now {
                break Some((moved, then));
            }
            part *= 0.5;
            if part < 1e-3 {
                break None;
            }
        };
        let Some((moved, then)) = better else {
            return Some(x);
        };
        let settled = now - then <= 1e-9 * now;
        (x, now) = (moved, then);
        if settled {
            return Some(x);
        }
    }
    Some(x)
}

/// The middle value.
pub(super) fn median(mut v: Vec<f64>) -> Option<f64> {
    let mid = v.len() / 2;
    (!v.is_empty()).then(|| *v.select_nth_unstable_by(mid, f64::total_cmp).1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_found_through_readings_a_fifth_of_which_are_wrong() {
        let at = |x: f64| {
            if (x as i32) % 5 == 0 {
                900.0
            } else {
                3.0 + 0.5 * x
            }
        };
        let got = robust([0.0, 0.0], [1e-3, 1e-3], |p, out| {
            out.clear();
            out.extend((0..100).map(|i| {
                let x = i as f64;
                (p[0] + p[1] * x - at(x)) / 0.1
            }));
        })
        .unwrap();
        assert!(
            (got[0] - 3.0).abs() < 0.2 && (got[1] - 0.5).abs() < 0.01,
            "{got:?}"
        );
    }

    #[test]
    fn what_the_readings_do_not_settle_is_not_answered() {
        assert_eq!(solve([[1.0, 1.0], [1.0, 1.0]], [2.0, 2.0]), None);
        assert_eq!(median(vec![]), None);
    }
}
