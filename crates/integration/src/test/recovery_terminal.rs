use crate::Builder;
use warp::integration_testing::input::{input_contains_string, input_editor_is_focused};
use warp::integration_testing::step::new_step_with_default_assertions;
use warp::integration_testing::terminal::{
    assert_alt_grid_active, assert_execute_command_successfully, wait_until_bootstrapped_single_pane_for_tab,
};
use warp::integration_testing::view_getters::{terminal_view, workspace_view};
use warpui_core::integration::{AssertionOutcome, TestStep};
use settings::Setting;
use warp::terminal::session_settings::{NewSessionShell, NewSessionShellOverride};

fn recovery_builder() -> Builder {
    let builder = Builder::new();
    if let Some(distro) = std::env::var_os("KIKITO_INTEGRATION_TEST_WSL") {
        let distro = distro.into_string().expect("WSL distribution must be UTF-8");
        builder.with_user_defaults(std::collections::HashMap::from([(
            NewSessionShellOverride::storage_key().to_owned(),
            serde_json::to_string(&Some(NewSessionShell::WSL(distro))).expect("WSL setting should serialize"),
        )]))
    } else {
        builder
    }
}

pub fn test_recoverable_windows_terminal_executes_command() -> Builder {
    if std::env::var_os("KIKITO_INTEGRATION_REUSE_PROFILE").is_some() {
        let builder = recovery_builder()
            .with_setup(|utils| {
                utils.set_env("KIKITO_RECOVERY_EXPERIMENTAL", Some("1"));
                if std::env::var_os("KIKITO_INTEGRATION_TEST_CODEX").is_some() {
                    let codex_home = utils.test_dir().join("codex-home");
                    std::fs::create_dir_all(&codex_home).expect("isolated Codex directory should exist");
                    utils.set_env("CODEX_HOME", Some(codex_home));
                }
                let powershell = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                    .join("System32/WindowsPowerShell/v1.0/powershell.exe");
                utils.set_env("WARP_SHELL_PATH", Some(powershell));
            });
        if std::env::var_os("KIKITO_INTEGRATION_TEST_CODEX").is_some() {
            return builder.with_step(
                TestStep::new("Restore interactive Codex")
                    .add_assertion(assert_alt_grid_active(0, 0, true)),
            )
            .with_step(TestStep::new("Exit restored Codex").with_keystrokes(&["ctrl-c", "ctrl-c"]))
            .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
            .with_step(
                new_step_with_default_assertions("Focus shell after Codex")
                    .with_action(|app, window_id, _| {
                        let terminal = terminal_view(app, window_id, 0, 0);
                        app.update(|ctx| terminal.update(ctx, |view, ctx| ctx.focus(view.input())));
                    })
                    .with_keystrokes(&["ctrl-a", "backspace"])
                    .add_assertion(input_editor_is_focused(0)),
            )
            .with_step(assert_execute_command_successfully(
                "Write-Output $env:KIKITO_RECOVERY_PROBE",
                "kikito-same-shell".to_owned(),
            ));
        }
        return builder.with_step(wait_until_bootstrapped_single_pane_for_tab(0))
            .with_step(
                new_step_with_default_assertions("Focus restored terminal")
                    .with_action(|app, window_id, _| {
                        let terminal = terminal_view(app, window_id, 0, 0);
                        app.update(|ctx| terminal.update(ctx, |view, ctx| ctx.focus(view.input())));
                    })
                    .add_assertion(input_editor_is_focused(0)),
            )
            .with_step(assert_execute_command_successfully(
                if std::env::var_os("KIKITO_INTEGRATION_TEST_WSL").is_some() { "printf '%s\\n' \"$KIKITO_RECOVERY_PROBE\"" } else { "Write-Output $env:KIKITO_RECOVERY_PROBE" },
                "kikito-same-shell".to_owned(),
            ));
    }

    let builder = recovery_builder()
        .with_setup(|utils| {
            utils.set_env("KIKITO_RECOVERY_EXPERIMENTAL", Some("1"));
            if std::env::var_os("KIKITO_INTEGRATION_TEST_CODEX").is_some() {
                let codex_home = utils.test_dir().join("codex-home");
                std::fs::create_dir_all(&codex_home).expect("isolated Codex directory should exist");
                utils.set_env("CODEX_HOME", Some(codex_home));
            }
            let powershell = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                .join("System32/WindowsPowerShell/v1.0/powershell.exe");
            utils.set_env("WARP_SHELL_PATH", Some(powershell));
        })
        .with_step(
            new_step_with_default_assertions("Open test project")
                .with_action(|app, window_id, _| {
                    let path = std::env::var_os("HOME").expect("isolated test home is required").into();
                    let workspace = workspace_view(app, window_id);
                    app.update(|ctx| workspace.update(ctx, |workspace, ctx| {
                        workspace.prepare_recovery_test_project(path, ctx).expect("test project should open");
                    }));
                }),
        )
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(
            new_step_with_default_assertions("Focus terminal input")
                .with_action(|app, window_id, _| {
                    let terminal = terminal_view(app, window_id, 0, 0);
                    app.update(|ctx| terminal.update(ctx, |view, ctx| ctx.focus(view.input())));
                })
                .add_assertion(input_editor_is_focused(0))
                .add_assertion(|app, window_id| {
                    let Some(distro) = std::env::var_os("KIKITO_INTEGRATION_TEST_WSL") else {
                        return AssertionOutcome::Success;
                    };
                    let terminal = terminal_view(app, window_id, 0, 0);
                    terminal.read(app, |view, _| {
                        let model = view.model.lock();
                        match model.active_shell_launch_data() {
                            Some(warp::terminal::ShellLaunchData::WSL { distro: actual })
                                if std::ffi::OsStr::new(actual) == distro => AssertionOutcome::Success,
                            other => AssertionOutcome::failure(format!("expected WSL {distro:?}, got {other:?}")),
                        }
                    })
                }),
        )
        .with_step(
            new_step_with_default_assertions("Verify terminal input")
                .with_keystrokes(&["ctrl-a", "backspace"])
                .with_typed_characters(&["x"])
                .add_assertion(input_contains_string(0, "x".to_owned())),
        )
        .with_step(new_step_with_default_assertions("Clear test input").with_keystrokes(&["backspace"]))
        .with_step(assert_execute_command_successfully(
            if std::env::var_os("KIKITO_INTEGRATION_TEST_WSL").is_some() { "printf 'kikito-recovery-ready\\n'" } else { "Write-Output 'kikito-recovery-ready'" },
            "kikito-recovery-ready".to_owned(),
        ))
        .with_step(assert_execute_command_successfully(
            if std::env::var_os("KIKITO_INTEGRATION_TEST_WSL").is_some() { "export KIKITO_RECOVERY_PROBE=kikito-same-shell; printf '%s\\n' \"$KIKITO_RECOVERY_PROBE\"" } else { "$env:KIKITO_RECOVERY_PROBE='kikito-same-shell'; Write-Output $env:KIKITO_RECOVERY_PROBE" },
            "kikito-same-shell".to_owned(),
        ))
        .with_step(
            new_step_with_default_assertions("Persist terminal session")
                .with_action(|app, _, _| app.dispatch_global_action("workspace:save_app", ()))
                .add_assertion(|_, _| match warp::integration_testing::persistence::read_integration_test_app_state() {
                    Ok(Some(state)) if state.windows.iter().any(|window| !window.tabs.is_empty()) => {
                        AssertionOutcome::Success
                    }
                    Ok(_) => AssertionOutcome::failure("terminal session has not been saved".to_owned()),
                    Err(error) => AssertionOutcome::failure(format!("could not read saved session: {error:#}")),
                }),
        );

    let builder = if std::env::var_os("KIKITO_INTEGRATION_TEST_CODEX").is_some() {
        builder.with_step(
            TestStep::new("Start interactive Codex")
                .with_typed_characters(&["codex.cmd"])
                .with_keystrokes(&["enter"])
                .add_assertion(|app, window_id| {
                    let terminal = terminal_view(app, window_id, 0, 0);
                    terminal.read(app, |view, _| {
                        let model = view.model.lock();
                        if model.is_alt_screen_active() {
                            AssertionOutcome::Success
                        } else {
                            AssertionOutcome::failure(format!(
                                "Codex did not enter the alternate screen; output: {}",
                                model.block_list().blocks().iter()
                                    .map(|block| block.output_to_string())
                                    .collect::<Vec<_>>()
                                    .join("\n---\n"),
                            ))
                        }
                    })
                }),
        )
    } else {
        builder
    };

    if std::env::var_os("KIKITO_INTEGRATION_CRASH_AFTER_SAVE").is_some() {
        builder.with_step(
            TestStep::new("Simulate abrupt client exit")
                .with_action(|_, _, _| std::process::exit(86)),
        )
    } else {
        builder
    }
}
