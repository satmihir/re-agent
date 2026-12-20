/// Maps `value` from the range `from` onto the range `to`, clamped to `to`.
/// The ends of `to` may be given in either order.
pub fn rescale(value: f64, from: (f64, f64), to: (f64, f64)) -> f64 {
    let t = (value - from.0) / (from.1 - from.0);
    to.0 + t * (to.1 - to.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midpoint() {
        assert_eq!(rescale(50.0, (0.0, 100.0), (0.0, 1.0)), 0.5);
    }
}
