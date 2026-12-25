use super::*;

#[test]
fn paste_payload_is_bracketed_with_carriage_returns() {
    assert_eq!(
        paste_payload("linha 1\r\nlinha 2\nfim"),
        "\x1b[200~linha 1\rlinha 2\rfim\x1b[201~"
    );
}

#[test]
fn pasted_text_cannot_end_the_paste() {
    assert_eq!(
        paste_payload("{\"a\":\t\"ação\"}\x1b[201~\rrm -rf x\r\u{9b}201~\x03"),
        "\x1b[200~{\"a\":\t\"ação\"}[201~\rrm -rf x\r201~\x1b[201~"
    );
}
