//! API collections of a Kikito project, stored under `<project>/.kikito/api`: the format the API
//! tab reads, the edits agents make through MCP, imports, and the requests themselves.

pub mod assertions;
pub mod cookies;
pub mod edit;
pub mod format;
pub mod graphql;
pub mod http;
pub mod import;
pub mod insomnia;
pub mod model;
pub mod oauth;
pub mod openapi;
pub mod postman;
pub mod routes;
pub mod secrets;
pub mod session;
pub mod storage;
#[cfg(test)]
mod test_server;
pub mod variables;
pub mod ws;
