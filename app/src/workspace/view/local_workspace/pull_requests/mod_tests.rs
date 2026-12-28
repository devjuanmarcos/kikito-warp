use super::*;

#[test]
fn the_request_to_the_agent_is_safe_in_a_command_line() {
    let reference = Reference::parse("https://github.com/loja/api/pull/61").unwrap();
    let request = agent_request(&reference);
    assert!(request.contains("https://github.com/loja/api/pull/61 "));
    assert!(!request.contains(['"', '\'', '`', '$', '\\', '%', '!', ';', '|', '&', '\n']));
}
