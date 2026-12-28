use super::{fill_windows_with, windows_length};

#[test]
fn provider_failure_clears_partial_output() {
    let mut bytes = [0x77; 8];
    let error = fill_windows_with(&mut bytes, |algorithm, output, length, flags| {
        assert!(algorithm.is_null());
        assert_eq!(flags, 2);
        assert_eq!(length, 8);
        output[..3].copy_from_slice(&[1, 2, 3]);
        0xc000000d_u32 as i32
    }).unwrap_err();
    assert!(error.contains("NTSTATUS"));
    assert_eq!(bytes, [0; 8]);
}

#[test]
fn empty_request_skips_provider_and_large_length_refuses() {
    fill_windows_with(&mut [], |_, _, _, _| panic!("empty request called provider")).unwrap();
    if usize::BITS > 32 {
        assert!(windows_length(usize::MAX).is_err());
    }
}

#[test]
fn successful_provider_preserves_entire_output() {
    let mut bytes = [0; 8];
    fill_windows_with(&mut bytes, |algorithm, output, length, flags| {
        assert!(algorithm.is_null());
        assert_eq!(flags, 2);
        assert_eq!(length, 8);
        output.copy_from_slice(&[3, 1, 4, 1, 5, 9, 2, 6]);
        0
    }).unwrap();
    assert_eq!(bytes, [3, 1, 4, 1, 5, 9, 2, 6]);
}
