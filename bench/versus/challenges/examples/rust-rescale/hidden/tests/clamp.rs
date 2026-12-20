use rescale::rescale;

#[test]
fn clamps_above_and_below() {
    assert_eq!(rescale(150.0, (0.0, 100.0), (0.0, 1.0)), 1.0);
    assert_eq!(rescale(-5.0, (0.0, 100.0), (0.0, 1.0)), 0.0);
}

#[test]
fn clamps_a_reversed_target() {
    assert_eq!(rescale(150.0, (0.0, 100.0), (1.0, 0.0)), 0.0);
    assert_eq!(rescale(25.0, (0.0, 100.0), (1.0, 0.0)), 0.75);
}
