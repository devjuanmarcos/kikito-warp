use super::*;

#[test]
fn the_summary_counts_what_runs_and_what_repeats() {
    assert_eq!(summary(0, 0), "nada rodando");
    assert_eq!(summary(2, 0), "2 rodando");
    assert_eq!(summary(0, 1), "1 repetindo");
    assert_eq!(summary(1, 2), "1 rodando · 2 repetindo");
}

#[test]
fn states_say_how_long_they_took() {
    let took = Duration::from_secs(75);
    assert_eq!(
        phase_label(&Phase::Passed { took }, Duration::ZERO),
        "passou em 1 min 15 s"
    );
    assert_eq!(
        phase_label(&Phase::Running, Duration::from_millis(200)),
        "rodando há 1 s"
    );
    assert_eq!(
        phase_label(&Phase::Stopping { again: true }, took),
        "recomeçando…"
    );
}

#[test]
fn a_long_recipe_fits_in_one_line() {
    assert_eq!(
        one_line("go vet\n\n  go test ./...\n"),
        "go vet · go test ./..."
    );
}
