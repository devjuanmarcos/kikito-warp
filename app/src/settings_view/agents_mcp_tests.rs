use super::*;

#[test]
fn claude_code_snippet_registers_the_kikito_server() {
    assert_eq!(
        McpClient::ClaudeCode.snippet(),
        "claude mcp add kikito -- kikito-browser mcp"
    );
}

#[test]
fn codex_snippet_is_a_config_toml_table() {
    assert_eq!(
        McpClient::Codex.snippet(),
        "[mcp_servers.kikito]\ncommand = \"kikito-browser\"\nargs = [\"mcp\"]"
    );
}

#[test]
fn snippets_never_carry_credentials() {
    for client in [McpClient::ClaudeCode, McpClient::Codex] {
        let snippet = client.snippet().to_lowercase();
        for secret in ["token", "bearer", "secret", "password", "key"] {
            assert!(
                !snippet.contains(secret),
                "{client:?} snippet mentions {secret}"
            );
        }
    }
}
