//! Development environments of a Kikito project: which services start together, in which order
//! and on which ports. Everything here blocks; run it off the UI thread.

mod detect;
mod model;
mod ports;
mod storage;

pub use detect::{Detected, detect, environment_from, folders as project_folders};
pub use model::{
    Environment, Ports, Project, Ready, Service, ServiceKind, compose_services,
    compose_stop_arguments,
};
pub use ports::{PortOwner, http_ready, port_free, port_open, port_owner, suggest_port};
pub use storage::{
    environment_yaml, install_command, is_trusted, load_project, missing_install, project_file,
    project_with_environments, save_project, trust, update_project,
};
