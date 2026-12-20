use super::*;

#[test]
fn paste_payload_is_bracketed_with_carriage_returns() {
    assert_eq!(
        paste_payload("linha 1\r\nlinha 2\nfim"),
        "\x1b[200~linha 1\rlinha 2\rfim\x1b[201~"
    );
}
