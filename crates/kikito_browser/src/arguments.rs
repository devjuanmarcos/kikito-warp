//! Checks tool arguments against the tool's own schema, so a wrong call says how to fix itself.

use serde_json::{Map, Value};

/// Returns `arguments` with numbers and booleans sent as text converted, or what is wrong with
/// them. Only the top level is checked; nested values are up to each tool.
pub(crate) fn check(schema: &Value, arguments: &Value) -> Result<Value, String> {
    let empty = Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&empty);
    let given = match arguments {
        Value::Null => return check(schema, &Value::Object(empty.clone())),
        Value::Object(given) => given,
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            return Err("os argumentos precisam ser um objeto JSON".to_owned());
        }
    };
    let mut checked = Map::new();
    for (name, value) in given {
        let Some(property) = properties.get(name) else {
            return Err(format!(
                "parâmetro desconhecido: {name}. {}",
                accepted(schema, properties)
            ));
        };
        if value.is_null() {
            continue;
        }
        let value = convert(property, value).ok_or_else(|| {
            let mut problem = format!(
                "{name} precisa ser {}, e veio {value}",
                type_label(property)
            );
            if let Some(description) = property["description"].as_str() {
                problem.push_str(&format!(". {name}: {description}"));
            }
            problem
        })?;
        if let Some(options) = property["enum"].as_array()
            && !options.contains(&value)
        {
            let options: Vec<&str> = options.iter().filter_map(Value::as_str).collect();
            return Err(format!(
                "{name} inválido: {value}. Use um de: {}",
                options.join(", ")
            ));
        }
        checked.insert(name.clone(), value);
    }
    let missing: Vec<&str> = required(schema)
        .filter(|name| !checked.contains_key(*name))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "parâmetro obrigatório ausente: {}. {}",
            missing.join(", "),
            accepted(schema, properties)
        ));
    }
    Ok(Value::Object(checked))
}

fn required(schema: &Value) -> impl Iterator<Item = &str> {
    schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn accepted(schema: &Value, properties: &Map<String, Value>) -> String {
    if properties.is_empty() {
        return "Esta ferramenta não recebe parâmetros.".to_owned();
    }
    let names: Vec<String> = properties
        .keys()
        .map(|name| {
            if required(schema).any(|required| required == name) {
                format!("{name} (obrigatório)")
            } else {
                name.clone()
            }
        })
        .collect();
    format!("Aceitos: {}.", names.join(", "))
}

fn convert(property: &Value, value: &Value) -> Option<Value> {
    let text = value.as_str().map(str::trim);
    match property["type"].as_str() {
        Some("string") => value.is_string().then(|| value.clone()),
        Some("array") => value.is_array().then(|| value.clone()),
        Some("object") => value.is_object().then(|| value.clone()),
        Some("boolean") => match text {
            Some("true") => Some(Value::Bool(true)),
            Some("false") => Some(Value::Bool(false)),
            Some(_) => None,
            None => value.is_boolean().then(|| value.clone()),
        },
        Some("integer") => value
            .as_i64()
            .or_else(|| text?.parse().ok())
            .or_else(|| {
                let number = value.as_f64()?;
                (number.fract() == 0. && number.abs() < 1e15).then_some(number as i64)
            })
            .map(Value::from)
            .or_else(|| value.is_u64().then(|| value.clone())),
        Some("number") => match text {
            Some(text) => text.parse::<f64>().ok().map(Value::from),
            None => value.is_number().then(|| value.clone()),
        },
        Some(_) | None => Some(value.clone()),
    }
}

fn type_label(property: &Value) -> &'static str {
    match property["type"].as_str() {
        Some("string") => "um texto",
        Some("array") => "uma lista",
        Some("object") => "um objeto",
        Some("boolean") => "true ou false",
        Some("integer") => "um número inteiro",
        Some("number") => "um número",
        Some(_) | None => "outro valor",
    }
}

#[cfg(test)]
#[path = "arguments_tests.rs"]
mod tests;
