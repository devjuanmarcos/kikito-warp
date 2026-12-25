//! Reads whatever collection or API description another tool wrote.

use std::collections::HashSet;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::model::{ApiRequest, Collection, Variable};
use crate::postman::{Imported, ImportedEnvironment, ImportedSecret};
use crate::routes::route_key;
use crate::secrets::names_used;
use crate::{insomnia, openapi, postman};

const BASE_URL: &str = "baseUrl";

/// What [`read`] takes, as shown to people and agents.
pub const FORMATS: &str =
    "OpenAPI 3, Swagger 2, coleção do Postman v2.1 ou exportação do Insomnia (v4 JSON ou v5 YAML)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    OpenApi,
    Postman,
    Insomnia,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenApi => "OpenAPI",
            Self::Postman => "Postman",
            Self::Insomnia => "Insomnia",
        }
    }
}

pub struct Document {
    pub source: Source,
    pub imported: Imported,
    /// `(description, address)`, in the order of the document.
    pub servers: Vec<(String, String)>,
}

/// What importing a document makes of a collection.
pub struct Addition {
    pub collection: Collection,
    /// To store before the collection, which only refers to them.
    pub secrets: Vec<ImportedSecret>,
    /// Shown to the person who imported.
    pub summary: String,
}

impl Document {
    /// Adds to `known` what it does not have yet, changing nothing that is there. A collection
    /// that `is_new` has only an example address, which the document's own replaces.
    pub fn add_to(self, known: &Collection, is_new: bool) -> Addition {
        let mut imported = self.imported;
        let address = |url: &str| Variable {
            name: BASE_URL.to_owned(),
            value: url.to_owned(),
            ..Default::default()
        };
        let servers: Vec<&(String, String)> = self
            .servers
            .iter()
            .filter(|(_, url)| url.contains("://"))
            .collect();
        if let Some((_, url)) = servers.first() {
            imported.variables.push(address(url));
        }
        if servers.len() > 1 {
            let environments = servers.iter().map(|(name, url)| ImportedEnvironment {
                name: if name.is_empty() { url } else { name }.clone(),
                variables: vec![address(url)],
            });
            imported.environments.extend(environments);
        }

        let existing: HashSet<(String, String)> = known
            .requests()
            .map(|stored| identity(&stored.request))
            .collect();
        let found = imported.requests.len();
        imported
            .requests
            .retain(|(_, request)| !existing.contains(&identity(request)));
        let added = imported.requests.len();
        let mut summary = format!("{added} requisições importadas ({})", self.source.label());
        if added < found {
            summary.push_str(&format!(". Já existiam: {}", found - added));
        }
        if let Some(skipped) = imported.skipped_summary() {
            summary.push_str(&format!(". Ficou de fora: {skipped}"));
        }

        let mut start = known.clone();
        let uses_address = imported.requests.is_empty()
            || imported
                .requests
                .iter()
                .any(|(_, request)| names_used(request).iter().any(|name| name == BASE_URL));
        let has_address = imported.variables.iter().any(|v| v.name == BASE_URL);
        if is_new
            && (has_address || !uses_address)
            && let Some(base) = start.environments.iter_mut().find(|env| env.is_base())
        {
            base.variables.retain(|variable| variable.name != BASE_URL);
        }
        let secrets = postman::take_secrets(&mut imported, &start);
        Addition {
            collection: postman::merge(&start, imported),
            secrets,
            summary,
        }
    }
}

fn identity(request: &ApiRequest) -> (String, String) {
    (
        route_key(request.method, &request.url),
        request.name.trim().to_lowercase(),
    )
}

/// Finds out the format of `text` by its content.
pub fn read(text: &str) -> Result<Document> {
    let document = openapi::parse(text)?;
    if openapi::is_openapi(&document) {
        let openapi::Document { imported, servers } = openapi::import(&document)?;
        return Ok(Document {
            source: Source::OpenApi,
            imported,
            servers,
        });
    }
    let (source, imported) = if insomnia::is_insomnia(&document) {
        (Source::Insomnia, insomnia::import(&document)?)
    } else if document.get("info").is_some() && document.get("item").is_some_and(Value::is_array) {
        (
            Source::Postman,
            postman::import(text.trim_start_matches('\u{feff}'))?,
        )
    } else {
        bail!("formato não reconhecido: esperado {FORMATS}");
    };
    Ok(Document {
        source,
        imported,
        servers: Vec::new(),
    })
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
