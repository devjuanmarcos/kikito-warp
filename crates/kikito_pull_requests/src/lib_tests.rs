use super::*;

fn repository(owner: &str) -> Repository {
    Repository {
        host: "github.com".to_owned(),
        owner: owner.to_owned(),
        name: "api".to_owned(),
    }
}

fn accounts() -> Vec<Account> {
    ["ana", "ana-trabalho"]
        .iter()
        .map(|login| Account {
            host: "github.com".to_owned(),
            login: (*login).to_owned(),
        })
        .collect()
}

#[test]
fn asks_nothing_before_an_account_is_chosen() {
    let accounts = accounts();
    let mut store = Store::default();
    let unasked = |_: &Account| -> Result<(), String> { panic!("não podia consultar") };
    let (logins, waiting) = answer(&repository("empresa"), &accounts, &store, unasked);
    assert_eq!(logins, ["ana", "ana-trabalho"]);
    assert_eq!(waiting, Answer::ChooseAccount);

    store.set_account(&repository("empresa"), "ana-trabalho");
    let mut asked = Vec::new();
    let (_, failed) = answer(&repository("empresa"), &accounts, &store, |account| {
        asked.push(account.login.clone());
        Err::<(), _>("sem acesso".to_owned())
    });
    assert_eq!(asked, ["ana-trabalho"]);
    assert_eq!(
        failed,
        Answer::Failed {
            login: Some("ana-trabalho".to_owned()),
            message: "sem acesso".to_owned()
        }
    );
}

#[test]
fn a_failed_refresh_keeps_the_last_list_of_the_same_account() {
    let entry = |answer| Overview {
        repositories: vec![RepositoryEntry {
            repository: repository("loja"),
            logins: Vec::new(),
            answer,
        }],
        ..Overview::default()
    };
    let ready = |login: &str, problem: Option<&str>| Answer::Ready {
        login: login.to_owned(),
        value: OpenPullRequests {
            total: 3,
            pull_requests: Vec::new(),
        },
        problem: problem.map(str::to_owned),
    };
    let failed = || Answer::Failed {
        login: Some("ana".to_owned()),
        message: "sem internet".to_owned(),
    };

    let mut overview = entry(failed());
    overview.keep_from(&entry(ready("ana", None)));
    assert_eq!(overview, entry(ready("ana", Some("sem internet"))));

    let mut overview = entry(failed());
    overview.keep_from(&entry(ready("outra", None)));
    assert_eq!(overview, entry(failed()));
}

#[test]
fn parallel_work_keeps_the_order() {
    let items: Vec<u64> = (0..40).collect();
    let doubled = in_parallel(&items, |item| {
        std::thread::sleep(std::time::Duration::from_millis(40 - item));
        item * 2
    });
    assert_eq!(
        doubled,
        items.iter().map(|item| item * 2).collect::<Vec<_>>()
    );
    assert!(in_parallel(&[] as &[u64], |item| *item).is_empty());
}
