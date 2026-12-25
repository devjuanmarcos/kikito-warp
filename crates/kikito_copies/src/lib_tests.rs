use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::compare::{line_counts, statuses};
use crate::git::Git;
use crate::list::{changed_paths, parse};
use crate::prepare::is_environment_file;
use crate::{
    abort_target, bring, bring_target, clean, commit_all, compare, create, discard, forget,
    inspect, is_inside, join, plan, read, restore, undo_join,
};

struct Lab {
    root: TempDir,
}

impl Lab {
    fn new() -> Self {
        let lab = Self {
            root: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(lab.project()).unwrap();
        lab.git(&["init", "--quiet", "--initial-branch=main"]);
        lab.git(&["config", "core.autocrlf", "false"]);
        lab.git(&["config", "user.name", "Pessoa"]);
        lab.git(&["config", "user.email", "pessoa@localhost"]);
        lab.write("projeto/texto.txt", "um\ndois\ntrês\n");
        lab.write("projeto/apagado.txt", "some\n");
        lab.write("projeto/.gitignore", ".env\n.local\nnode_modules/\n");
        lab.git(&["add", "--all"]);
        lab.git(&["commit", "--quiet", "-m", "base"]);
        lab
    }

    fn project(&self) -> PathBuf {
        self.root.path().join("projeto")
    }

    fn git(&self, arguments: &[&str]) {
        Git::at(&self.project()).text(arguments).unwrap();
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn copy(&self, name: &str) -> PathBuf {
        let folder = self.root.path().join(name);
        self.git(&[
            "worktree",
            "add",
            "--quiet",
            "-b",
            name,
            folder.to_str().unwrap(),
        ]);
        folder
    }

    fn refusal(&self, folder: &Path) -> String {
        let error = clean(&self.project(), folder).unwrap_err();
        assert!(folder.is_dir());
        assert!(read(&self.project()).unwrap().saved.is_empty());
        format!("{error:#}")
    }
}

#[test]
fn reads_the_list_of_git() {
    let copies = parse(
        "worktree C:/a b\0HEAD 11\0branch refs/heads/main\0\0\
         worktree C:/c\0HEAD 22\0detached\0locked agente rodando\0\0\
         worktree C:/d\0HEAD 33\0branch refs/heads/x/y\0locked\0prunable gone\0\0",
    );
    assert_eq!(copies.len(), 3);
    assert!(copies[0].main && !copies[1].main);
    assert_eq!(copies[0].folder, Path::new("C:/a b"));
    assert_eq!(copies[1].branch, None);
    assert_eq!(copies[1].locked.as_deref(), Some("agente rodando"));
    assert_eq!(copies[2].branch.as_deref(), Some("x/y"));
    assert_eq!(copies[2].locked.as_deref(), Some(""));
}

#[test]
fn a_rename_is_one_change() {
    assert_eq!(
        changed_paths(" M a.txt\0R  novo.txt\0velho.txt\0?? ação.txt\0"),
        ["a.txt", "novo.txt", "ação.txt"]
    );
}

#[test]
fn a_similar_name_is_not_inside() {
    assert!(is_inside(Path::new("/p/copia/src"), Path::new("/p/copia/")));
    assert!(is_inside(Path::new("/p/copia"), Path::new("/p/copia")));
    assert!(!is_inside(Path::new("/p/copia2"), Path::new("/p/copia")));
}

#[test]
fn tells_changes_and_commits_out_of_the_main_branch() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    lab.write("tarefa/novo.txt", "novo");
    let git = Git::at(&folder);
    git.text(&["add", "--all"]).unwrap();
    git.text(&["commit", "--quiet", "-m", "novo"]).unwrap();
    lab.write("tarefa/outro.txt", "outro");

    let overview = read(&lab.project()).unwrap();
    assert_eq!(overview.base.as_deref(), Some("main"));
    let state = overview.copies[1].state.as_ref().unwrap();
    assert_eq!((state.changed, state.ahead), (1, Some(1)));
    assert_eq!(overview.copies[0].state.as_ref().unwrap().ahead, Some(0));
}

#[test]
fn a_cleaned_copy_comes_back_as_it_was() {
    let lab = Lab::new();
    let project = lab.project();
    let folder = lab.copy("tarefa");
    let git = Git::at(&folder);
    lab.write("tarefa/texto.txt", "UM\ndois\ntrês\n");
    git.text(&["add", "texto.txt"]).unwrap();
    lab.write("tarefa/texto.txt", "UM\ndois\nTRÊS\n");
    lab.write("tarefa/pasta/ação.txt", "novo");
    fs::remove_file(folder.join("apagado.txt")).unwrap();
    let status = git.text(&["status", "--porcelain=v1", "-z"]).unwrap();
    let staged = git.text(&["diff", "--cached"]).unwrap();

    let cleaned = clean(&project, &folder).unwrap();
    assert!(cleaned.saved);
    assert_eq!(cleaned.leftover, None);
    assert!(!folder.exists());
    let overview = read(&project).unwrap();
    assert_eq!(overview.copies.len(), 1);
    assert_eq!(overview.saved[0].branch.as_deref(), Some("tarefa"));
    assert_eq!(overview.saved[0].files, 3);

    let restored = restore(&project, &overview.saved[0].id).unwrap();
    assert!(!restored.detached);
    assert_eq!(
        git.text(&["status", "--porcelain=v1", "-z"]).unwrap(),
        status
    );
    assert_eq!(git.text(&["diff", "--cached"]).unwrap(), staged);
    assert_eq!(
        fs::read_to_string(folder.join("texto.txt")).unwrap(),
        "UM\ndois\nTRÊS\n"
    );
    assert!(read(&project).unwrap().saved.is_empty());
}

#[test]
fn a_change_hidden_from_git_status_is_kept() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    Git::at(&folder)
        .text(&["update-index", "--assume-unchanged", "texto.txt"])
        .unwrap();
    lab.write("tarefa/texto.txt", "escondido");
    assert!(clean(&lab.project(), &folder).unwrap().saved);
}

#[test]
fn a_copy_with_nothing_new_keeps_only_its_branch() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    assert!(!clean(&lab.project(), &folder).unwrap().saved);
    lab.git(&["show-ref", "--verify", "refs/heads/tarefa"]);
}

#[test]
fn a_commit_out_of_any_branch_is_kept() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    let git = Git::at(&folder);
    git.text(&["checkout", "--quiet", "--detach"]).unwrap();
    git.text(&["commit", "--quiet", "--allow-empty", "-m", "solto"])
        .unwrap();
    assert!(clean(&lab.project(), &folder).unwrap().saved);
}

#[test]
fn a_branch_that_moved_on_is_left_alone() {
    let lab = Lab::new();
    let project = lab.project();
    let folder = lab.copy("tarefa");
    lab.write("tarefa/novo.txt", "novo");
    clean(&project, &folder).unwrap();
    lab.git(&["commit", "--quiet", "--allow-empty", "-m", "depois"]);
    lab.git(&["branch", "--force", "tarefa", "main"]);

    let id = read(&project).unwrap().saved[0].id.clone();
    assert!(restore(&project, &id).unwrap().detached);
    assert!(folder.join("novo.txt").exists());
}

#[cfg(windows)]
#[test]
fn the_open_project_is_recognized_through_a_link() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    let link = lab.root.path().join("atalho");
    let made = command::blocking::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&folder)
        .output()
        .unwrap();
    assert!(made.status.success());

    assert!(inspect(&lab.project(), &link).is_ok());
    let error = clean(&link, &folder).unwrap_err();
    assert!(format!("{error:#}").contains("pasta do projeto aberto"));
    assert!(folder.is_dir());
}

#[test]
fn refuses_what_it_cannot_keep() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    fs::create_dir_all(folder.join("node_modules/a/.git")).unwrap();
    fs::create_dir_all(folder.join("dentro/.git")).unwrap();
    assert!(lab.refusal(&folder).contains("outro repositório"));
    fs::remove_dir_all(folder.join("dentro")).unwrap();

    lab.git(&[
        "worktree",
        "lock",
        "--reason",
        "agente",
        folder.to_str().unwrap(),
    ]);
    assert!(lab.refusal(&folder).contains("travada: agente"));
    lab.git(&["worktree", "unlock", folder.to_str().unwrap()]);

    assert!(lab.refusal(&lab.project()).contains("principal"));
    assert!(clean(&folder, &folder).is_err());
    assert!(clean(&lab.project(), &folder).is_ok());
}

#[test]
fn warns_about_ignored_files_the_main_copy_lacks() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    lab.write("projeto/.env", "A=1");
    lab.write("tarefa/.env", "A=1");
    lab.write("tarefa/.local", "só aqui");
    lab.write("tarefa/node_modules/a/i.js", "1");
    assert_eq!(inspect(&lab.project(), &folder).unwrap().lost, [".local"]);
    lab.write("tarefa/.env", "A=2");
    assert_eq!(
        inspect(&lab.project(), &folder).unwrap().lost,
        [".env", ".local"]
    );
}

#[cfg(windows)]
#[test]
fn a_junction_does_not_lead_to_other_folders() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    lab.write("fora/importante.txt", "fica");
    let made = command::blocking::Command::new("cmd")
        .args(["/c", "mklink", "/J", r"tarefa\node_modules", "fora"])
        .current_dir(lab.root.path())
        .output()
        .unwrap();
    assert!(made.status.success());
    clean(&lab.project(), &folder).unwrap();
    assert!(!folder.exists());
    assert!(lab.root.path().join("fora/importante.txt").exists());
}

#[test]
fn a_missing_copy_leaves_the_list() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    assert!(forget(&lab.project(), &folder).is_err());
    fs::remove_dir_all(&folder).unwrap();
    assert!(read(&lab.project()).unwrap().copies[1].missing);
    forget(&lab.project(), &folder).unwrap();
    assert_eq!(read(&lab.project()).unwrap().copies.len(), 1);
}

#[test]
fn a_saved_copy_can_be_thrown_away() {
    let lab = Lab::new();
    let project = lab.project();
    let folder = lab.copy("tarefa");
    lab.write("tarefa/novo.txt", "novo");
    clean(&project, &folder).unwrap();
    let id = read(&project).unwrap().saved[0].id.clone();
    discard(&project, &id).unwrap();
    assert!(read(&project).unwrap().saved.is_empty());
    assert!(restore(&project, &id).is_err());
}

#[test]
fn a_new_copy_gets_the_files_that_git_ignores() {
    let lab = Lab::new();
    let project = lab.project();
    lab.write("projeto/.env", "A=1");
    lab.write("projeto/app/.env", "B=1");
    lab.write("projeto/.local", "outro");
    lab.write("projeto/node_modules/a/.env", "de um pacote");
    let plan = plan(&project).unwrap();
    let files: Vec<(&str, bool)> = plan
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.needed))
        .collect();
    assert_eq!(
        files,
        [(".env", true), ("app/.env", true), (".local", false)]
    );
    assert_eq!(plan.starts.len(), 1);
    assert_eq!(plan.starts[0].name, "main");

    let folder = lab.root.path().join("nova");
    create(&project, "feat/nova", &plan.starts[0], &folder).unwrap();
    let copy = read(&project).unwrap().copies.remove(1);
    assert_eq!(copy.branch.as_deref(), Some("feat/nova"));
    assert_eq!(copy.lacking, [".env", "app/.env"]);

    lab.write("nova/.env", "A=2");
    assert!(
        bring(&plan.main, &folder, &copy.lacking)
            .unwrap()
            .is_empty()
    );
    assert_eq!(fs::read_to_string(folder.join(".env")).unwrap(), "A=2");
    assert_eq!(fs::read_to_string(folder.join("app/.env")).unwrap(), "B=1");
    assert!(read(&project).unwrap().copies[1].lacking.is_empty());
    assert_eq!(
        bring(&plan.main, &folder, &["sumiu".to_owned()]).unwrap(),
        ["sumiu"]
    );
}

#[test]
fn the_project_chooses_the_files_of_a_new_copy() {
    let lab = Lab::new();
    lab.write("projeto/.gitignore", ".env\nsegredos/\nnode_modules/\n");
    lab.write(
        "projeto/.worktreeinclude",
        "segredos/*.pem\n.env\ntexto.txt\n",
    );
    lab.write("projeto/ação/.env", "A=1");
    lab.write("projeto/segredos/a.pem", "1");
    lab.write("projeto/segredos/b.txt", "2");
    let files = plan(&lab.project()).unwrap().files;
    assert!(files.iter().all(|file| file.needed));
    let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["ação/.env", "segredos/a.pem"]);
}

#[test]
fn a_new_copy_never_takes_a_name_in_use() {
    let lab = Lab::new();
    let project = lab.project();
    let start = plan(&project).unwrap().starts.remove(0);
    let folder = lab.root.path().join("nova");
    let refusal = |branch: &str, folder: &Path| {
        format!(
            "{:#}",
            create(&project, branch, &start, folder).unwrap_err()
        )
    };
    assert!(refusal("com espaço", &folder).contains("não serve"));
    assert!(refusal("--force", &folder).contains("não serve"));
    assert!(refusal("main", &folder).contains("já existe"));
    assert!(refusal("nova", &project).contains("Já existe algo"));
    assert_eq!(read(&project).unwrap().copies.len(), 1);
}

#[test]
fn only_environment_files_are_needed_by_default() {
    assert!(is_environment_file(".env"));
    assert!(is_environment_file("app/.env.local"));
    assert!(!is_environment_file("app/.environment"));
    assert!(!is_environment_file(".env/notas.txt"));
}

#[test]
fn reads_renames_and_binary_files_of_a_diff() {
    assert_eq!(
        statuses("M\0ação.txt\0R100\0velho.txt\0novo.txt\0D\0fim.txt\0"),
        [
            ('M', "ação.txt".to_owned()),
            ('R', "novo.txt".to_owned()),
            ('D', "fim.txt".to_owned())
        ]
    );
    let lines = line_counts("1\t2\tação.txt\0-\t-\tfoto.png\x000\t3\t\0velho.txt\0novo.txt\0");
    assert_eq!(lines["ação.txt"], Some((1, 2)));
    assert_eq!(lines["foto.png"], None);
    assert_eq!(lines["novo.txt"], Some((0, 3)));
}

#[test]
fn compares_what_is_committed_and_what_is_not() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    lab.write("tarefa/novo.txt", "um\ndois\n");
    commit_all(&lab.project(), &folder, "feat: novo").unwrap();
    lab.write("tarefa/texto.txt", "um\ndois\nquatro\n");
    let comparison = compare(&lab.project(), &folder).unwrap();

    assert_eq!(comparison.target.as_deref(), Some("main"));
    let files: Vec<_> = comparison
        .files
        .iter()
        .map(|file| {
            (
                file.status,
                file.path.as_str(),
                file.lines,
                file.uncommitted,
            )
        })
        .collect();
    assert_eq!(
        files,
        [
            ('A', "novo.txt", Some((2, 0)), false),
            ('M', "texto.txt", Some((1, 1)), true)
        ]
    );
    assert_eq!(comparison.commits.len(), 1);
    assert_eq!(comparison.commits[0].subject, "feat: novo");
    assert_eq!(comparison.uncommitted, 1);
    assert_eq!(comparison.conflicts, Some(Vec::new()));
    assert_eq!(comparison.unresolved, None);
    assert_eq!(compare(&lab.project(), &folder).unwrap(), comparison);
    let status = Git::at(&folder)
        .text(&["status", "--porcelain=v1"])
        .unwrap();
    assert_eq!(status, " M texto.txt\n");
    assert!(join(&lab.project(), &comparison).is_err());
}

#[test]
fn joins_a_copy_and_undoes_it() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    lab.write("tarefa/novo.txt", "novo\n");
    commit_all(&lab.project(), &folder, "feat: novo").unwrap();
    lab.write("projeto/outro.txt", "outro\n");
    lab.git(&["add", "outro.txt"]);
    lab.git(&["commit", "--quiet", "-m", "outro"]);
    lab.write("projeto/texto.txt", "sem commit\n");
    let before = Git::at(&lab.project())
        .line(&["rev-parse", "HEAD"])
        .unwrap();

    let comparison = compare(&lab.project(), &folder).unwrap();
    let joined = join(&lab.project(), &comparison).unwrap();
    let git_folder = lab.project();
    let git = Git::at(&git_folder);
    assert!(lab.project().join("novo.txt").is_file());
    assert_eq!(
        git.line(&["log", "-1", "--format=%an %s"]).unwrap(),
        "Pessoa Merge branch 'tarefa'"
    );
    undo_join(&lab.project(), &joined).unwrap();
    assert_eq!(git.line(&["rev-parse", "HEAD"]).unwrap(), before);
    assert!(!lab.project().join("novo.txt").exists());
    assert_eq!(
        fs::read_to_string(lab.project().join("texto.txt")).unwrap(),
        "sem commit\n"
    );
    assert!(undo_join(&lab.project(), &joined).is_err());
}

#[test]
fn a_join_never_writes_over_files_of_the_main_copy() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    lab.write("tarefa/.env", "da cópia\n");
    let copy = Git::as_user(&folder);
    copy.text(&["add", "--force", ".env"]).unwrap();
    copy.text(&["commit", "--quiet", "-m", "env"]).unwrap();
    lab.write("projeto/.env", "da principal\n");
    let comparison = compare(&lab.project(), &folder).unwrap();
    let error = join(&lab.project(), &comparison).unwrap_err().to_string();
    assert!(error.contains(".env"), "{error}");
    assert_eq!(
        fs::read_to_string(lab.project().join(".env")).unwrap(),
        "da principal\n"
    );
}

#[test]
fn a_conflict_is_solved_in_the_copy() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    lab.write("tarefa/texto.txt", "cópia\n");
    commit_all(&lab.project(), &folder, "cópia").unwrap();
    lab.write("projeto/texto.txt", "principal\n");
    lab.git(&["commit", "--quiet", "-a", "-m", "principal"]);

    let comparison = compare(&lab.project(), &folder).unwrap();
    assert_eq!(comparison.conflicts, Some(vec!["texto.txt".to_owned()]));
    assert!(join(&lab.project(), &comparison).is_err());
    assert_eq!(
        fs::read_to_string(lab.project().join("texto.txt")).unwrap(),
        "principal\n"
    );

    assert_eq!(
        bring_target(&lab.project(), &comparison).unwrap(),
        ["texto.txt"]
    );
    abort_target(&lab.project(), &folder).unwrap();
    assert_eq!(
        fs::read_to_string(folder.join("texto.txt")).unwrap(),
        "cópia\n"
    );
    bring_target(&lab.project(), &comparison).unwrap();
    let error = commit_all(&lab.project(), &folder, "")
        .unwrap_err()
        .to_string();
    assert!(error.contains("texto.txt"), "{error}");
    let halfway = compare(&lab.project(), &folder).unwrap();
    assert_eq!(halfway.unresolved, Some(vec!["texto.txt".to_owned()]));

    lab.write("tarefa/texto.txt", "os dois\n");
    commit_all(&lab.project(), &folder, "").unwrap();
    let solved = compare(&lab.project(), &folder).unwrap();
    assert_eq!(solved.unresolved, None);
    assert_eq!(solved.conflicts, Some(Vec::new()));
    join(&lab.project(), &solved).unwrap();
    assert_eq!(
        fs::read_to_string(lab.project().join("texto.txt")).unwrap(),
        "os dois\n"
    );
}

#[test]
fn a_comparison_that_got_old_is_not_joined() {
    let lab = Lab::new();
    let folder = lab.copy("tarefa");
    lab.write("tarefa/novo.txt", "novo\n");
    commit_all(&lab.project(), &folder, "um").unwrap();
    let comparison = compare(&lab.project(), &folder).unwrap();
    lab.write("tarefa/novo.txt", "mais\n");
    commit_all(&lab.project(), &folder, "dois").unwrap();
    assert!(join(&lab.project(), &comparison).is_err());
    assert!(!lab.project().join("novo.txt").exists());
}
