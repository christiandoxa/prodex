use super::*;

#[test]
fn repo_path_distance_handles_inside_and_outside_ranges() {
    assert_eq!(repo_path_distance(10, 20, 15).unwrap(), 0);
    assert_eq!(repo_path_distance(10, 20, 25).unwrap(), 5);
}
