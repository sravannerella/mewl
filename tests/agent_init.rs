use std::{fs, path::Path, process::Command};

const SHARED: &str = ".agents/skills/mewl";
const CLAUDE: &str = ".claude/skills/mewl";
const REFERENCE: &str = "references/workflows.md";

fn init(directory: &Path, args: &[&str]) {
    let result = Command::new(env!("CARGO_BIN_EXE_mewl"))
        .arg(".")
        .args(args)
        .current_dir(directory)
        .env("MEWL_HOME", directory.join("cache"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn verify_skill(path: &Path) {
    for (file, expected) in [
        ("SKILL.md", include_str!("../skills/mewl/SKILL.md")),
        (
            REFERENCE,
            include_str!("../skills/mewl/references/workflows.md"),
        ),
    ] {
        assert_eq!(fs::read_to_string(path.join(file)).unwrap(), expected);
    }
}

#[test]
fn codex_installs_shared_skill_without_generating_mule_xml() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    init(root, &["--name", "orders", "--codex"]);
    verify_skill(&root.join(SHARED));
    assert!(root.join("orders.mewl").is_file());
    assert!(!root.join(CLAUDE).exists());
    assert!(!root.join("pom.xml").exists());
    assert!(!root.join("src/main/mule").exists());
    assert!(fs::read_to_string(root.join("AGENTS.md"))
        .unwrap()
        .contains(".agents/skills/mewl/SKILL.md"));
}

#[test]
fn claude_setup_preserves_existing_authored_files() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let app = root.join("orders.mewl");
    let guide = root.join("AGENTS.md");
    let skill = root.join(CLAUDE).join("SKILL.md");
    fs::create_dir_all(skill.parent().unwrap()).unwrap();
    fs::write(&app, "name: orders\n").unwrap();
    fs::write(&guide, "Project guidance\n").unwrap();
    fs::write(&skill, "Customized skill\n").unwrap();

    init(root, &["--claude"]);
    init(root, &["--claude"]);

    assert_eq!(fs::read_to_string(app).unwrap(), "name: orders\n");
    assert_eq!(fs::read_to_string(guide).unwrap(), "Project guidance\n");
    assert_eq!(fs::read_to_string(skill).unwrap(), "Customized skill\n");
    assert!(root.join(CLAUDE).join(REFERENCE).is_file());
    assert!(!root.join(SHARED).exists());
}

#[test]
fn shared_alias_and_claude_install_for_each_batch_project() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let projects = ["--project", "api", "--project", "worker=apps/worker"];
    init(root, &projects);
    assert!(!root.join("api").join(SHARED).exists());
    assert!(!root.join("api").join(CLAUDE).exists());

    let args = [projects.as_slice(), &["--agents", "--claude"]].concat();
    init(root, &args);
    init(root, &args);

    for directory in ["api", "apps/worker"] {
        verify_skill(&root.join(directory).join(SHARED));
        verify_skill(&root.join(directory).join(CLAUDE));
    }
    assert!(!root.join(SHARED).exists());
}
