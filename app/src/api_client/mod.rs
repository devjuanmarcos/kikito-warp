//! API client ("modo Postman"): requests stored as YAML under `.kikito/api/` in the project.

mod agent;
mod view;
mod view_auth;
mod view_cookies;
mod view_environments;
mod view_graphql;
mod view_request;
mod view_response;
mod view_sidebar;
mod view_socket;
mod view_style;

use kikito_api::{
    assertions, cookies, format, graphql, http, import, model, oauth, postman, session, storage,
    variables, ws,
};
pub(crate) use view::{ApiClientView, init};
