#[test]
fn token_adapter_reports_utf16_error_columns_and_distinguishes_an_unknown_state() {
    let (status, result) = tokens("a\r\n\u{1f600}\0<?go value?>", "Data state", "").unwrap();
    assert_eq!(status, "tokens");
    assert_eq!(result, r#"{"tokens":[["Character","a\u000a\ud83d\ude00\u0000"],["ProcessingInstruction","go","value"]],"errors":[{"code":"unexpected-null-character","line":2,"col":3}]}"#);
    assert_eq!(tokens("text", "Unknown state", "").unwrap().0, "harness_blocked");
}
