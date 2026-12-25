use super::*;

#[test]
fn time_left_uses_the_largest_unit() {
    assert_eq!(time_left(-5), "menos de 1 min");
    assert_eq!(time_left(59), "menos de 1 min");
    assert_eq!(time_left(42 * 60 + 10), "42 min");
    assert_eq!(time_left(2 * 3600), "2 h");
    assert_eq!(time_left(3 * 86_400), "3 dias");
}
