use super::*;

fn parsed(address: &str) -> Option<String> {
    parse_remote(address, |alias| match alias {
        "github-trabalho" => "github.com".to_owned(),
        other => other.to_owned(),
    })
    .map(|repository| format!("{} {repository}", repository.host))
}

#[test]
fn reads_the_ways_a_remote_is_written() {
    for address in [
        "git@github.com:loja/api.git",
        "git@github-trabalho:loja/api.git",
        "ssh://git@github.com/loja/api.git",
        "ssh://git@ssh.github.com:443/loja/api.git",
        "https://github.com/loja/api",
        "https://ana@github.com/loja/api.git/",
    ] {
        assert_eq!(
            parsed(address).as_deref(),
            Some("github.com loja/api"),
            "{address}"
        );
    }
    assert_eq!(
        parsed("git@gitlab.com:loja/api.git").as_deref(),
        Some("gitlab.com loja/api")
    );
    for address in [
        "",
        "D:/projetos/api",
        r"D:\projetos\api",
        "../api",
        "git@gitlab.com:grupo/loja/api.git",
        "-oProxyCommand=x:loja/api",
        "https://github.com/loja/$(x)",
    ] {
        assert_eq!(parsed(address), None, "{address}");
    }
}

#[test]
fn reads_the_link_of_a_pull_request() {
    let reference = Reference::parse(" https://GitHub.com/loja/api/pull/61/files#diff-1 ").unwrap();
    assert_eq!(reference.number, 61);
    assert_eq!(reference.url(), "https://github.com/loja/api/pull/61");
    for link in [
        "https://github.com/loja/api",
        "https://github.com/loja/api/issues/61",
        "https://github.com/loja/api/pull/novo",
        "http://github.com/loja/api/pull/61",
        "https://github.com/../api/pull/61",
        "loja/api#61",
    ] {
        assert_eq!(Reference::parse(link), None, "{link}");
    }
}

#[test]
fn finds_repositories_up_to_two_folders_down() {
    let project = tempfile::tempdir().unwrap();
    for folder in [
        "api/.git",
        "apps/web/.git",
        "a/b/c/.git",
        "node_modules/x/.git",
        ".cache/y/.git",
    ] {
        fs::create_dir_all(project.path().join(folder)).unwrap();
    }
    let found: Vec<String> = repository_folders(project.path())
        .iter()
        .skip(1)
        .map(|folder| {
            folder
                .strip_prefix(project.path())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(found, ["api", "apps/web"]);
}
