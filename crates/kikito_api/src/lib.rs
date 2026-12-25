//! API collections of a Kikito project, stored under `<project>/.kikito/api`: the format the API
//! tab reads, the edits agents make through MCP, imports, and the requests themselves.

pub mod assertions;
pub mod edit;
pub mod format;
pub mod http;
pub mod import;
pub mod insomnia;
pub mod model;
pub mod openapi;
pub mod postman;
pub mod routes;
pub mod secrets;
pub mod storage;
pub mod variables;
