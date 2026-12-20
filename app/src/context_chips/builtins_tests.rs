use std::sync::Arc;

use crate::context_chips::context_chip::GeneratorContext;
use crate::terminal::model::block::BlockMetadata;
use crate::terminal::model::session::command_executor::testing::TestCommandExecutor;
use crate::terminal::model::session::{BootstrapSessionType, Session, SessionInfo};

#[test]
fn test_working_directory() {
    let session = Session::test();
    // SessionInfo forces the home directory in tests.
    let home_dir = session.home_dir().expect("Home dir is set in tests");

    let block_in_cwd = BlockMetadata::new(Some(session.id()), Some(format!("{home_dir}/projects")));

    assert_eq!(
        super::working_directory(&GeneratorContext {
            active_block_metadata: &block_in_cwd,
            active_session: Some(&session),
            current_environment: &Default::default(),
        })
        .as_ref()
        .and_then(|v| v.as_text()),
        Some("~/projects")
    );

    let block_outside_cwd = BlockMetadata::new(Some(session.id()), Some("/etc".to_string()));

    assert_eq!(
        super::working_directory(&GeneratorContext {
            active_block_metadata: &block_outside_cwd,
            active_session: Some(&session),
            current_environment: &Default::default(),
        })
        .as_ref()
        .and_then(|v| v.as_text()),
        Some("/etc")
    );
}

#[test]
fn test_remote_sessions() {
    let local_session = Session::test();
    let remote_session = Session::new(
        SessionInfo::new_for_test()
            .with_session_type(BootstrapSessionType::WarpifiedRemote)
            .with_hostname("remote-host".to_string())
            .with_user("remote-user".to_string()),
        Arc::new(TestCommandExecutor {}),
    );

    let local_ctx = GeneratorContext {
        active_block_metadata: &BlockMetadata::new(Some(local_session.id()), None),
        active_session: Some(&local_session),
        current_environment: &Default::default(),
    };

    let remote_ctx = GeneratorContext {
        active_block_metadata: &BlockMetadata::new(Some(remote_session.id()), None),
        active_session: Some(&remote_session),
        current_environment: &Default::default(),
    };

    // The Username and Hostname chips are always present.
    assert_eq!(
        super::username(&local_ctx)
            .as_ref()
            .and_then(|v| v.as_text()),
        Some("local:user")
    );
    assert_eq!(
        super::username(&remote_ctx)
            .as_ref()
            .and_then(|v| v.as_text()),
        Some("remote-user")
    );
    assert_eq!(
        super::hostname(&local_ctx)
            .as_ref()
            .and_then(|v| v.as_text()),
        Some("local:host")
    );
    assert_eq!(
        super::hostname(&remote_ctx)
            .as_ref()
            .and_then(|v| v.as_text()),
        Some("remote-host")
    );

    // The SSH chip is only shown for remote sessions.
    assert_eq!(super::ssh_session(&local_ctx), None);
    assert_eq!(
        super::ssh_session(&remote_ctx)
            .as_ref()
            .and_then(|v| v.as_text()),
        Some("remote-user@remote-host")
    );
}

#[test]
fn test_node_version() {
    use crate::context_chips::context_chip::Environment;
    use crate::terminal::model::block::BlockMetadata;
    use crate::terminal::model::session::Session;

    let session = Session::test();
    let block_metadata = BlockMetadata::new(Some(session.id()), None);

    // Test with no node version
    let environment_no_node = Environment::default();
    let ctx_no_node = GeneratorContext {
        active_block_metadata: &block_metadata,
        active_session: Some(&session),
        current_environment: &environment_no_node,
    };
    assert_eq!(super::node_version(&ctx_no_node), None);

    // Test with node version - create environment with node version
    let environment_with_node = Environment::new(
        None,                        // virtual_env
        None,                        // conda_env
        Some("v18.0.0".to_string()), // node_version
    );
    let ctx_with_node = GeneratorContext {
        active_block_metadata: &block_metadata,
        active_session: Some(&session),
        current_environment: &environment_with_node,
    };
    assert_eq!(
        super::node_version(&ctx_with_node)
            .as_ref()
            .and_then(|v| v.as_text()),
        Some("v18.0.0")
    );
}

#[test]
fn cmd_exe_chip_commands_only_invoke_executables() {
    use super::{kubernetes_current_context, shell_git_branch, shell_git_line_changes};

    for generator in [
        shell_git_branch(),
        shell_git_line_changes(),
        kubernetes_current_context(),
    ] {
        let command = generator
            .cmd_exe_command()
            .expect("chip should have a cmd.exe command");
        let program = command.split_whitespace().next().unwrap();
        assert!(
            generator.dependencies().iter().any(|dep| dep == program),
            "{command} should start with one of its dependencies"
        );
        // PowerShell-only syntax would be passed to cmd.exe verbatim.
        for powershell_syntax in ["$", "{", "Split-Path", "Measure-Object"] {
            assert!(
                !command.contains(powershell_syntax),
                "{command} contains {powershell_syntax}"
            );
        }
    }
}

#[test]
fn direct_git_branch_status_matches_shell_format() {
    use warp_completer::completer::{CommandExitStatus, CommandOutput};

    fn output(succeeded: bool, stdout: &str) -> CommandOutput {
        CommandOutput {
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
            status: if succeeded {
                CommandExitStatus::Success
            } else {
                CommandExitStatus::Failure
            },
            exit_code: None,
        }
    }
    let format = |outputs: [CommandOutput; 3]| super::format_git_branch_status(&outputs);

    assert_eq!(
        format([
            output(true, "main\n"),
            output(true, "abc123\n"),
            output(true, "2\t1500\t0\n"),
        ]),
        Some("main • ↑2 ↓999+\n".to_owned())
    );
    assert_eq!(
        format([
            output(true, "main\n"),
            output(true, "abc123\n"),
            output(true, "0\t0\t3\n"),
        ]),
        Some("main • ⇅\n".to_owned())
    );
    assert_eq!(
        format([
            output(false, ""),
            output(true, "abc123\n"),
            output(false, "fatal: no upstream"),
        ]),
        Some("abc123\n".to_owned())
    );
    assert_eq!(
        format([
            output(true, "main\n"),
            output(true, "abc123\n"),
            output(true, "0\t0\t0\n"),
        ]),
        Some("main\n".to_owned())
    );
    assert_eq!(
        format([output(false, ""), output(false, ""), output(false, "")]),
        None
    );
}
