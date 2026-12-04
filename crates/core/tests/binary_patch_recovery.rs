use marduk_core::binary_patch::restore_bytes;
use marduk_core::deployment::DeployError;

#[test]
fn classifies_original_replacement_partial_and_unrecognized_ranges() {
    for (current, expected) in [
        (b"1234", Ok(false)),
        (b"WXYZ", Ok(true)),
        (b"WX34", Ok(true)),
        (b"WQ34", Err(DeployError::RecoveryConflict)),
    ] {
        assert_eq!(
            restore_bytes(current, b"1234", b"WXYZ"),
            expected,
            "current range: {current:?}"
        );
    }
}
