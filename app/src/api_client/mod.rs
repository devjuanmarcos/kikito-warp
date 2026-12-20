//! API client ("modo Postman"): requests stored as YAML under `.kikito/api/` in the project.

mod agent;
mod assertions;
mod format;
mod http;
mod model;
mod postman;
mod storage;
mod variables;
mod view;
mod view_environments;
mod view_request;
mod view_response;
mod view_sidebar;
mod view_style;

pub(crate) use view::{ApiClientView, init};
