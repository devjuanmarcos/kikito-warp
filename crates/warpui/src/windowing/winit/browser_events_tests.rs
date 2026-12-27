use super::*;

#[test]
fn only_the_processes_a_page_needs_count_as_failures() {
    assert_eq!(process_failure(COREWEBVIEW2_PROCESS_FAILED_KIND(6)), None);
    assert_eq!(
        process_failure(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED),
        Some(BrowserProcessFailure::Renderer)
    );
}
