use super::*;

#[test]
fn secret_keys_are_file_name_safe_and_distinct() {
    let key = secret_key(r"d:\projetos\fixture", "local", "password");
    assert!(key.starts_with("KikitoApi-"));
    assert!(key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    assert_ne!(
        key,
        secret_key(r"d:\projetos\fixture", "staging", "password")
    );
    assert_ne!(key, secret_key(r"d:\projetos\outro", "local", "password"));
    assert_eq!(key, secret_key(r"d:\projetos\fixture", "local", "password"));
}

#[test]
fn auth_kind_follows_stored_auth() {
    assert_eq!(AuthKind::of(&RequestAuth::None), AuthKind::None);
    assert_eq!(
        AuthKind::of(&RequestAuth::Bearer {
            token: String::new()
        }),
        AuthKind::Bearer
    );
    assert_eq!(
        AuthKind::of(&RequestAuth::Basic {
            username: String::new(),
            password: String::new()
        }),
        AuthKind::Basic
    );
}
