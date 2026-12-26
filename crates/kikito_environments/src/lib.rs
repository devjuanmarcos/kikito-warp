//! Development environments of a Kikito project: which services start together, in which order
//! and on which ports. Everything here blocks; run it off the UI thread.

mod detect;
mod model;
mod ports;
mod processes;
mod saves;
mod storage;
mod task_trust;
mod tasks;

pub use detect::{Detected, detect, environment_from, folders as project_folders};
pub use model::{
    Environment, Ports, Project, Ready, Service, ServiceKind, compose_services,
    compose_stop_arguments,
};
pub use ports::{PortOwner, http_ready, port_free, port_open, port_owner, suggest_port};
pub use processes::{end_leftover, end_portless_leftovers, end_program, service_mark};
pub use saves::{SavedFiles, is_watched};
pub use storage::{
    environment_yaml, install_command, is_trusted, load_project, missing_install, project_file,
    project_with_environments, save_project, trust, update_project,
};
pub use task_trust::{TaskTrust, task_trust, trust_tasks, trusted_tasks};
pub use tasks::{Task, TaskFile, TaskKind, TaskTool, find_tasks, reread_tasks};
