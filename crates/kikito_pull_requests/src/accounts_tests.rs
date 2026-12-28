use super::*;

fn repository(owner: &str) -> Repository {
    Repository {
        host: "github.com".to_owned(),
        owner: owner.to_owned(),
        name: "api".to_owned(),
    }
}

fn logins(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn reads_every_account_of_every_host() {
    let accounts = parse(
        "github.com:\n    git_protocol: ssh\n    users:\n        ana:\n        ana-trabalho:\n            \
         oauth_token: segredo\n    user: ana\nEmpresa.ghe.com:\n    user: ana-ghe\n",
    )
    .unwrap();
    let accounts: Vec<(&str, &str)> = accounts
        .iter()
        .map(|account| (account.host.as_str(), account.login.as_str()))
        .collect();
    assert_eq!(
        accounts,
        [
            ("github.com", "ana"),
            ("github.com", "ana-trabalho"),
            ("empresa.ghe.com", "ana-ghe"),
        ]
    );
    assert!(parse("").unwrap().is_empty());
}

#[test]
fn never_guesses_between_accounts() {
    let both = logins(&["ana", "ana-trabalho"]);
    assert_eq!(choose(&repository("empresa"), &both, None), Choice::Ask);
    assert_eq!(
        choose(&repository("Ana"), &both, None),
        Choice::Use("ana".to_owned())
    );
    assert_eq!(
        choose(&repository("empresa"), &both, Some("ana-trabalho")),
        Choice::Use("ana-trabalho".to_owned())
    );
    assert_eq!(
        choose(&repository("empresa"), &both, Some("saiu")),
        Choice::Ask
    );
    assert_eq!(
        choose(&repository("empresa"), &logins(&["ana"]), None),
        Choice::Use("ana".to_owned())
    );
    assert_eq!(choose(&repository("empresa"), &[], None), Choice::NoAccount);
}
