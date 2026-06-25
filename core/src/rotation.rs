//! Size-based rotation decision.

/// Returns `true` when the next write would push the active file past
/// `max_file_size`. An empty active file is never rotated, so a single
/// oversized record cannot produce empty rotated files.
pub fn should_rotate(active_size: u64, incoming_len: u64, max_file_size: u64) -> bool {
    active_size > 0 && active_size + incoming_len > max_file_size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_when_next_write_would_exceed() {
        assert!(should_rotate(1_900_000, 200_000, 2_000_000));
    }
    #[test]
    fn does_not_rotate_when_room() {
        assert!(!should_rotate(1_000, 500, 2_000_000));
    }
    #[test]
    fn does_not_rotate_empty_file_even_if_record_huge() {
        // never rotate an empty active file (avoids empty rotated files)
        assert!(!should_rotate(0, 5_000_000, 2_000_000));
    }
}
