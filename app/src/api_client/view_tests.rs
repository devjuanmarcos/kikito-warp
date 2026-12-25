use kikito_api::edit::{self, Batch, EnvironmentEdit, RequestEdit, VariableEdit};
use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::vec2f;
use warpui::platform::WindowStyle;
use warpui::{App, Presenter, WindowInvalidation};

use super::*;
use crate::notebooks::editor::keys::NotebookKeybindings;
use crate::test_util::terminal::initialize_app_for_terminal_view;

fn initialize_app(app: &mut App) {
    initialize_app_for_terminal_view(app);
    app.add_singleton_model(NotebookKeybindings::new);
}

#[test]
fn secret_keys_are_file_name_safe_and_distinct() {
    let key = secret_key(r"d:\projetos\fixture", "local", "password");
    assert!(key.starts_with("KikitoApi-"));
    assert!(key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    assert_ne!(
        key,
        secret_key(r"d:\projetos\fixture", "staging", "password")
    );
    assert_ne!(key, secret_key(r"d:\projetos\outro", "local", "password"));
    assert_eq!(key, secret_key(r"d:\projetos\fixture", "local", "password"));
}

#[test]
fn spacing_in_a_hand_written_request_is_not_an_edit() {
    let mut written = ApiRequest::new(" Criar ");
    written.url = "{{baseUrl}}/a\n".to_owned();
    written.body = RequestBody {
        kind: BodyKind::Json,
        content: "{\n  \"a\": 1\n}\n".to_owned(),
        ..Default::default()
    };
    written.tests = "status == 200\n".to_owned();
    let mut edited = ApiRequest::new("Criar");
    edited.url = "{{baseUrl}}/a".to_owned();
    edited.body = RequestBody {
        kind: BodyKind::Json,
        content: "{\n  \"a\": 1\n}".to_owned(),
        ..Default::default()
    };
    edited.tests = "status == 200".to_owned();
    assert_eq!(as_edited(&written), edited);
    assert_eq!(as_edited(&edited), edited);
}

#[test]
fn auth_kind_follows_stored_auth() {
    assert_eq!(AuthKind::of(&RequestAuth::None), AuthKind::None);
    assert_eq!(
        AuthKind::of(&RequestAuth::Bearer {
            token: String::new()
        }),
        AuthKind::Bearer
    );
    assert_eq!(
        AuthKind::of(&RequestAuth::Basic {
            username: String::new(),
            password: String::new()
        }),
        AuthKind::Basic
    );
    assert_eq!(
        AuthKind::of(&RequestAuth::OAuth2(OAuth2Config::default())),
        AuthKind::OAuth2
    );
}

#[test]
fn a_client_secret_typed_in_the_tab_stays_out_of_the_files() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let project = tempfile::tempdir().unwrap();
        let (_, view) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            ApiClientView::new(project.path().to_owned(), "Loja", ctx)
        });
        wait_until(&mut app, &view, |view| view.collection.is_some()).await;
        let request = ApiRequest {
            name: "Perfil".to_owned(),
            url: "{{baseUrl}}/perfil".to_owned(),
            auth: RequestAuth::OAuth2(OAuth2Config {
                token_url: "https://login.exemplo.com/token".to_owned(),
                client_id: "kikito".to_owned(),
                client_secret: "segredo-do-cliente".to_owned(),
                ..Default::default()
            }),
            ..Default::default()
        };
        view.update(&mut app, |view, ctx| {
            view.load_request(request.clone(), ctx);
            assert_eq!(view.current_request(ctx), request);
            assert!(view.login_key.is_ok());
            view.handle_action(&ApiClientAction::Save, ctx);
        });
        wait_until(&mut app, &view, |view| view.selected.is_some()).await;
        let folder = project.path().join(".kikito/api/loja-api");
        let saved = std::fs::read_to_string(folder.join("perfil.yaml")).unwrap();
        assert!(saved.contains("{{clientSecret}}"), "{saved}");
        assert!(!saved.contains("segredo-do-cliente"), "{saved}");
        view.read(&app, |view, _| {
            let base = view.collection.as_ref().unwrap().base_environment();
            assert!(base.unwrap().variable("clientSecret").unwrap().secret);
        });
    });
}

#[test]
fn a_graphql_request_keeps_its_variables() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let (_, view) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            ApiClientView::new(PathBuf::from("pasta-que-nao-existe"), "Loja", ctx)
        });
        let request = ApiRequest {
            name: "Pedidos".to_owned(),
            method: HttpMethod::Post,
            url: "{{baseUrl}}/graphql".to_owned(),
            body: RequestBody {
                kind: BodyKind::Graphql,
                content: "query P($id: ID) { pedidos(id: $id) { id } }".to_owned(),
                variables: "{\"id\": 1}".to_owned(),
            },
            ..Default::default()
        };
        view.update(&mut app, |view, ctx| {
            view.load_request(request.clone(), ctx);
            assert_eq!(view.current_request(ctx), request);
            view.handle_action(&ApiClientAction::SetBodyKind(BodyKind::Json), ctx);
            assert_eq!(view.current_request(ctx).body.variables, "");

            view.load_request(ApiRequest::new("Nova"), ctx);
            view.handle_action(&ApiClientAction::SetBodyKind(BodyKind::Graphql), ctx);
            assert_eq!(view.current_request(ctx).method, HttpMethod::Post);
        });
    });
}

#[test]
fn an_open_menu_borrows_the_focus_from_the_field_in_use() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let (_, view) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            ApiClientView::new(PathBuf::from("pasta-que-nao-existe"), "Loja", ctx)
        });
        let url_editor = view.read(&app, |view, _| view.url_editor.clone());
        for open in [
            ApiClientAction::ToggleMenu(MenuKind::Collection),
            ApiClientAction::OpenRowMenu {
                row: "folder:clientes".to_owned(),
                offset: Vector2F::zero(),
            },
        ] {
            view.update(&mut app, |view, ctx| view.focus(ctx));
            assert!(app.read(|ctx| url_editor.is_focused(ctx)));

            view.update(&mut app, |view, ctx| view.handle_action(&open, ctx));
            assert!(app.read(|ctx| view.is_focused(ctx)));

            view.update(&mut app, |view, ctx| {
                view.handle_action(&ApiClientAction::CloseMenus, ctx)
            });
            assert!(app.read(|ctx| url_editor.is_focused(ctx)));
        }
    });
}

fn route(folder: &str, method: HttpMethod, url: &str) -> RequestEdit {
    RequestEdit {
        folder: Some(folder.to_owned()),
        name: Some(format!("{} {url}", method.as_str())),
        method: Some(method),
        url: Some(url.to_owned()),
        ..Default::default()
    }
}

/// Lets the background work go on until `done`.
async fn wait_until(
    app: &mut App,
    view: &ViewHandle<ApiClientView>,
    done: impl Fn(&ApiClientView) -> bool,
) {
    for _ in 0..200 {
        if view.read(app, |view, _| done(view)) {
            return;
        }
        Timer::after(Duration::from_millis(25)).await;
    }
    panic!("the view did not get there");
}

#[test]
fn what_an_agent_writes_shows_up_without_reloading_by_hand() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let project = tempfile::tempdir().unwrap();
        let folder = project.path().to_owned();
        let (_, view) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            ApiClientView::new(folder.clone(), "Loja", ctx)
        });
        wait_until(&mut app, &view, |view| view.collection.is_some()).await;

        let batch = Batch {
            requests: vec![
                route("Clientes", HttpMethod::Get, "/clientes"),
                route("Clientes", HttpMethod::Post, "/clientes"),
            ],
            environments: vec![EnvironmentEdit {
                name: "Base".to_owned(),
                variables: vec![VariableEdit {
                    name: "senha".to_owned(),
                    value: Some("valor-local".to_owned()),
                    secret: true,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        edit::save(&folder, Some("Loja"), &batch, false).unwrap();
        view.update(&mut app, |view, ctx| view.check_disk(ctx));
        wait_until(&mut app, &view, |view| {
            view.collection
                .as_ref()
                .is_some_and(|collection| collection.requests().count() == 2)
        })
        .await;
        view.read(&app, |view, _| {
            assert_eq!(view.load_error, None);
            let base = BASE_ENVIRONMENT_ID;
            assert_eq!(
                view.local_secrets.get(base, "senha").unwrap(),
                "valor-local"
            );
            let collection = view.collection.as_ref().unwrap();
            assert_eq!(collection.folders.last().unwrap().name, "Clientes");
        });

        let other = Batch {
            requests: vec![route("Pedidos", HttpMethod::Get, "/pedidos")],
            ..Default::default()
        };
        edit::save(&folder, Some("Outra"), &other, false).unwrap();
        view.update(&mut app, |view, ctx| view.check_disk(ctx));
        wait_until(&mut app, &view, |view| view.collections.len() == 2).await;
        view.read(&app, |view, _| {
            assert_eq!(view.collection.as_ref().unwrap().name, "Loja");
        });
        view.update(&mut app, |view, ctx| {
            view.handle_action(&ApiClientAction::SelectCollection("outra".to_owned()), ctx)
        });
        wait_until(&mut app, &view, |view| view.collection.is_some()).await;
        view.read(&app, |view, _| {
            assert_eq!(view.collection.as_ref().unwrap().name, "Outra");
            assert_eq!(view.selected.as_ref().unwrap().folder, "pedidos");
        });
    });
}

const INSOMNIA: &str = r#"
type: collection.insomnia.rest/5.0
name: Loja
collection:
  - name: Clientes
    children:
      - name: Listar clientes
        method: GET
        url: "{{ _.host }}/clientes"
environments:
  name: Base
  data: { host: "http://localhost:5000" }
"#;

#[test]
fn an_insomnia_file_becomes_requests_of_the_tab() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("insomnia.yaml");
        std::fs::write(&file, INSOMNIA).unwrap();
        let (_, view) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            ApiClientView::new(project.path().to_owned(), "Loja", ctx)
        });
        wait_until(&mut app, &view, |view| view.collection.is_some()).await;
        let action = ApiClientAction::ImportCollectionFile(file.to_string_lossy().into_owned());
        view.update(&mut app, |view, ctx| view.handle_action(&action, ctx));
        wait_until(&mut app, &view, |view| {
            view.collection
                .as_ref()
                .is_some_and(|collection| collection.requests().count() == 1)
        })
        .await;
        view.read(&app, |view, _| {
            let base = view
                .collection
                .as_ref()
                .unwrap()
                .base_environment()
                .unwrap();
            assert_eq!(
                base.variable("host").unwrap().value,
                "http://localhost:5000"
            );
        });
    });
}

#[test]
fn opening_a_request_puts_it_in_the_place_of_the_tree() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let (_, view) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            ApiClientView::new(PathBuf::from("pasta-que-nao-existe"), "Loja", ctx)
        });
        view.update(&mut app, |view, ctx| {
            view.handle_action(&ApiClientAction::ToggleTree, ctx);
            assert!(view.shows_tree);
            view.handle_action(&ApiClientAction::NewRequest(String::new()), ctx);
            assert!(!view.shows_tree);
        });
    });
}

/// Everything painted at each width, except inside what scrolls or clips by itself.
fn assert_fits(app: &mut App, window_id: WindowId, view: &ViewHandle<ApiClientView>) {
    for width in [
        250., 276., 368., 439., 441., 599., 619., 621., 780., 1012., 1400.,
    ] {
        let mut presenter = Presenter::new(window_id);
        let shows_url = view.read(app, |view, _| {
            view.environments.is_none() && (width >= 620. || !view.shows_tree)
        });
        app.update(|ctx| {
            let invalidation = WindowInvalidation {
                updated: ctx.view_ids_for_window(window_id).into_iter().collect(),
                ..Default::default()
            };
            presenter.invalidate(invalidation, ctx);
            let scene = presenter.build_scene(vec2f(width, 700.), 1., None, ctx);
            let painted: Vec<RectF> = scene
                .layers()
                .filter(|layer| {
                    layer
                        .clip_bounds
                        .is_none_or(|clip| clip.width() >= width - 0.5)
                })
                .flat_map(|layer| {
                    let rects = layer.rects.iter().map(|rect| rect.bounds);
                    rects.chain(layer.icons.iter().map(|icon| icon.bounds))
                })
                .collect();
            for bounds in &painted {
                assert!(
                    bounds.max_x() <= width + 0.5,
                    "{bounds:?} passa da largura {width}"
                );
            }
            // The URL field is the only thing this tall and this wide.
            let has_room = painted
                .iter()
                .any(|bounds| (bounds.height() - 32.).abs() < 0.5 && bounds.width() >= 150.);
            assert!(has_room || !shows_url, "URL espremida na largura {width}");
        });
    }
}

#[test]
fn nothing_leaves_the_pane_at_any_width() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let project = tempfile::tempdir().unwrap();
        let (window_id, view) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            ApiClientView::new(project.path().to_owned(), "Loja com um nome comprido", ctx)
        });
        wait_until(&mut app, &view, |view| view.collection.is_some()).await;
        assert_fits(&mut app, window_id, &view);

        view.update(&mut app, |view, ctx| {
            let place = view.place().unwrap();
            view.cookies.entry(place).or_default().receive(
                "nome-comprido-de-sessao=abc; Domain=painel.exemplo.com; Path=/um/caminho; Secure",
                &"https://painel.exemplo.com/".parse().unwrap(),
                now(),
            );
            assert_eq!(view.cookie_count(), 1);
            ctx.notify();
        });
        for action in [
            ApiClientAction::SelectRequestTab(RequestTab::Auth),
            ApiClientAction::SetAuthKind(AuthKind::OAuth2),
            ApiClientAction::SelectRequestTab(RequestTab::Cookies),
            ApiClientAction::SelectRequestTab(RequestTab::Body),
            ApiClientAction::SetBodyKind(BodyKind::Graphql),
            ApiClientAction::SelectGraphqlPart(GraphqlPart::Variables),
            ApiClientAction::SelectGraphqlPart(GraphqlPart::Schema),
            ApiClientAction::SetMethod(HttpMethod::Ws),
            ApiClientAction::ToggleTree,
            ApiClientAction::OpenEnvironments,
        ] {
            view.update(&mut app, |view, ctx| view.handle_action(&action, ctx));
            assert_fits(&mut app, window_id, &view);
        }
    });
}
