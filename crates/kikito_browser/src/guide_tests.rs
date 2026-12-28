use serde_json::json;

use super::*;
use crate::tools::definitions;

#[test]
fn every_topic_is_readable_and_listed_in_the_index() {
    let index = read(&json!({})).unwrap();
    for (topic, text) in TOPICS {
        assert_eq!(read(&json!({ "topico": topic })).unwrap(), *text);
        assert!(text.starts_with("# "), "{topic}");
        assert!(
            *topic == DEFAULT_TOPIC || index.contains(&format!("`{topic}`")),
            "{topic} is missing from the index"
        );
    }
}

#[test]
fn guides_only_name_tools_that_exist() {
    let names: Vec<String> = definitions()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    let prefixes = [
        "browser_",
        "docker_",
        "banco_",
        "ambientes_",
        "designs_",
        "kikito_",
        "api_",
        "pr_",
    ];
    for (topic, text) in TOPICS {
        for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if prefixes
                .iter()
                .any(|prefix| word.starts_with(prefix) && word.len() > prefix.len())
            {
                assert!(names.iter().any(|name| name == word), "{topic}: {word}");
            }
        }
    }
}

#[test]
fn calls_shown_in_the_guides_are_accepted_by_the_tools() {
    let mut checked = 0;
    for (topic, text) in TOPICS {
        for definition in definitions() {
            let name = definition["name"].as_str().unwrap();
            for (start, _) in text.match_indices(&format!("{name}({{")) {
                let call = &text[start + name.len() + 1..];
                let arguments = serde_json::Deserializer::from_str(call)
                    .into_iter::<serde_json::Value>()
                    .next()
                    .unwrap()
                    .unwrap_or_else(|error| panic!("{topic}: {name}: {error}"));
                crate::arguments::check(&definition["inputSchema"], &arguments)
                    .unwrap_or_else(|error| panic!("{topic}: {name}: {error}"));
                checked += 1;
            }
        }
    }
    assert!(checked > 20, "{checked}");
}
