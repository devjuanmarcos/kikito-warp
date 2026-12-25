use super::question;

#[test]
fn tells_what_goes_back_together() {
    let commit = "3f2a9c1000000000000000000000000000000000";
    let one = question("main", commit, "Merge feat/x", 0);
    assert!(one.starts_with("Voltar main para 3f2a9c1, antes de \"Merge feat/x\"? O que"));
    assert!(question("main", commit, "Pull", 1).contains("o movimento que veio depois"));
    assert!(question("main", commit, "Pull", 3).contains("os 3 movimentos que vieram depois"));
}
