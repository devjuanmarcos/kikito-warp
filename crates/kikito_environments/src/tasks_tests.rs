use super::*;

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = folder.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    folder
}

fn commands(file: &TaskFile) -> Vec<&str> {
    file.tasks
        .iter()
        .map(|task| task.command.as_str())
        .collect()
}

fn only_file(project: &tempfile::TempDir) -> TaskFile {
    let mut files = find_tasks(project.path());
    assert_eq!(files.len(), 1, "{files:?}");
    files.remove(0)
}

#[test]
fn node_scripts_use_the_package_manager_and_skip_hooks() {
    let project = project(&[
        (
            "web/package.json",
            r#"{"scripts":{"test":"vitest run","pretest":"x","prepare":"husky","lint":"eslint .",
            "build":"vite build","a b":"x","-x":"y","x;y":"z"}}"#,
        ),
        ("pnpm-lock.yaml", ""),
    ]);
    let file = only_file(&project);
    assert_eq!(file.path, "web/package.json");
    let mut found = commands(&file);
    found.sort();
    assert_eq!(found, ["pnpm run build", "pnpm run lint", "pnpm run test"]);
    let test = file.tasks.iter().find(|task| task.name == "test").unwrap();
    assert_eq!(test.kind, TaskKind::Test);
    assert_eq!(test.definition, "vitest run");
}

#[test]
fn cargo_members_do_not_repeat_the_workspace() {
    let project = project(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/a\"]\n"),
        ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
    ]);
    let file = only_file(&project);
    assert_eq!(file.path, "Cargo.toml");
    assert_eq!(
        commands(&file),
        [
            "cargo test",
            "cargo clippy --all-targets",
            "cargo fmt --check",
            "cargo build"
        ]
    );
}

#[test]
fn make_keeps_only_targets_a_person_asks_for() {
    let targets = make_targets(
        "CC := gcc\nNAME = a:b\nX ::= y\n.PHONY: test site.zip\n\
         test: build ## roda\n\t@go test ./...\n\n\tgo vet\n\
         build: CC = clang\nbuild:\n\tgo build\n\
         main.o: main.c\n\tcc\n%.o: %.c\n\tcc\n$(OUT): x\n\ty\n\
         site.zip:\n\tzip\nall: test \\\n  build\n\
         define BODY\nfake: x\nendef\nquick: ; echo oi\n",
    );
    let expected = [
        ("test", "@go test ./...\ngo vet"),
        ("build", "go build"),
        ("site.zip", "zip"),
        ("all", "test    build"),
        ("quick", "echo oi"),
    ];
    let found: Vec<(&str, &str)> = targets
        .iter()
        .map(|(name, definition)| (name.as_str(), definition.as_str()))
        .collect();
    assert_eq!(found, expected);
}

#[test]
fn just_skips_private_recipes_and_required_arguments() {
    let recipes = just_recipes(
        "set shell := [\"bash\", \"-c\"]\nversion := \"1:2\"\nalias t := test\n\
         # testes\ntest: build\n    cargo test\n\
         @serve port=\"80:80\" *args:\n    run\nrelease version:\n    x\n\
         _helper:\n    x\n[private]\nhidden:\n    x\nbuild:\n    cargo build\n",
    );
    let names: Vec<&str> = recipes.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["test", "serve", "build"]);
    assert_eq!(recipes[0].1, "build\ncargo test");
}

#[test]
fn taskfile_skips_what_needs_values() {
    let project = project(&[(
        "Taskfile.yml",
        "version: '3'\ntasks:\n  lint: golangci-lint run\n  build:\n    cmds:\n      - go build\n      \
         - task: lint\n  hidden:\n    internal: true\n    cmds: [x]\n  deploy:\n    requires:\n      \
         vars: [ENV]\n    cmds: [y]\n  'start:*':\n    cmds: [z]\n",
    )]);
    let file = only_file(&project);
    assert_eq!(commands(&file), ["task lint", "task build"]);
    assert_eq!(file.tasks[1].definition, "go build\ntask lint");
}

#[test]
fn composer_skips_events() {
    let project = project(&[(
        "composer.json",
        r#"{"scripts":{"post-install-cmd":"x","test":["@php artisan config:clear","phpunit"]}}"#,
    )]);
    let file = only_file(&project);
    assert_eq!(commands(&file), ["composer run-script --timeout=0 test"]);
    assert_eq!(
        file.tasks[0].definition,
        "@php artisan config:clear\nphpunit"
    );
}

#[test]
fn python_uses_the_project_environment() {
    let project = project(&[
        (
            "pyproject.toml",
            "[build-system]\nrequires = []\n[tool.poe.tasks]\ncheck = \"ruff check .\"\n\
             all = [\"check\", \"test\"]\n_hidden = \"x\"\n[tool.pytest.ini_options]\n\
             testpaths = [\"tests\"]\n",
        ),
        ("uv.lock", ""),
    ]);
    let file = only_file(&project);
    let mut found = commands(&file);
    found.sort();
    assert_eq!(
        found,
        [
            "uv build",
            "uv run poe all",
            "uv run poe check",
            "uv run pytest"
        ]
    );
}

#[test]
fn a_broken_file_does_not_hide_the_others() {
    let project = project(&[
        ("package.json", "{"),
        ("Makefile", "test:\n\tgo test\n"),
        ("node_modules/x/package.json", r#"{"scripts":{"test":"x"}}"#),
    ]);
    let files = find_tasks(project.path());
    assert_eq!(files.len(), 2);
    assert!(files[0].problem.is_some() && files[0].tasks.is_empty());
    assert_eq!(commands(&files[1]), ["make test"]);
}

#[test]
fn included_files_change_the_fingerprint() {
    let project = project(&[
        ("Makefile", "include scripts/base.mk\ntest: prepare\n"),
        ("scripts/base.mk", "prepare:\n\techo 1\n"),
    ]);
    let before = only_file(&project);
    assert_eq!(
        reread_tasks(project.path(), &before).as_ref(),
        Some(&before)
    );
    fs::write(
        project.path().join("scripts/base.mk"),
        "prepare:\n\techo 2\n",
    )
    .unwrap();
    let after = reread_tasks(project.path(), &before).unwrap();
    assert_ne!(before.fingerprint, after.fingerprint);
}

#[test]
fn kinds_come_from_the_first_known_word() {
    for (name, kind) in [
        ("test:unit", TaskKind::Test),
        ("type-check", TaskKind::Lint),
        ("lint:fix", TaskKind::Lint),
        ("build-storybook", TaskKind::Build),
        ("latest", TaskKind::Other),
        ("dev", TaskKind::Other),
    ] {
        assert_eq!(kind_of(name), kind, "{name}");
    }
}
