use super::*;

#[test]
fn binding_pruning_preserves_conflicts_signed_times_and_ties() {
    let ranks = [
        [1, i64::MIN],
        [0, 5],
        [0, -1],
        [0, 5],
        [1, i64::MAX],
        [0, i64::MIN],
    ];
    assert_eq!(
        binding_prune_indices(ranks.into_iter(), 3),
        Ok(vec![5, 2, 1])
    );
    assert_eq!(
        binding_prune_indices(ranks.into_iter(), 0),
        Ok(vec![5, 2, 1, 3, 0, 4])
    );
    fn check_columns<const WIDTH: usize>() {
        for column in 0..WIDTH {
            let mut ranks = [[0_i64; WIDTH]; 4];
            ranks[0][column] = 1;
            ranks[2][column] = -1;
            assert_eq!(
                binding_prune_indices(ranks.into_iter(), 1),
                Ok(vec![2, 1, 3])
            );
        }
    }
    check_columns::<2>();
    check_columns::<9>();
    check_columns::<10>();
}

#[test]
fn binding_pruning_skips_lazy_facts_when_every_entry_is_kept() {
    for limit in [4, usize::MAX] {
        let facts = (0..4).map(|_| -> [i64; 2] { panic!("no-op pruning acquired ranks") });
        assert_eq!(binding_prune_indices(facts, limit), Ok(vec![]));
    }
    assert_eq!(
        binding_prune_indices(std::iter::empty::<[i64; 9]>(), 0),
        Ok(vec![])
    );
}

#[test]
fn binding_pruning_rejects_unsupported_widths_and_oversized_counts_before_reads() {
    let bad_width = (0..4).map(|_| -> [i64; 3] { panic!("unsupported width read ranks") });
    assert_eq!(
        binding_prune_indices(bad_width, usize::MAX),
        Err(KernelError::InvalidInput)
    );

    if let Ok(count) = usize::try_from(i64::MAX / 16 + 1) {
        let oversized = (0..count).map(|_| -> [i64; 2] { panic!("oversized batch read ranks") });
        assert_eq!(
            binding_prune_indices(oversized, usize::MAX),
            Err(KernelError::InvalidInput)
        );
    }
}

#[test]
fn binding_pruning_rejects_iterators_that_misreport_their_length() {
    struct WrongLength;
    impl Iterator for WrongLength {
        type Item = [i64; 2];
        fn next(&mut self) -> Option<Self::Item> {
            None
        }
        fn size_hint(&self) -> (usize, Option<usize>) {
            (2, Some(2))
        }
    }
    impl ExactSizeIterator for WrongLength {}
    assert_eq!(
        binding_prune_indices(WrongLength, 0),
        Err(KernelError::InvalidInput)
    );
}
