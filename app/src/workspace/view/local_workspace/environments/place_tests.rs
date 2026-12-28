use kikito_environments::project_file;

use super::*;

const PROJECT: ProjectId = 7;

fn link(worktree: &Path, git_dir: &Path) {
    fs::create_dir_all(worktree).unwrap();
    fs::write(
        worktree.join(".git"),
        format!("gitdir: {}\n", git_dir.display()),
    )
    .unwrap();
}

fn save_in(folder: &Path) {
    let file = project_file(folder);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, "ambientes: []\n").unwrap();
}

#[test]
fn a_worktree_with_environments_is_a_place_of_its_own() {
    let root = tempfile::tempdir().unwrap();
    let worktree = root.path().join("copias").join("tarefa");
    let inside = worktree.join("src");
    fs::create_dir_all(&inside).unwrap();
    save_in(root.path());
    save_in(&worktree);

    let mut folders = InnerFolders::default();
    let place = folders.place_of(PROJECT, root.path(), &worktree);
    assert_ne!(place, Place::from(PROJECT));
    assert_eq!(place.project, PROJECT);
    assert_eq!(folders.folder(place), Some(worktree.as_path()));
    assert_eq!(folders.place_of(PROJECT, root.path(), &inside), place);
    assert_eq!(folders.places_in(PROJECT).collect::<Vec<_>>(), [place]);
    assert_eq!(folders.places_in(PROJECT + 1).count(), 0);
}

#[test]
fn a_folder_without_environments_uses_the_ones_of_the_project() {
    let root = tempfile::tempdir().unwrap();
    let inside = root.path().join("api");
    fs::create_dir_all(&inside).unwrap();

    let mut folders = InnerFolders::default();
    let place = folders.place_of(PROJECT, root.path(), &inside);
    assert_eq!(place, Place::from(PROJECT));
    save_in(root.path());
    let place = folders.place_of(PROJECT, root.path(), &inside);
    assert_eq!(place, Place::from(PROJECT));
    assert_eq!(folders.folder(place), None);
}

#[test]
fn environments_around_the_project_are_not_of_the_project() {
    let around = tempfile::tempdir().unwrap();
    let root = around.path().join("projeto");
    fs::create_dir_all(&root).unwrap();
    save_in(around.path());

    let mut folders = InnerFolders::default();
    assert_eq!(
        folders.place_of(PROJECT, &root, &root),
        Place::from(PROJECT)
    );
}

#[test]
fn places_have_different_names() {
    let root = tempfile::tempdir().unwrap();
    let copies = ["um", "dois"].map(|name| root.path().join(name));
    let mut folders = InnerFolders::default();
    let mut names = vec![Place::from(PROJECT).to_string()];
    for copy in &copies {
        save_in(copy);
        names.push(folders.place_of(PROJECT, root.path(), copy).to_string());
    }
    assert_eq!(names, ["7", "7/0", "7/1"]);
}

#[test]
fn a_worktree_outside_the_project_belongs_to_it() {
    let around = tempfile::tempdir().unwrap();
    let root = around.path().join("projeto");
    let worktree = around.path().join("copias").join("tarefa");
    let inside = worktree.join("src");
    link(&worktree, &root.join(".git/worktrees/tarefa"));
    fs::create_dir_all(&inside).unwrap();
    save_in(&root);
    assert_eq!(linked_worktree(&inside).unwrap().main, root);

    let mut folders = InnerFolders::default();
    let place = folders.place_of(PROJECT, &root, &inside);
    assert_eq!(place, Place::from(PROJECT));
    save_in(&worktree);
    let place = folders.place_of(PROJECT, &root, &inside);
    assert_eq!(folders.folder(place), Some(worktree.as_path()));
}

#[test]
fn a_project_that_is_a_worktree_keeps_its_own_environments() {
    let around = tempfile::tempdir().unwrap();
    let worktree = around.path().join("tarefa");
    link(
        &worktree,
        &around.path().join("projeto/.git/worktrees/tarefa"),
    );
    save_in(&worktree);

    let mut folders = InnerFolders::default();
    let place = folders.place_of(PROJECT, &worktree, &worktree);
    assert_eq!(place, Place::from(PROJECT));
}

#[test]
fn repositories_and_submodules_are_not_linked_worktrees() {
    let around = tempfile::tempdir().unwrap();
    let repository = around.path().join("projeto");
    let submodule = repository.join("biblioteca");
    fs::create_dir_all(repository.join(".git")).unwrap();
    link(&submodule, Path::new("../.git/modules/biblioteca"));
    assert_eq!(linked_worktree(&repository), None);
    assert_eq!(linked_worktree(&submodule), None);
}
