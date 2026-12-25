use super::*;

#[test]
fn parameters_of_every_framework_become_variables() {
    for (route, expected) in [
        ("/users/{id}", "{{baseUrl}}/users/{{id}}"),
        ("users/{id:int}/posts", "{{baseUrl}}/users/{{id}}/posts"),
        ("/users/{id:guid?}", "{{baseUrl}}/users/{{id}}"),
        ("/users/{id?}", "{{baseUrl}}/users/{{id}}"),
        ("/cep/{cep:[0-9]{8}}/x", "{{baseUrl}}/cep/{{cep}}/x"),
        ("/files/{*path}", "{{baseUrl}}/files/{{path}}"),
        ("/users/:id", "{{baseUrl}}/users/{{id}}"),
        ("/users/:id(\\d+)/x", "{{baseUrl}}/users/{{id}}/x"),
        ("/users/<int:user_id>", "{{baseUrl}}/users/{{user_id}}"),
        ("/users/[userId]", "{{baseUrl}}/users/{{userId}}"),
        ("/docs/[...slug]", "{{baseUrl}}/docs/{{slug}}"),
        (
            "/f/{name}.{ext}?a={{b}}",
            "{{baseUrl}}/f/{{name}}.{{ext}}?a={{b}}",
        ),
        ("{{baseUrl}}/users/{{id}}", "{{baseUrl}}/users/{{id}}"),
        ("{{auth}}/token", "{{auth}}/token"),
        (
            "http://localhost:3000/a/:b",
            "http://localhost:3000/a/{{b}}",
        ),
        ("https://api.x.com", "https://api.x.com"),
        ("/", "{{baseUrl}}/"),
        ("", "{{baseUrl}}"),
    ] {
        assert_eq!(to_url(route), expected, "{route}");
        assert_eq!(to_url(expected), expected, "again: {route}");
    }
}

#[test]
fn the_same_route_has_the_same_key() {
    let key = route_key(HttpMethod::Get, "/Users/{id}/");
    for same in [
        "{{baseUrl}}/users/{{userId}}",
        "{{base_url}}/users/:x?page=1",
        "http://localhost:5000/users/{{id}}",
    ] {
        assert_eq!(route_key(HttpMethod::Get, same), key, "{same}");
    }
    for other in [
        "/users",
        "{{other}}/users/{{id}}",
        "https://x.com/users/{{id}}",
    ] {
        assert_ne!(route_key(HttpMethod::Get, other), key, "{other}");
    }
    assert_ne!(route_key(HttpMethod::Delete, "/users/{id}"), key);
}
