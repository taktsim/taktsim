//! Small systems of linear equations: one row per fitted value.

/// The solution of `a` · x = `b` for a symmetric `a` that is positive definite (Cholesky), or
/// `None` if it is not. Only `+ − × ÷` and `sqrt`, so the same on every platform (ADR-0013).
pub(crate) fn solve(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let size = b.len();
    let mut root = vec![vec![0.0; size]; size];
    for row in 0..size {
        for col in 0..=row {
            let known: f64 = (0..col).map(|k| root[row][k] * root[col][k]).sum();
            let rest = a[row][col] - known;
            root[row][col] = if row == col {
                if !(rest.is_finite() && rest > 0.0) {
                    return None;
                }
                rest.sqrt()
            } else {
                rest / root[col][col]
            };
        }
    }
    let mut found = b.to_vec();
    for row in 0..size {
        let known: f64 = (0..row).map(|k| root[row][k] * found[k]).sum();
        found[row] = (found[row] - known) / root[row][row];
    }
    for row in (0..size).rev() {
        let known: f64 = (row + 1..size).map(|k| root[k][row] * found[k]).sum();
        found[row] = (found[row] - known) / root[row][row];
    }
    Some(found)
}

/// `slopes`ᵀ · `slopes`, over the columns `of`.
pub(crate) fn normal(slopes: &[Vec<f64>], of: &[usize]) -> Vec<Vec<f64>> {
    of.iter()
        .map(|&i| {
            of.iter()
                .map(|&j| slopes.iter().map(|row| row[i] * row[j]).sum())
                .collect()
        })
        .collect()
}

/// Of a column this small a share, what the others leave of it is rounding.
const ROUNDING: f64 = 1e-9;

/// The length of column `of`, over the length of what is left of it when the other columns have
/// taken from it all they can: 1 if they have nothing in common with it, without end if they
/// make it up wholly or it is 0.
pub(crate) fn growth(slopes: &[Vec<f64>], of: usize) -> f64 {
    let column = |i: usize| -> Vec<f64> { slopes.iter().map(|row| row[i]).collect() };
    let count = slopes.first().map_or(0, Vec::len);
    // Columns of length 1 at right angles, which together make up the others.
    let mut others: Vec<Vec<f64>> = Vec::new();
    for i in (0..count).filter(|&i| i != of) {
        if let Some((left, _)) = left(column(i), &others) {
            others.push(left);
        }
    }
    left(column(of), &others).map_or(f64::INFINITY, |(_, share)| 1.0 / share)
}

/// What `others` leave of `column`, brought to length 1, and the share of its length that this
/// is; `None` if nothing is left.
fn left(mut column: Vec<f64>, others: &[Vec<f64>]) -> Option<(Vec<f64>, f64)> {
    let whole = length(&column);
    // Twice, since the first time leaves rounding of the size of the column.
    for other in others.iter().chain(others) {
        let common: f64 = column.iter().zip(other).map(|(a, b)| a * b).sum();
        for (cell, other) in column.iter_mut().zip(other) {
            *cell -= common * other;
        }
    }
    let rest = length(&column);
    if rest > ROUNDING * whole {
        for cell in &mut column {
            *cell /= rest;
        }
        Some((column, rest / whole))
    } else {
        None
    }
}

fn length(column: &[f64]) -> f64 {
    column.iter().map(|cell| cell * cell).sum::<f64>().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_by_hand() {
        // 4x + 2y = 10, 2x + 5y = 13: x = 1.5, y = 2.
        let x = solve(&[vec![4.0, 2.0], vec![2.0, 5.0]], &[10.0, 13.0]).unwrap();
        assert!((x[0] - 1.5).abs() < 1e-14 && (x[1] - 2.0).abs() < 1e-14);
    }

    #[test]
    fn two_equal_rows_have_no_solution() {
        assert_eq!(solve(&[vec![1.0, 1.0], vec![1.0, 1.0]], &[1.0, 1.0]), None);
        assert_eq!(solve(&[vec![f64::NAN]], &[1.0]), None);
    }

    #[test]
    fn growth_by_hand() {
        // At right angles; then 45 degrees apart: what is left is 1/√2 of the length.
        let apart = [vec![3.0, 0.0], vec![0.0, 2.0]];
        assert!((growth(&apart, 0) - 1.0).abs() < 1e-15);
        let slanted = [vec![1.0, 1.0], vec![0.0, 1.0]];
        for of in 0..2 {
            assert!((growth(&slanted, of) - 2.0_f64.sqrt()).abs() < 1e-14);
        }
    }

    #[test]
    fn growth_without_end() {
        // Three columns, of which each is made up by the other two.
        let three = [
            vec![1.0, 0.1, 1.1],
            vec![0.3, 0.7, 1.0],
            vec![0.2, 0.2, 0.4],
        ];
        assert!((0..3).all(|of| growth(&three, of).is_infinite()));
        // No check reacts to the second; the first is not harmed by it.
        let none = [vec![2.0, 0.0], vec![1.0, 0.0]];
        assert!((growth(&none, 0) - 1.0).abs() < 1e-15);
        assert!(growth(&none, 1).is_infinite());
    }

    #[test]
    fn the_normal_matrix_of_some_columns() {
        let slopes = [vec![1.0, 9.0, 2.0], vec![3.0, 9.0, 4.0]];
        assert_eq!(
            normal(&slopes, &[0, 2]),
            vec![vec![10.0, 14.0], vec![14.0, 20.0]]
        );
    }
}
