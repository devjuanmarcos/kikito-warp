use super::*;

#[test]
fn stores_encrypted_bytes_without_replacing_an_existing_session() {
    let directory = tempfile::tempdir().unwrap();
    let store = RecoveryStore::new(directory.path().to_owned());
    let secret = b"terminal credential and shell identity";
    store.put("1234abcd", secret).unwrap();
    assert_eq!(store.get("1234abcd").unwrap(), secret);
    let encrypted = fs::read(directory.path().join("1234abcd.session")).unwrap();
    assert!(!encrypted.windows(secret.len()).any(|window| window == secret));
    assert_eq!(store.put("1234abcd", b"replacement").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(store.get("1234abcd").unwrap(), secret);
}

#[test]
fn rejects_invalid_keys_and_tampered_data() {
    let directory = tempfile::tempdir().unwrap();
    let store = RecoveryStore::new(directory.path().to_owned());
    assert_eq!(store.put("../escape", b"secret").unwrap_err().kind(), io::ErrorKind::InvalidInput);
    fs::write(directory.path().join("1234.session"), b"not protected").unwrap();
    assert!(store.get("1234").is_err());
}

#[test]
fn removal_checks_and_deletes_the_same_locked_file() {
    let directory = tempfile::tempdir().unwrap();
    let store = RecoveryStore::new(directory.path().to_owned());
    store.put("abcd", b"current session").unwrap();
    let path = directory.path().join("abcd.session");
    let replacement = directory.path().join("moved.session");
    let removed = store.remove_if("abcd", |contents| {
        assert_eq!(contents, b"current session");
        assert!(fs::rename(&path, &replacement).is_err());
        Ok(false)
    }).unwrap();
    assert!(!removed);
    assert_eq!(store.get("abcd").unwrap(), b"current session");
    assert!(store.remove_if("abcd", |contents| Ok(contents == b"current session")).unwrap());
    assert!(!store.remove_if("abcd", |_| Ok(true)).unwrap());
}
