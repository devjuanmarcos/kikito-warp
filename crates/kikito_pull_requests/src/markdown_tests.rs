use super::*;

#[test]
fn drops_html_and_hidden_notes() {
    assert_eq!(
        clean_markdown(
            "<!-- estado\ndo bot -->\r\n<details>\n<summary>Resumo</summary>\n\n\n\nTexto <b>forte</b><br>fim</details>"
        ),
        "Resumo\n\nTexto forte\nfim"
    );
    assert_eq!(clean_markdown("a < b e Vec<String>"), "a < b e Vec<String>");
    assert_eq!(clean_markdown("sobrou <!-- aberto"), "sobrou");
}

#[test]
fn leaves_code_alone() {
    for text in [
        "Use `<b>` aqui",
        "```html\n<b>x</b>\n\n<!-- nota -->\n```",
        "``a ` b``",
        "```\nsem fim <b>",
        "crase ` solta",
        "ção ` e `é`",
    ] {
        assert_eq!(clean_markdown(text), text);
    }
}

#[test]
fn pictures_become_links() {
    assert_eq!(
        clean_markdown("![tela](https://x/a.png) e ![](https://x/b.png)"),
        "[tela](https://x/a.png) e [imagem](https://x/b.png)"
    );
    assert_eq!(
        clean_markdown("[![selo](https://x/s.svg)](https://x)"),
        "[selo](https://x)"
    );
    assert_eq!(clean_markdown("olá! [a](b) fim!"), "olá! [a](b) fim!");
}
