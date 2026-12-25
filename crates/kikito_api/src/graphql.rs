//! GraphQL over HTTP: the body of a request and the schema of its server.

use std::fmt::Write;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::http::ApiResponse;
use crate::model::{ApiRequest, BodyKind, HttpMethod, RequestBody};

/// Asks for the whole schema. Seven levels are enough for the deepest type in use, `[[T!]!]!`.
const INTROSPECTION: &str = "query IntrospectionQuery {
  __schema {
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types {
      kind
      name
      description
      fields(includeDeprecated: true) {
        name
        description
        args { ...Input }
        type { ...Type }
        isDeprecated
      }
      inputFields { ...Input }
      interfaces { ...Type }
      enumValues(includeDeprecated: true) { name isDeprecated }
      possibleTypes { ...Type }
    }
  }
}
fragment Input on __InputValue { name type { ...Type } defaultValue }
fragment Type on __Type {
  kind name
  ofType { kind name ofType { kind name ofType { kind name ofType {
    kind name ofType { kind name ofType { kind name } }
  } } } }
}";

const BUILT_IN: [&str; 5] = ["String", "Int", "Float", "Boolean", "ID"];

/// The JSON a server expects, from the texts of the request with its variables already in place.
pub fn body(query: &str, variables: &str) -> Result<String, String> {
    if query.trim().is_empty() {
        return Err("Escreva a consulta GraphQL.".to_owned());
    }
    let variables = match variables.trim() {
        "" => json!({}),
        text => serde_json::from_str::<Value>(text)
            .map_err(|error| format!("As variáveis do GraphQL não são um JSON válido: {error}"))?,
    };
    if !variables.is_object() {
        return Err(
            "As variáveis do GraphQL precisam ser um objeto JSON: {\"nome\": …}.".to_owned(),
        );
    }
    Ok(json!({ "query": query, "variables": variables }).to_string())
}

/// `request` asking for the schema instead, with the same address, login and headers.
pub fn schema_request(request: &ApiRequest) -> ApiRequest {
    ApiRequest {
        method: HttpMethod::Post,
        body: RequestBody {
            kind: BodyKind::Graphql,
            content: INTROSPECTION.to_owned(),
            variables: String::new(),
        },
        ..request.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schema {
    /// In the schema definition language.
    pub text: String,
    /// Types of the server's own, without the ones every schema has.
    pub types: usize,
}

/// Lists come as `null` where they do not apply.
fn list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Option::<Value>::deserialize(deserializer)?.unwrap_or_else(|| json!([]));
    serde_json::from_value(value).map_err(serde::de::Error::custom)
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSchema {
    query_type: Named,
    mutation_type: Option<Named>,
    subscription_type: Option<Named>,
    types: Vec<RawType>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawType {
    kind: String,
    name: String,
    description: Option<String>,
    #[serde(default, deserialize_with = "list")]
    fields: Vec<Field>,
    #[serde(default, deserialize_with = "list")]
    input_fields: Vec<Input>,
    #[serde(default, deserialize_with = "list")]
    interfaces: Vec<TypeRef>,
    #[serde(default, deserialize_with = "list")]
    enum_values: Vec<EnumValue>,
    #[serde(default, deserialize_with = "list")]
    possible_types: Vec<TypeRef>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Field {
    name: String,
    description: Option<String>,
    #[serde(default, deserialize_with = "list")]
    args: Vec<Input>,
    #[serde(rename = "type")]
    of: TypeRef,
    #[serde(default)]
    is_deprecated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Input {
    name: String,
    #[serde(rename = "type")]
    of: TypeRef,
    default_value: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnumValue {
    name: String,
    #[serde(default)]
    is_deprecated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TypeRef {
    kind: String,
    name: Option<String>,
    of_type: Option<Box<TypeRef>>,
}

impl TypeRef {
    fn text(&self) -> String {
        let inner = || {
            self.of_type
                .as_ref()
                .map_or_else(|| "?".to_owned(), |of| of.text())
        };
        match self.kind.as_str() {
            "NON_NULL" => format!("{}!", inner()),
            "LIST" => format!("[{}]", inner()),
            _ => self.name.clone().unwrap_or_else(|| "?".to_owned()),
        }
    }
}

impl Input {
    fn text(&self) -> String {
        let default = self
            .default_value
            .as_ref()
            .map(|value| format!(" = {value}"))
            .unwrap_or_default();
        format!("{}: {}{default}", self.name, self.of.text())
    }
}

fn describe(out: &mut String, indent: &str, description: Option<&str>) {
    for line in description.unwrap_or_default().trim().lines() {
        let _ = writeln!(out, "{indent}# {}", line.trim());
    }
}

fn deprecated(is_deprecated: bool) -> &'static str {
    if is_deprecated { " @deprecated" } else { "" }
}

fn names(types: &[TypeRef], separator: &str) -> String {
    let names: Vec<String> = types.iter().map(TypeRef::text).collect();
    names.join(separator)
}

impl RawType {
    fn write(&self, out: &mut String) {
        describe(out, "", self.description.as_deref());
        let name = &self.name;
        let keyword = match self.kind.as_str() {
            "SCALAR" => {
                let _ = writeln!(out, "scalar {name}");
                return;
            }
            "UNION" => {
                let _ = writeln!(out, "union {name} = {}", names(&self.possible_types, " | "));
                return;
            }
            "ENUM" => "enum",
            "INPUT_OBJECT" => "input",
            "INTERFACE" => "interface",
            _ => "type",
        };
        let implements = if self.interfaces.is_empty() {
            String::new()
        } else {
            format!(" implements {}", names(&self.interfaces, " & "))
        };
        let _ = writeln!(out, "{keyword} {name}{implements} {{");
        for field in &self.fields {
            describe(out, "  ", field.description.as_deref());
            let args: Vec<String> = field.args.iter().map(Input::text).collect();
            let args = if args.is_empty() {
                String::new()
            } else {
                format!("({})", args.join(", "))
            };
            let _ = writeln!(
                out,
                "  {}{args}: {}{}",
                field.name,
                field.of.text(),
                deprecated(field.is_deprecated)
            );
        }
        for field in &self.input_fields {
            let _ = writeln!(out, "  {}", field.text());
        }
        for value in &self.enum_values {
            let _ = writeln!(out, "  {}{}", value.name, deprecated(value.is_deprecated));
        }
        out.push_str("}\n");
    }
}

/// The schema in the answer to a [`schema_request`].
pub fn read_schema(response: &ApiResponse) -> Result<Schema, String> {
    let refused = |reason: &str| {
        Err(format!(
            "O servidor não deu o esquema ({}). {reason}",
            response.status_line()
        ))
    };
    if response.truncated {
        return refused("Ele passa do limite de download.");
    }
    let Some(mut json) = response.json() else {
        return refused("A resposta não é JSON: confira o endereço.");
    };
    let schema = json
        .pointer_mut("/data/__schema")
        .map(Value::take)
        .unwrap_or_default();
    if schema.is_null() {
        let message = json
            .pointer("/errors/0/message")
            .and_then(Value::as_str)
            .unwrap_or("A leitura do esquema pode estar desligada nele.");
        return refused(message);
    }
    let RawSchema {
        query_type,
        mutation_type,
        subscription_type,
        mut types,
    } = serde_json::from_value(schema)
        .map_err(|error| format!("O esquema veio em um formato desconhecido: {error}"))?;
    let roots: Vec<(&str, String)> = [
        ("query", Some(query_type)),
        ("mutation", mutation_type),
        ("subscription", subscription_type),
    ]
    .into_iter()
    .filter_map(|(operation, root)| Some((operation, root?.name)))
    .collect();
    types.retain(|of| !of.name.starts_with("__") && !BUILT_IN.contains(&of.name.as_str()));
    let position = |name: &str| {
        roots
            .iter()
            .position(|(_, root)| root == name)
            .unwrap_or(roots.len())
    };
    types.sort_by(|a, b| (position(&a.name), &a.name).cmp(&(position(&b.name), &b.name)));

    let mut text = String::new();
    let is_usual = |(operation, name): &(&str, String)| operation.eq_ignore_ascii_case(name);
    if !roots.iter().all(is_usual) {
        text.push_str("schema {\n");
        for (operation, name) in &roots {
            let _ = writeln!(text, "  {operation}: {name}");
        }
        text.push_str("}\n\n");
    }
    for of in &types {
        of.write(&mut text);
        text.push('\n');
    }
    Ok(Schema {
        text: text.trim_end().to_owned(),
        types: types.len(),
    })
}

#[cfg(test)]
#[path = "graphql_tests.rs"]
mod tests;
