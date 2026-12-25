use std::path::PathBuf;

use serde_json::json;

use super::*;

/// Links `link` to the folder `target`; a junction on Windows, which needs no privilege.
fn link_folder(target: &Path, link: &Path) {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
}

fn project() -> (tempfile::TempDir, PathBuf) {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().join(".kikito").join("api");
    fs::create_dir_all(root.join("colecao")).unwrap();
    fs::write(root.join("colecao").join("req.yaml"), "url: x").unwrap();
    (project, root)
}

#[test]
fn listing_shows_keys_and_never_a_secret() {
    let project = tempfile::tempdir().unwrap();
    let folder = json!(project.path());
    let empty = list(&json!({ "project": folder })).unwrap();
    assert!(empty.contains("kikito_guia"), "{empty}");
    crate::api_edit::save(&json!({
        "project": folder,
        "requests": [
            { "folder": "Clientes", "name": "Listar", "url": "/clientes" },
            { "folder": "Clientes/Notas", "name": "Notas", "url": "/clientes/{id}/notas" },
            { "folder": "Pedidos", "name": "Criar", "method": "POST", "url": "/pedidos" },
        ],
        "environments": [{ "name": "Base", "variables": { "token": "valor-privado" } }],
    }))
    .unwrap();
    let listing = |arguments: Value| -> Value {
        let mut arguments = arguments;
        arguments["project"] = folder.clone();
        let text = list(&arguments).unwrap();
        assert!(!text.contains("valor-privado"));
        serde_json::from_str(&text).unwrap()
    };
    let keys = |listing: &Value| -> Vec<String> {
        listing["collections"][0]["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|request| request["key"].as_str().unwrap().to_owned())
            .collect()
    };
    let all = listing(json!({}));
    assert_eq!(keys(&all).len(), 3);
    let variables = &all["collections"][0]["environments"][0]["variables"];
    assert_eq!(variables[1]["has_local_value"], true);
    assert_eq!(
        keys(&listing(json!({ "folder": "Clientes" }))),
        ["clientes/listar", "clientes/notas/notas"]
    );
    assert_eq!(
        keys(&listing(json!({ "search": "POST" }))),
        ["pedidos/criar"]
    );
    let yaml = read(&json!({ "project": folder, "request": "GET /clientes" })).unwrap();
    assert!(yaml.starts_with("name: Listar"), "{yaml}");
    for private in [".local/secrets.json", ".LOCAL/secrets.json"] {
        assert!(read(&json!({ "project": folder, "path": private })).is_err());
    }
}

#[test]
fn reading_cannot_leave_the_folder_through_a_link() {
    let (project, root) = project();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("segredo.txt"), "segredo").unwrap();
    link_folder(outside.path(), &root.join("fora"));
    let read = |path: &str| read(&json!({ "project": project.path(), "path": path }));
    assert_eq!(read("colecao/req.yaml").unwrap(), "url: x");
    let error = read("fora/segredo.txt").unwrap_err();
    assert!(error.contains("dentro de .kikito/api"), "{error}");
    assert!(read("../../x").is_err());
    assert!(
        read("nada.yaml")
            .unwrap_err()
            .contains("não foi possível ler")
    );
}

#[test]
fn scalar_header_values_are_sent_and_others_are_rejected() {
    assert_eq!(header_value("x", &json!("a")).unwrap(), "a");
    assert_eq!(header_value("x", &json!(7)).unwrap(), "7");
    assert_eq!(header_value("x", &json!(true)).unwrap(), "true");
    assert!(header_value("x", &json!(null)).is_err());
    assert!(header_value("x", &json!([1])).is_err());
}

#[test]
fn response_bodies_are_limited_and_decoded() {
    assert_eq!(
        read_limited(&b"abcd"[..], 4).unwrap(),
        (b"abcd".to_vec(), false)
    );
    assert_eq!(
        read_limited(&b"abcde"[..], 4).unwrap(),
        (b"abcd".to_vec(), true)
    );
    assert_eq!(decode_body("olá".as_bytes(), "application/json"), "olá");
    assert_eq!(
        decode_body(b"ol\xe1", "text/html; charset=ISO-8859-1"),
        "olá"
    );
}

#[test]
fn failed_requests_say_why() {
    let error = request(&json!({"url": "file:///x"})).unwrap_err();
    assert!(error.contains("URL scheme is not allowed"), "{error}");
}
