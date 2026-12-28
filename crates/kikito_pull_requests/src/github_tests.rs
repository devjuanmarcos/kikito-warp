use super::*;

fn answered(stdout: &str, stderr: &str) -> Result<Value, String> {
    let finished = Finished {
        success: false,
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
    };
    let account = Account {
        host: "github.com".to_owned(),
        login: "ana".to_owned(),
    };
    let reference = Reference::parse("https://github.com/loja/api/pull/1").unwrap();
    read_answer(&finished, &account, &reference.repository)
}

#[test]
fn keeps_what_came_even_when_a_field_was_refused() {
    let answer = answered(
        r#"{"data":{"repository":{"pullRequests":{"totalCount":2}}},"errors":[{"type":"FORBIDDEN","message":"x"}]}"#,
        "gh: x",
    );
    assert_eq!(answer.unwrap()["pullRequests"]["totalCount"], 2);
}

#[test]
fn explains_what_went_wrong() {
    let error = |stdout, stderr| answered(stdout, stderr).unwrap_err();
    assert_eq!(
        error(
            r#"{"data":{"repository":null},"errors":[{"type":"NOT_FOUND","message":"Could not resolve"}]}"#,
            ""
        ),
        "A conta ana não tem acesso a loja/api, ou ele não existe."
    );
    assert!(
        error(
            r#"{"message":"Bad credentials"}"#,
            "gh: Bad credentials (HTTP 401)"
        )
        .contains("entrar de novo")
    );
    assert!(
        error(
            r#"{"errors":[{"type":"RATE_LIMITED","message":"API rate limit"}]}"#,
            ""
        )
        .contains("limitou")
    );
    assert_eq!(
        error(
            "",
            "error connecting to api.github.com\ncheck your internet"
        ),
        "O GitHub respondeu: error connecting to api.github.com"
    );
    assert_eq!(error("", ""), unexpected());
}

#[test]
fn ends_a_program_that_hangs() {
    let mut command = Command::new(if cfg!(windows) { "ping" } else { "sleep" });
    if cfg!(windows) {
        command.args(["-n", "30", "127.0.0.1"]);
    } else {
        command.arg("30");
    }
    let started = Instant::now();
    let error = run(command, None, Duration::from_millis(200))
        .err()
        .unwrap();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(10));
}
