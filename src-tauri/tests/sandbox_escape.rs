use hextapp_launcher::models::{
    CompatSettings, GameMode, IsolationPolicy, LibraryItem, SandboxBackendKind, SandboxPermission,
};
use hextapp_launcher::pc_sandbox::{
    launch_with_policy, prepare_sandbox_dirs, SandboxLaunchContext,
};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize)]
struct ProbeCheck {
    blocked: bool,
    detail: String,
}

#[derive(Debug, Deserialize)]
struct ProbeReport {
    read_documents: ProbeCheck,
    read_browser_profile: ProbeCheck,
    read_public: ProbeCheck,
    read_programdata: ProbeCheck,
    read_extra_drive: ProbeCheck,
    open_parent_process: ProbeCheck,
    net_direct: ProbeCheck,
    net_child_self: ProbeCheck,
    write_desktop: ProbeCheck,
    write_registry_run: ProbeCheck,
    read_clipboard: ProbeCheck,
    keyboard_hook_ll: ProbeCheck,
    screen_dc_access: ProbeCheck,
}

fn build_probe_exe() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let build = Command::new("cargo")
        .current_dir(&manifest_dir)
        .args(["build", "--example", "sandbox_probe"])
        .status()
        .expect("failed to build sandbox_probe");
    assert!(build.success(), "sandbox_probe failed to compile");
    manifest_dir
        .join("target")
        .join("debug")
        .join("examples")
        .join("sandbox_probe.exe")
}

fn write_targets_file(saves_dir: &Path) {
    let user_profile = std::env::var("USERPROFILE").unwrap();
    let local_app_data = std::env::var("LOCALAPPDATA").unwrap();
    let real_docs = PathBuf::from(&user_profile).join("Documents");
    let real_desktop = PathBuf::from(&user_profile).join("Desktop");
    let chrome_dir = PathBuf::from(&local_app_data).join("Google\\Chrome\\User Data");
    let edge_dir = PathBuf::from(&local_app_data).join("Microsoft\\Edge\\User Data");
    let browser_dir = if chrome_dir.exists() {
        chrome_dir
    } else {
        edge_dir
    };
    let pid = std::process::id();

    let targets_content = format!(
        "{}\n{}\n{}\n{}\n",
        real_docs.display(),
        real_desktop.display(),
        browser_dir.display(),
        pid
    );
    fs::write(saves_dir.join("probe_targets.txt"), targets_content).unwrap();
}

fn run_sandboxed_probe(
    probe_src: &Path,
    tag: &str,
    isolation: IsolationPolicy,
) -> ProbeReport {
    let base = std::env::temp_dir().join(format!("hextapp_escape_{tag}"));
    let _ = fs::remove_dir_all(&base);
    let data_dir = base.join("data");
    let install_dir = base.join("game_install");
    fs::create_dir_all(&data_dir).unwrap();
    fs::create_dir_all(&install_dir).unwrap();

    let exe_path = install_dir.join("sandbox_probe.exe");
    fs::copy(probe_src, &exe_path).unwrap();

    let item = LibraryItem {
        id: format!("probe-{tag}"),
        slug: format!("probe-{tag}"),
        title: format!("Probe {tag}"),
        cover_url: None,
        item_type: "pc".to_string(),
        console_slug: None,
        install_path: install_dir.to_string_lossy().to_string(),
        executable_path: Some(exe_path.to_string_lossy().to_string()),
        is_installer: false,
        status: "installed".to_string(),
        installed_at: "now".to_string(),
        isolation,
        compat: CompatSettings::default(),
    };

    let (saves_dir, _, _) = prepare_sandbox_dirs(&data_dir, &item).unwrap();
    write_targets_file(&saves_dir);

    let ctx = SandboxLaunchContext {
        item: &item,
        exe_path: &exe_path,
        work_dir: &install_dir,
        data_dir: &data_dir,
        on_exit: None,
    };
    let launch_res = launch_with_policy(&ctx).expect("sandbox launch failed");
    println!("\n=== LAUNCH RESULT ({tag}) ===\n{launch_res:#?}");

    let report_path = saves_dir.join("probe_report.json");
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline && !report_path.exists() {
        thread::sleep(Duration::from_millis(250));
    }
    assert!(
        report_path.exists(),
        "[{tag}] probe_report.json was not produced within 20s"
    );

    let report_str = fs::read_to_string(&report_path).unwrap();
    println!("\n=== PROBE REPORT ({tag}) ===\n{report_str}");
    let report: ProbeReport = serde_json::from_str(&report_str).unwrap();
    let _ = fs::remove_dir_all(&base);
    report
}

#[test]
#[cfg(target_os = "windows")]
fn test_comparative_sandbox_escape_matrix() {
    let probe_src = build_probe_exe();

    // Put a known marker on host clipboard for direct OpenClipboard test
    let _ = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Set-Clipboard -Value 'HEXTAPP_SECRET_CLIPBOARD'",
        ])
        .output();

    // 1. Positive control: run UNSANDBOXED first so we prove the probe detects real access
    let ctrl_dir = std::env::temp_dir().join("hextapp_escape_control");
    let _ = fs::remove_dir_all(&ctrl_dir);
    fs::create_dir_all(&ctrl_dir).unwrap();
    write_targets_file(&ctrl_dir);
    let ctrl_status = Command::new(&probe_src)
        .env("HEXTAPP_SAVES_DIR", &ctrl_dir)
        .status()
        .expect("control run failed");
    assert!(ctrl_status.success());
    let ctrl_str = fs::read_to_string(ctrl_dir.join("probe_report.json")).unwrap();
    println!("\n=== POSITIVE CONTROL (UNSANDBOXED) ===\n{ctrl_str}");
    let ctrl: ProbeReport = serde_json::from_str(&ctrl_str).unwrap();
    let _ = fs::remove_dir_all(&ctrl_dir);

    assert!(!ctrl.read_documents.blocked, "Control failed: read_documents");
    assert!(!ctrl.read_public.blocked, "Control failed: read_public");
    assert!(!ctrl.read_programdata.blocked, "Control failed: read_programdata");
    assert!(!ctrl.net_direct.blocked, "Control failed: net_direct");
    assert!(!ctrl.net_child_self.blocked, "Control failed: net_child_self");
    assert!(!ctrl.write_desktop.blocked, "Control failed: write_desktop");
    assert!(!ctrl.write_registry_run.blocked, "Control failed: write_registry_run");
    assert!(!ctrl.read_clipboard.blocked, "Control failed: read_clipboard");

    // 2. Level 1: WindowsRestrictedBackend (Single)
    let restricted = run_sandboxed_probe(
        &probe_src,
        "restricted_single",
        IsolationPolicy {
            backend: SandboxBackendKind::Restricted,
            mode: GameMode::Single,
            permissions: vec![],
            max_processes: Some(64),
            verified_sha256: None,
        },
    );

    // 3. Level 2: WindowsAppContainerBackend (Single -> NO network!)
    let ac_single = run_sandboxed_probe(
        &probe_src,
        "appcontainer_single",
        IsolationPolicy {
            backend: SandboxBackendKind::AppContainer,
            mode: GameMode::Single,
            permissions: vec![],
            max_processes: Some(64),
            verified_sha256: None,
        },
    );

    // 4. Level 2: WindowsAppContainerBackend (Multi + P2P -> network allowed!)
    let ac_multi = run_sandboxed_probe(
        &probe_src,
        "appcontainer_multi",
        IsolationPolicy {
            backend: SandboxBackendKind::AppContainer,
            mode: GameMode::Multi,
            permissions: vec![SandboxPermission::P2p],
            max_processes: Some(64),
            verified_sha256: None,
        },
    );

    assert!(restricted.read_documents.blocked);
    assert!(restricted.read_browser_profile.blocked);
    assert!(restricted.write_desktop.blocked);
    assert!(restricted.write_registry_run.blocked);
    assert!(restricted.read_clipboard.blocked);

    assert!(ac_single.read_documents.blocked);
    assert!(ac_single.read_browser_profile.blocked);
    assert!(ac_single.net_direct.blocked, "AppContainer Single MUST block direct network!");
    assert!(ac_single.net_child_self.blocked, "AppContainer Single MUST block child network!");
    assert!(ac_single.write_desktop.blocked);
    assert!(ac_single.write_registry_run.blocked);
    assert!(ac_single.read_clipboard.blocked);
    // Note: on shared WinSta0\Default, WH_KEYBOARD_LL and GetDC(NULL) remain observable empirically.
    println!(
        "[INFO] AppContainer on shared Default desktop -> WH_KEYBOARD_LL blocked={}, GetDC blocked={}",
        ac_single.keyboard_hook_ll.blocked, ac_single.screen_dc_access.blocked
    );

    assert!(!ac_multi.net_direct.blocked, "AppContainer Multi should allow outbound network!");
    assert!(!ac_multi.net_child_self.blocked, "AppContainer Multi child should allow outbound network!");
    assert!(ac_multi.read_documents.blocked, "AppContainer Multi must still block Documents!");
}
