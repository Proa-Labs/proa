// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

mod support;

use std::{env, fs, path::Path, process::Command};

#[test]
fn run_scripts_chain_commands_and_use_the_cli_that_launched_them() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
    let config = r#"use proa::config::{Config, Result, ScriptsConfig};
pub async fn config() -> Result<Config> {
    Ok(Config {
        scripts: ScriptsConfig {
            dev: DEV_SCRIPT,
            build: "echo configured-build",
            named: proa::config::commands! {
                "report": proa::config::ScriptConfig {
                    command: vec!["proa", "--version"],
                    ..Default::default()
                },
                "report:ci": DEV_SCRIPT,
            },
            ..Default::default()
        },
        ..Config::default()
    })
}
"#;
    let script = if cfg!(windows) {
        "proa --version && echo shell-arguments !content!"
    } else {
        "proa --version && echo shell-arguments; # trailing comment"
    };
    fs::write(
        root.join("proa.config.rs"),
        config.replace("DEV_SCRIPT", &format!("{script:?}")),
    )
    .unwrap();
    if cfg!(windows) {
        fs::write(root.join("proa.cmd"), "@echo wrong-cli & exit /b 99\n").unwrap();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let wrong_cli = root.join("proa");
        fs::write(&wrong_cli, "#!/bin/sh\necho wrong-cli\nexit 99\n").unwrap();
        fs::set_permissions(wrong_cli, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut paths = vec![root.to_path_buf()];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let path = env::join_paths(paths).unwrap();
    let cli = |args: &[&str]| {
        support::cli(env!("CARGO_BIN_EXE_proa"))
            .current_dir(root)
            .env("PATH", &path)
            .args(args)
            .output()
            .unwrap()
    };
    for args in [
        &["run", "dev", "--port", "A & B"][..],
        &["report:ci", "--port", "A & B"],
        &["run", "report:ci", "--", "--port", "A & B"],
    ] {
        let output = cli(args);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains(env!("CARGO_PKG_VERSION")), "{stdout}");
        assert!(
            stdout.contains("shell-arguments") && stdout.contains("A & B"),
            "{stdout}"
        );
        if cfg!(windows) {
            assert!(stdout.contains("!content!"), "{stdout}");
        }
        assert!(!stdout.contains("wrong-cli"), "{stdout}");
    }

    let forwarded = cli(&["run", "dev", "--", "cargo", "run", "--bin", "app"]);
    assert!(
        forwarded.status.success(),
        "{}",
        String::from_utf8_lossy(&forwarded.stderr)
    );
    let forwarded_stdout = String::from_utf8_lossy(&forwarded.stdout);
    assert!(
        forwarded_stdout.contains("--")
            && forwarded_stdout.contains("cargo")
            && forwarded_stdout.contains("--bin"),
        "{forwarded_stdout}"
    );

    let output = cli(&["run", "dev"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains(env!("CARGO_PKG_VERSION")));

    let output = cli(&["run", "build"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("configured-build"));
    let output = cli(&[
        "build",
        "--root",
        ".",
        "--no-assets",
        "--no-check",
        "--offline",
    ]);
    assert!(
        !output.status.success(),
        "the empty workspace has no target"
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("configured-build"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("use `proa run build`"), "{stderr}");

    let output = cli(&["run", "report"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains(env!("CARGO_PKG_VERSION")));
    let output = cli(&["run", "--list"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let listing = String::from_utf8_lossy(&output.stdout);
    assert!(listing.lines().any(|line| line.starts_with("report ")));
    assert!(listing
        .lines()
        .any(|line| line.starts_with("report:ci ") && line.contains(script)));
}

#[cfg(unix)]
#[test]
fn terminating_a_supervised_script_stops_the_shells_children() {
    use std::{
        io::Write,
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
    fs::write(
        root.join("proa.config.rs"),
        r#"use proa::config::{Config, Result, ScriptsConfig};
pub async fn config() -> Result<Config> {
    Ok(Config {
        scripts: ScriptsConfig { dev: "sh watcher.sh && echo finished", ..Default::default() },
        ..Default::default()
    })
}
"#,
    )
    .unwrap();
    fs::write(
        root.join("watcher.sh"),
        "trap 'touch stopped; exit' TERM\n\
         if [ -t 0 ]; then\n\
           IFS= read -r input && [ \"$input\" = start ] || exit 1\n\
         fi\n\
         printf '%s' \"$$\" > ready\n\
         while :; do sleep 1; done\n",
    )
    .unwrap();
    let ready = root.join("ready");
    let stopped = root.join("stopped");
    for interactive in [false, true] {
        let mut command = support::cli(env!("CARGO_BIN_EXE_proa"));
        command.current_dir(root).args(["run", "dev"]);
        let mut terminal = if interactive {
            Some(attach_test_terminal(&mut command))
        } else {
            command.stdin(Stdio::null());
            None
        };
        let mut cli = command.spawn().unwrap();
        drop(command);
        if let Some(terminal) = &mut terminal {
            terminal.write_all(b"start\n").unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(60);
        let watcher = loop {
            if let Some(pid) = fs::read_to_string(&ready)
                .ok()
                .and_then(|pid| pid.parse::<i32>().ok())
            {
                break pid;
            }
            if cli.try_wait().unwrap().is_some() || Instant::now() >= deadline {
                drop(terminal.take());
                let _ = cli.kill();
                let _ = cli.wait();
                panic!("script failed to start (terminal: {interactive})");
            }
            thread::sleep(Duration::from_millis(25));
        };

        assert_eq!(unsafe { libc::kill(cli.id() as i32, libc::SIGTERM) }, 0);
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = cli.try_wait().unwrap().filter(|_| stopped.exists()) {
                break status;
            }
            if Instant::now() >= deadline {
                drop(terminal.take());
                unsafe { libc::kill(watcher, libc::SIGKILL) };
                let _ = cli.kill();
                let _ = cli.wait();
                panic!("script failed to stop (terminal: {interactive})");
            }
            thread::sleep(Duration::from_millis(25));
        };
        assert_eq!(status.code(), Some(128 + libc::SIGTERM));
        fs::remove_file(&ready).unwrap();
        fs::remove_file(&stopped).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn interrupting_a_shell_test_hook_stops_the_watcher() {
    use std::{
        io::Write,
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
    fs::write(
        root.join("proa.config.rs"),
        r#"use proa::config::{commands, Config, Result, ScriptHooks, ScriptsConfig};
pub async fn config() -> Result<Config> {
    Ok(Config {
        scripts: ScriptsConfig {
            before: ScriptHooks { test: vec!["prepare"], ..Default::default() },
            named: commands! {
                "prepare": "if [ -t 0 ]; then read start; fi; echo hook-ready; exec sleep 20",
            },
            ..Default::default()
        },
        ..Default::default()
    })
}
"#,
    )
    .unwrap();

    for interactive in [false, true] {
        let log = root.join("watch.log");
        let output = fs::File::create(&log).unwrap();
        let mut command = support::cli(env!("CARGO_BIN_EXE_proa"));
        command
            .current_dir(root)
            .args([
                "test",
                "--root",
                ".",
                "--bin",
                "demo",
                "--offline",
                "--watch",
            ])
            .stdin(Stdio::null())
            .stdout(output.try_clone().unwrap())
            .stderr(output);
        let mut terminal = interactive.then(|| attach_test_terminal(&mut command));
        let mut cli = command.spawn().unwrap();
        drop(command);
        if let Some(tty) = &mut terminal {
            // Wait for the shell to own the terminal before sending Ctrl-C.
            tty.write_all(b"start\n").unwrap();
        }
        let mut deadline = Instant::now() + Duration::from_secs(60);
        let mut interrupted = false;
        loop {
            let status = cli.try_wait().unwrap();
            let text = fs::read_to_string(&log).unwrap();
            if let Some(status) = status {
                assert!(interrupted && status.success(), "{status}: {text}");
                assert!(!text.contains("test run failed"), "{text}");
                break;
            }
            if !interrupted && text.contains("hook-ready") {
                if let Some(tty) = &mut terminal {
                    tty.write_all(b"\x03").unwrap();
                } else {
                    assert_eq!(unsafe { libc::kill(cli.id() as i32, libc::SIGTERM) }, 0);
                }
                interrupted = true;
                deadline = Instant::now() + Duration::from_secs(5);
            }
            if Instant::now() >= deadline {
                let _ = cli.kill();
                let _ = cli.wait();
                panic!("watcher timed out (terminal: {interactive}): {text}");
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
}

#[cfg(unix)]
fn attach_test_terminal(command: &mut Command) -> fs::File {
    use std::{
        io,
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::process::CommandExt,
        },
    };

    let mut controller_fd = -1;
    let mut terminal_fd = -1;
    unsafe {
        assert_eq!(
            libc::openpty(
                &mut controller_fd,
                &mut terminal_fd,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ),
            0
        );
        let controller = OwnedFd::from_raw_fd(controller_fd);
        let terminal = OwnedFd::from_raw_fd(terminal_fd);
        // The test never reads tty output. Disable input echo so the OS
        // does not wait for the controller to drain echoed bytes on exit.
        let mut attributes = std::mem::zeroed();
        assert_eq!(libc::tcgetattr(terminal.as_raw_fd(), &mut attributes), 0);
        attributes.c_lflag &= !libc::ECHO;
        assert_eq!(
            libc::tcsetattr(terminal.as_raw_fd(), libc::TCSANOW, &attributes),
            0
        );
        for fd in [&controller, &terminal] {
            assert_eq!(
                libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC),
                0
            );
        }
        command.stdin(terminal);
        command.pre_exec(|| {
            let request = libc::TIOCSCTTY;
            #[cfg(target_vendor = "apple")]
            let request = libc::c_ulong::from(request);
            if libc::setsid() == -1
                || libc::ioctl(libc::STDIN_FILENO, request, 0) == -1
                || libc::tcsetpgrp(libc::STDIN_FILENO, libc::getpgrp()) == -1
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
        fs::File::from(controller)
    }
}

#[test]
fn cargo_subcommand_dispatches_through_the_installed_executable_name() {
    let temp = tempfile::tempdir().unwrap();
    let executable = std::path::Path::new(env!("CARGO_BIN_EXE_cargo-proa"));
    let mut paths = vec![executable.parent().unwrap().to_path_buf()];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let output = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(temp.path())
        .env("PATH", env::join_paths(paths).unwrap())
        .args(["proa", "--version"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn start_launches_the_host_release_executable_and_preserves_explicit_paths() {
    let temp = tempfile::Builder::new()
        .prefix("proa start with spaces ")
        .tempdir()
        .unwrap();
    fs::write(temp.path().join("Cargo.toml"), "[workspace]\n").unwrap();
    let release = temp.path().join("target/release");
    fs::create_dir_all(&release).unwrap();
    let catalog = temp.path().join("copied catalog");
    fs::create_dir_all(&catalog).unwrap();
    fs::write(catalog.join("manifest.json"), "{}").unwrap();
    let executable = release.join(format!("server.prod{}", env::consts::EXE_SUFFIX));
    let source = temp.path().join("server.rs");
    fs::write(
        &source,
        r#"fn main() {
            let assets = std::env::var_os("PROA_PUBLIC_ASSETS");
            let assets = assets.as_deref().and_then(|path| std::path::Path::new(path).file_name());
            println!("{}|{}|{}", std::env::var("PROA_HOST").unwrap(), std::env::var("PORT").unwrap(), assets.and_then(|name| name.to_str()).unwrap_or_default());
        }"#,
    )
    .unwrap();
    let compiled = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    let explicit = temp
        .path()
        .join(format!("custom.server{}", env::consts::EXE_SUFFIX));
    let mut cases = vec![("server.prod", false)];
    if cfg!(windows) {
        cases.extend([("server.prod.exe", false), ("server.prod.EXE", false)]);
    }
    cases.push(("server.prod", true));
    for (configured_binary, custom) in cases {
        fs::write(
            temp.path().join("proa.config.rs"),
            format!(
                r#"use proa::config::{{ApplicationConfig, Config, Result, ScriptsConfig}};
pub async fn config() -> Result<Config> {{
    Ok(Config {{
        scripts: ScriptsConfig {{
            dev: "cargo run",
            build: "cargo build --release",
            ..Default::default()
        }},
        application: Some(ApplicationConfig {{ binary: {configured_binary:?} }}),
        ..Config::default()
    }})
}}
"#,
            ),
        )
        .unwrap();
        if custom {
            fs::write(temp.path().join("proa.config.rs"), "invalid build config").unwrap();
            fs::rename(&executable, &explicit).unwrap();
        }
        let mut command = support::cli(env!("CARGO_BIN_EXE_proa"));
        command
            .current_dir(temp.path())
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("PROA_PUBLIC_ASSETS")
            .args(["start", "--host", "127.0.0.2", "--port", "8123"]);
        if custom {
            command
                .current_dir(temp.path().parent().unwrap())
                .arg("--root")
                .arg(temp.path().file_name().unwrap())
                .arg("--bin")
                .arg(explicit.file_name().unwrap())
                .arg("--public-assets")
                .arg(catalog.file_name().unwrap());
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            if custom {
                "127.0.0.2|8123|copied catalog"
            } else {
                "127.0.0.2|8123|"
            }
        );
    }

    // Copy only the export and its assets. No config, Cargo.toml or Cargo
    // target directory should be needed at the destination.
    let deployed = tempfile::tempdir().unwrap();
    let name = explicit.file_name().unwrap();
    let binary = deployed.path().join(name);
    fs::copy(&explicit, &binary).unwrap();
    fs::rename(&catalog, deployed.path().join("assets")).unwrap();
    for path in [Path::new(name), binary.as_path()] {
        let mut command = support::cli(env!("CARGO_BIN_EXE_proa"));
        command
            .current_dir(deployed.path())
            .env_remove("PROA_PUBLIC_ASSETS")
            .args(["start", "--host", "127.0.0.3", "--port", "8124", "--bin"])
            .arg(path);
        let copied = path.is_relative();
        if copied {
            command.args(["--public-assets", "assets"]);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            if copied {
                "127.0.0.3|8124|assets"
            } else {
                "127.0.0.3|8124|"
            }
        );
    }
    let output = support::cli(env!("CARGO_BIN_EXE_proa"))
        .current_dir(deployed.path())
        .arg("start")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("project root"));
}

#[test]
fn start_auto_discovers_public_assets_from_proa_build_start_manifest() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("Cargo.toml"), "[workspace]\n").unwrap();
    fs::create_dir_all(temp.path().join(".cargo")).unwrap();
    fs::write(
        temp.path().join(".cargo/config.toml"),
        "[build]\ntarget-dir = \"custom-target\"\n",
    )
    .unwrap();
    let custom_target = temp.path().join("custom-target");
    let release = custom_target.join("release");
    fs::create_dir_all(&release).unwrap();
    let catalog_demo = custom_target.join("proa-output/demo/abc123");
    let catalog_admin = custom_target.join("proa-output/admin/def456");
    fs::create_dir_all(&catalog_demo).unwrap();
    fs::create_dir_all(&catalog_admin).unwrap();
    fs::write(catalog_demo.join("manifest.json"), "{}").unwrap();
    fs::write(catalog_admin.join("manifest.json"), "{}").unwrap();
    let demo_exec = release.join(format!("demo{}", env::consts::EXE_SUFFIX));
    let admin_exec = release.join(format!("admin{}", env::consts::EXE_SUFFIX));
    let cross_exec = custom_target.join("x86_64-unknown-linux-gnu/release/demo");
    fs::create_dir_all(cross_exec.parent().unwrap()).unwrap();
    fs::write(&cross_exec, b"foreign-elf").unwrap();
    let source = temp.path().join("server.rs");
    fs::write(
        &source,
        r#"fn main() {
            println!("{}", std::env::var("PROA_PUBLIC_ASSETS").unwrap_or_default());
        }"#,
    )
    .unwrap();
    for executable in [&demo_exec, &admin_exec] {
        let compiled = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg(&source)
            .arg("-o")
            .arg(executable)
            .output()
            .unwrap();
        assert!(compiled.status.success());
    }

    fs::write(
        temp.path().join("proa.config.rs"),
        r#"use proa::config::{ApplicationConfig, Config, Result};
pub async fn config() -> Result<Config> {
    Ok(Config {
        application: Some(ApplicationConfig { binary: "demo" }),
        ..Config::default()
    })
}
"#,
    )
    .unwrap();
    let manifest_dir = custom_target
        .join(if cfg!(windows) { "p" } else { "proa-rsjs" })
        .join("start-manifests");
    fs::create_dir_all(&manifest_dir).unwrap();
    for (filename, entry) in [
        (
            "demo.json",
            serde_json::json!({
                "schemaVersion": 1,
                "packageId": "pkg-demo",
                "binary": "demo",
                "profile": "release",
                "executable": demo_exec,
                "publicAssets": catalog_demo,
                "updatedAtNanos": 100,
            }),
        ),
        (
            "admin.json",
            serde_json::json!({
                "schemaVersion": 1,
                "packageId": "pkg-admin",
                "binary": "admin",
                "profile": "release",
                "executable": admin_exec,
                "publicAssets": catalog_admin,
                "updatedAtNanos": 200,
            }),
        ),
        (
            "demo-cross.json",
            serde_json::json!({
                "schemaVersion": 1,
                "packageId": "pkg-demo",
                "binary": "demo",
                "profile": "release",
                "targetTriple": "x86_64-unknown-linux-gnu",
                "executable": cross_exec,
                "publicAssets": catalog_admin,
                "updatedAtNanos": 300,
            }),
        ),
    ] {
        fs::write(manifest_dir.join(filename), entry.to_string()).unwrap();
    }

    // Bare `proa start` honors `.cargo/config.toml`'s `build.target-dir`, runs the
    // host `demo` binary (ignoring the cross-target entry), and injects `demo`'s assets.
    let output = support::cli(env!("CARGO_BIN_EXE_proa"))
        .current_dir(temp.path())
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("PROA_PUBLIC_ASSETS")
        .args(["start"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::path::PathBuf::from(String::from_utf8_lossy(&output.stdout).trim())
            .canonicalize()
            .unwrap(),
        catalog_demo.canonicalize().unwrap()
    );

    // Starting the second binary keeps its own asset catalog from the same manifest.
    let admin_output = support::cli(env!("CARGO_BIN_EXE_proa"))
        .current_dir(temp.path())
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("PROA_PUBLIC_ASSETS")
        .args(["start", "--bin"])
        .arg(&admin_exec)
        .output()
        .unwrap();
    assert!(
        admin_output.status.success(),
        "{}",
        String::from_utf8_lossy(&admin_output.stderr)
    );
    assert_eq!(
        std::path::PathBuf::from(String::from_utf8_lossy(&admin_output.stdout).trim())
            .canonicalize()
            .unwrap(),
        catalog_admin.canonicalize().unwrap()
    );
}
