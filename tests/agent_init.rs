use std::{fs, path::Path, process::Command};

const SHARED: &str = ".agents/skills/mewl";
const CLAUDE: &str = ".claude/skills/mewl";
const REFERENCE: &str = "references/workflows.md";

fn run(directory: &Path, args: &[&str]) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_mewl"))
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
    String::from_utf8(result.stdout).unwrap()
}

fn init(directory: &Path, args: &[&str]) -> String {
    run(directory, &[&["."][..], args].concat())
}

fn verify_skill(path: &Path) {
    let skill = fs::read_to_string(path.join("SKILL.md")).unwrap();
    assert!(skill.contains("](docs/authoring.md)"));
    assert!(skill.contains("](docs/project-checks.md#configure-a-starter-logger)"));
    let architecture = fs::read_to_string(path.join("references/api-led-architecture.md")).unwrap();
    assert!(architecture.contains("](../docs/apikit-errors.md)"));
    assert!(path.join("docs/authoring.md").is_file());
    assert!(path.join("docs/project-checks.md").is_file());
    assert!(path.join("docs/apikit-errors.md").is_file());
    assert!(path.join("src/templates/api/error-handler.mewl").is_file());
    assert!(path.join("src/templates/api/apikit-error.dwl").is_file());
    assert_eq!(
        fs::read_to_string(path.join(REFERENCE)).unwrap(),
        include_str!("../skills/mewl/references/workflows.md")
    );
}

#[test]
fn codex_installs_shared_skill_without_generating_mule_xml() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let output = root.join("project");
    init(
        root,
        &[
            "-n",
            "orders",
            "-o",
            "project",
            "-c",
            "-d",
            "example:connector:1.0.0",
            "--codex",
        ],
    );
    verify_skill(&output.join(SHARED));
    let app = fs::read_to_string(output.join("orders.mewl")).unwrap();
    assert!(app.contains("example:connector:1.0.0"));
    assert!(output.join(".mewl/config/common.yaml").is_file());
    assert!(!output.join(CLAUDE).exists());
    assert!(!output.join("pom.xml").exists());
    assert!(!output.join("src/main/mule").exists());
    assert!(fs::read_to_string(output.join("AGENTS.md"))
        .unwrap()
        .contains(".agents/skills/mewl/SKILL.md"));
    assert!(!output.join("Agent.md").exists());
    assert!(!output.join("bin").exists());
    let guide = output.join("AGENTS.md");
    assert!(fs::read_to_string(&guide)
        .unwrap()
        .contains(".agents/skills/mewl/SKILL.md"));
    fs::write(&guide, "Custom agent guide\n").unwrap();
    init(root, &["-o", "project", "--codex"]);
    assert_eq!(fs::read_to_string(guide).unwrap(), "Custom agent guide\n");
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
    let projects = ["-p", "api", "-p", "worker=apps/worker"];
    init(root, &projects);
    assert!(!root.join("api").join(SHARED).exists());
    assert!(!root.join("api").join(CLAUDE).exists());

    let args = [projects.as_slice(), &["--agents", "--claude", "-i"]].concat();
    let output = init(root, &args);
    assert_eq!(output.matches("Installed project dependencies").count(), 2);
    init(root, &args);

    for directory in ["api", "apps/worker"] {
        verify_skill(&root.join(directory).join(SHARED));
        verify_skill(&root.join(directory).join(CLAUDE));
        assert!(root.join(directory).join("AGENTS.md").is_file());
        assert!(!root.join(directory).join("Agent.md").exists());
    }
    assert!(!root.join(SHARED).exists());
    assert!(run(root, &["i", "api/api.mewl"]).contains("Installed project dependencies"));
}
