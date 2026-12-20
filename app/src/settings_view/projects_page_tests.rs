use super::*;

fn project_path(name: &str) -> String {
    if cfg!(windows) {
        format!("C:\\projetos\\{name}")
    } else {
        format!("/projetos/{name}")
    }
}

#[test]
fn organization_entries_follow_the_model_order_and_group_projects() {
    let mut model = WorkspaceModel::new();
    let acme = model.add_organization("acme").unwrap();
    let pessoal = model.add_organization("Pessoal").unwrap();
    let site = model
        .add_project(acme, "site", project_path("site"))
        .unwrap();
    let api = model.add_project(acme, "api", project_path("api")).unwrap();
    model
        .set_organization_visuals(acme, "green".to_owned(), None)
        .unwrap();
    model.set_project_path_status(site, ProjectPathStatus::Available);
    model.set_project_path_status(api, ProjectPathStatus::Missing);

    let entries = organization_entries(&model);

    assert_eq!(
        entries,
        vec![
            OrganizationEntry {
                id: acme,
                name: "acme".to_owned(),
                initial: "A".to_owned(),
                accent: AccentSlot::Green,
                projects: vec![
                    ProjectEntry {
                        id: site,
                        name: "site".to_owned(),
                        path: project_path("site"),
                        status: ProjectPathStatus::Available,
                    },
                    ProjectEntry {
                        id: api,
                        name: "api".to_owned(),
                        path: project_path("api"),
                        status: ProjectPathStatus::Missing,
                    },
                ],
            },
            OrganizationEntry {
                id: pessoal,
                name: "Pessoal".to_owned(),
                initial: "P".to_owned(),
                accent: AccentSlot::Blue,
                projects: Vec::new(),
            },
        ]
    );
}

#[test]
fn organization_entries_reflect_reordering_and_removal() {
    let mut model = WorkspaceModel::new();
    let first = model.add_organization("Primeira").unwrap();
    let second = model.add_organization("Segunda").unwrap();
    let removed = model
        .add_project(first, "antigo", project_path("antigo"))
        .unwrap();
    model.move_organization(second, 0).unwrap();
    model.remove_project(removed).unwrap();

    let entries = organization_entries(&model);

    assert_eq!(
        entries.iter().map(|entry| entry.id).collect::<Vec<_>>(),
        vec![second, first]
    );
    assert!(entries.iter().all(|entry| entry.projects.is_empty()));
}

#[test]
fn organization_entries_are_empty_without_organizations() {
    assert!(organization_entries(&WorkspaceModel::new()).is_empty());
}

#[test]
fn new_projects_start_as_checking() {
    let mut model = WorkspaceModel::new();
    let organization = model.add_organization("Kikito").unwrap();
    model
        .add_project(organization, "terminal", project_path("terminal"))
        .unwrap();

    let entries = organization_entries(&model);

    assert_eq!(entries[0].projects[0].status, ProjectPathStatus::Checking);
}

#[test]
fn organization_initial_uppercases_the_first_letter() {
    assert_eq!(organization_initial("acme"), "A");
    assert_eq!(organization_initial("  ótica"), "Ó");
    assert_eq!(organization_initial("ßeta"), "SS");
    assert_eq!(organization_initial(""), "?");
    assert_eq!(organization_initial("   "), "?");
}

#[test]
fn project_count_label_pluralizes() {
    assert_eq!(project_count_label(0), "Nenhum projeto");
    assert_eq!(project_count_label(1), "1 projeto");
    assert_eq!(project_count_label(2), "2 projetos");
    assert_eq!(project_count_label(12), "12 projetos");
}

#[test]
fn accent_slot_maps_dialog_colors_and_falls_back_to_blue() {
    assert_eq!(AccentSlot::from_name("blue"), AccentSlot::Blue);
    assert_eq!(AccentSlot::from_name("green"), AccentSlot::Green);
    assert_eq!(AccentSlot::from_name("magenta"), AccentSlot::Magenta);
    assert_eq!(AccentSlot::from_name("yellow"), AccentSlot::Yellow);
    assert_eq!(AccentSlot::from_name("cyan"), AccentSlot::Cyan);
    assert_eq!(AccentSlot::from_name("red"), AccentSlot::Red);
    assert_eq!(AccentSlot::from_name(""), AccentSlot::Blue);
    assert_eq!(AccentSlot::from_name("Green"), AccentSlot::Blue);
}

#[test]
fn only_available_folders_get_a_status_free_row_and_can_be_opened() {
    assert_eq!(path_status_tag(ProjectPathStatus::Available), None);
    assert!(can_open_folder(ProjectPathStatus::Available));

    for status in [
        ProjectPathStatus::Missing,
        ProjectPathStatus::NotDirectory,
        ProjectPathStatus::Inaccessible,
    ] {
        assert_eq!(
            path_status_tag(status).map(|(_, tone)| tone),
            Some(TagTone::Warn)
        );
        assert!(!can_open_folder(status));
    }

    assert_eq!(
        path_status_tag(ProjectPathStatus::Checking).map(|(_, tone)| tone),
        Some(TagTone::Neutral)
    );
    assert!(!can_open_folder(ProjectPathStatus::Checking));
    assert_eq!(
        path_status_tag(ProjectPathStatus::Missing).map(|(label, _)| label),
        Some("Pasta não encontrada")
    );
}
