// a linear fit whose coefficients are each drawn to nothing by a penalty of their own: with little to learn from, it says
// little. The first column is best left as ones with no penalty, for the level of what is fitted
pub struct Ridge {
    coefficients: Vec<f64>,
    rows: Vec<Vec<f64>>,
    targets: Vec<f64>,
    // the lower triangle L of the rows' normal matrix, L·Lᵀ
    lower: Vec<Vec<f64>>,
}

impl Ridge {
    // none when the rows can't tell the columns apart
    pub fn new(rows: Vec<Vec<f64>>, targets: Vec<f64>, penalties: &[f64]) -> Option<Self> {
        let width = penalties.len();
        let mut normal = vec![vec![0.0; width]; width];
        let mut projected = vec![0.0; width];

        for (row, target) in rows.iter().zip(&targets) {
            for i in 0..width {
                projected[i] += row[i] * target;
                for j in 0..=i {
                    normal[i][j] += row[i] * row[j];
                }
            }
        }
        for (i, penalty) in penalties.iter().enumerate() {
            normal[i][i] += penalty;
        }

        let lower = Self::triangle(&normal)?;
        let coefficients = Self::solved(&lower, &projected);

        Some(Self {
            coefficients,
            rows,
            targets,
            lower,
        })
    }

    pub fn coefficients(&self) -> &[f64] {
        &self.coefficients
    }

    pub fn predict(&self, row: &[f64]) -> f64 {
        row.iter().zip(&self.coefficients).map(|(value, coefficient)| value * coefficient).sum()
    }

    // what the fit would say of one of its own rows had it never seen it
    pub fn left_out(&self, index: usize) -> f64 {
        let row = &self.rows[index];
        let target = self.targets[index];
        let pull = row
            .iter()
            .zip(Self::solved(&self.lower, row))
            .map(|(value, solved)| value * solved)
            .sum::<f64>();
        let residual = target - self.predict(row);

        target - residual / (1.0 - pull).max(f64::EPSILON)
    }

    fn triangle(normal: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
        let width = normal.len();
        let mut lower = vec![vec![0.0; width]; width];

        for i in 0..width {
            for j in 0..=i {
                let before = (0..j).map(|k| lower[i][k] * lower[j][k]).sum::<f64>();
                let left = normal[i][j] - before;

                if i != j {
                    lower[i][j] = left / lower[j][j];
                    continue;
                }

                if left <= 1e-12 {
                    return None;
                }
                lower[i][i] = left.sqrt();
            }
        }

        Some(lower)
    }

    fn solved(lower: &[Vec<f64>], target: &[f64]) -> Vec<f64> {
        let width = lower.len();
        let mut solved = target.to_vec();

        for i in 0..width {
            let before = (0..i).map(|k| lower[i][k] * solved[k]).sum::<f64>();
            solved[i] = (solved[i] - before) / lower[i][i];
        }

        for i in (0..width).rev() {
            let after = (i + 1..width).map(|k| lower[k][i] * solved[k]).sum::<f64>();
            solved[i] = (solved[i] - after) / lower[i][i];
        }

        solved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fit_finds_a_line_and_tells_a_row_as_a_fit_without_it_would() {
        let rows = (0..6).map(|x| vec![1.0, f64::from(x)]).collect::<Vec<_>>();
        let mut targets = (0..6).map(|x| 3.0 + 2.0 * f64::from(x)).collect::<Vec<_>>();
        let exact = Ridge::new(rows.clone(), targets.clone(), &[0.0, 1e-9]).unwrap();

        targets[5] = 40.0;
        let bent = Ridge::new(rows.clone(), targets.clone(), &[0.0, 1e-9]).unwrap();
        let without = Ridge::new(rows[..5].to_vec(), targets[..5].to_vec(), &[0.0, 1e-9]).unwrap();

        let line = exact.coefficients().iter().map(|value| (value * 1000.0).round() / 1000.0);
        assert_eq!(line.collect::<Vec<_>>(), [3.0, 2.0]);
        assert!((bent.left_out(5) - without.predict(&rows[5])).abs() < 1e-6);
    }

    #[test]
    fn columns_the_rows_cannot_tell_apart_have_no_fit_until_they_are_drawn_to_nothing() {
        let rows = vec![vec![1.0, 1.0], vec![1.0, 1.0], vec![1.0, 1.0]];
        let targets = vec![2.0, 2.0, 2.0];

        let free = Ridge::new(rows.clone(), targets.clone(), &[0.0, 0.0]);
        let drawn = Ridge::new(rows, targets, &[0.0, 1.0]).unwrap();

        assert!(free.is_none());
        assert_eq!(drawn.predict(&[1.0, 1.0]).round(), 2.0);
    }
}
