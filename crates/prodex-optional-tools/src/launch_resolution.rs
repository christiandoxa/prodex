use super::*;

/// Resolves tools for an interactive launch using version checks for optional command tools.
/// Required tools still use the full health check.
pub fn resolve_optional_tools_for_launch(
    selected: &OptionalToolSet,
    required: &OptionalToolSet,
) -> ToolActivationPlan {
    resolve_optional_tool_plan(selected, required, ToolCheck::Launch)
}

#[cfg(all(test, unix))]
mod managed_probe_tests {
    use super::*;
    use std::os::unix::{fs::PermissionsExt, fs::symlink};

    #[test]
    fn managed_path_escape_is_rejected_before_any_optional_or_required_probe() {
        let root = crate::tests::temp_dir("managed-preflight");
        let managed = root.join("managed");
        fs::create_dir_all(&managed).unwrap();
        let outside = root.join("outside");
        fs::write(
            &outside,
            "#!/bin/sh\n: > \"$0.executed\"\nprintf 'rtk 1.1.0\\n'\n",
        )
        .unwrap();
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o700)).unwrap();
        let candidate = managed.join("rtk");
        symlink(&outside, &candidate).unwrap();
        let marker = root.join("outside.executed");
        let required = resolved_managed_command(
            OptionalToolId::Rtk,
            &managed,
            candidate.clone(),
            ToolCheck::Full,
        );
        let optional =
            resolved_managed_command(OptionalToolId::Rtk, &managed, candidate, ToolCheck::Launch);
        let executed = marker.exists();
        fs::remove_dir_all(root).unwrap();
        assert!(required.unwrap_err().to_string().contains("escapes"));
        assert!(optional.unwrap_err().to_string().contains("escapes"));
        assert!(
            !executed,
            "a rejected managed path must never execute a probe"
        );
    }

    #[test]
    fn playwright_launch_checks_node_before_package_probe() {
        const CHILD: &str = "PRODEX_TEST_PLAYWRIGHT_EXPECTED";
        if let Ok(expected) = std::env::var(CHILD) {
            let selected = [OptionalToolId::PlaywrightMcp].into_iter().collect();
            let plan = resolve_optional_tools_for_launch(&selected, &OptionalToolSet::default());
            assert_eq!(plan.activations.len(), usize::from(expected == "ready"));
            if expected != "ready" {
                assert_eq!(plan.unavailable.len(), 1);
                assert!(plan.unavailable[0].detail.contains(expected.as_str()));
            }
            return;
        }
        let root = crate::tests::temp_dir("playwright-node-preflight");
        fs::create_dir_all(&root).unwrap();
        let node = root.join("node");
        let npx = root.join("npx");
        let test = format!(
            "{}::playwright_launch_checks_node_before_package_probe",
            module_path!()
        );
        let test = test.split_once("::").unwrap().1;
        let mut outcomes = Vec::new();
        for (node_version, package_version, expected, should_probe) in [
            ("v17.9.1", "0.0.83", "Node.js 18+", false),
            ("v18.0.0", "0.0.83", "ready", true),
            ("v18.0.0", "0.0.86", "Node.js 20+", true),
            ("v20.0.0", "0.0.86", "ready", true),
            (
                "v18.0.0",
                crate::PLAYWRIGHT_MCP_LATEST_STABLE_REFERENCE,
                "Node.js 20+",
                true,
            ),
            (
                "v20.0.0",
                crate::PLAYWRIGHT_MCP_LATEST_STABLE_REFERENCE,
                "ready",
                true,
            ),
        ] {
            fs::write(&node, format!("#!/bin/sh\nprintf '{node_version}\\n'\n")).unwrap();
            fs::set_permissions(&node, fs::Permissions::from_mode(0o700)).unwrap();
            fs::write(
                &npx,
                format!("#!/bin/sh\n: > \"$0.executed\"\n[ \"$*\" = \"--prefer-offline --no-install @playwright/mcp --version\" ] || exit 42\nprintf 'Version {package_version}\\n'\n"),
            )
            .unwrap();
            fs::set_permissions(&npx, fs::Permissions::from_mode(0o700)).unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--test-threads=1"])
                .env(CHILD, expected)
                .env("PATH", &root)
                .env("HOME", &root)
                .env("USERPROFILE", &root)
                .env("XDG_DATA_HOME", &root)
                .env(crate::PRODEX_OPTIMIZERS_HOME_ENV, &root)
                .output()
                .unwrap();
            let probed = root.join("npx.executed").exists();
            if probed {
                fs::remove_file(root.join("npx.executed")).unwrap();
            }
            outcomes.push((result, probed, should_probe));
        }
        fs::remove_dir_all(root).unwrap();
        for (result, probed, should_probe) in outcomes {
            assert!(
                result.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(probed, should_probe);
        }
    }
}
