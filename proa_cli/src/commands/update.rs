// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Installation-aware updates through the original installer or Cargo.

use anyhow::{ensure, Context, Result};
use clap::Args;
use reqwest::blocking::Client;
use semver::Version;
use serde::Deserialize;
use std::{ffi::OsString, fs, io::Read, path::Path, process::Command, time::Duration};

mod bundle;
mod installation;
pub(crate) use bundle::{install_self, InstallSelfArgs};

const DOWNLOAD_BASE: &str = "https://proa.so/downloads/cli";
const MAX_RESPONSE: u64 = 1024 * 1024;

#[derive(Debug, Args)]
pub(crate) struct UpdateArgs {
    /// Show the available version without changing files.
    #[arg(long)]
    check: bool,
    /// Select an exact stable release (also permits a downgrade).
    #[arg(long, value_name = "VERSION")]
    version: Option<String>,
    /// Build a standalone update locally with Cargo.
    #[arg(long)]
    build_from_source: bool,
}

fn allowed_redirect(first: &reqwest::Url, next: &reqwest::Url) -> bool {
    if next.scheme() != "https"
        || next.port().is_some()
        || !next.username().is_empty()
        || next.password().is_some()
    {
        return false;
    }
    if first.path().starts_with("/downloads/cli/") && first.host_str() == Some("proa.so") {
        return matches!(
            next.host_str(),
            Some(
                "proa.so"
                    | "github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
            )
        );
    }
    // Installers and registry metadata never change origin, even in transit.
    next.origin() == first.origin()
}

pub(crate) fn run(args: UpdateArgs) -> Result<()> {
    let requested = args
        .version
        .as_deref()
        .map(parse_requested_version)
        .transpose()?;
    if !args.check {
        ensure!(
            !cfg!(debug_assertions),
            "self-update is disabled in debug builds; use a release installation"
        );
    }
    let client = Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error("too many redirects");
            }
            let first = &attempt.previous()[0];
            if allowed_redirect(first, attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("refusing cross-origin redirect to untrusted host")
            }
        }))
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("proa/", env!("CARGO_PKG_VERSION")))
        .build()?;
    if args.check {
        let version = match requested {
            Some(version) => version,
            None => latest_version(&client)?,
        };
        println!(
            "Installed: {}\n{}: {version}",
            env!("CARGO_PKG_VERSION"),
            if args.version.is_some() {
                "Requested"
            } else {
                "Latest stable"
            }
        );
        return Ok(());
    }
    let executable = crate::util::external_path(&crate::util::current_executable()?);
    match installation::detect(&executable)? {
        installation::Installation::Cargo { root } => cargo_update(&root, requested.as_ref()),
        installation::Installation::Standalone { root, bin_dir } => {
            run_installer(&client, &executable, &root, &bin_dir, &args)
        }
        installation::Installation::Unknown => anyhow::bail!("cannot identify who installed this CLI; rerun its original installer or package-manager command"),
    }
}

fn parse_requested_version(value: &str) -> Result<Version> {
    let normalized = value.strip_prefix("proa-cli-").unwrap_or(value);
    let version = Version::parse(normalized.strip_prefix('v').unwrap_or(normalized))
        .with_context(|| format!("invalid release version `{value}`"))?;
    ensure!(version.pre.is_empty() && version.build.is_empty(),
        "proa update --version supports stable releases only; use the Proa installer for main snapshots");
    Ok(version)
}

fn read_response(response: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    response.take(MAX_RESPONSE + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_RESPONSE,
        "update response exceeds its size limit"
    );
    Ok(bytes)
}

fn latest_version(client: &Client) -> Result<Version> {
    #[derive(Deserialize)]
    struct Latest {
        version: String,
    }
    let from_bridge = (|| -> Result<Version> {
        let response = client
            .get(format!("{DOWNLOAD_BASE}/latest.json"))
            .send()?
            .error_for_status()?;
        let latest: Latest = serde_json::from_slice(&read_response(response)?)?;
        parse_requested_version(&latest.version)
    })();
    if let Ok(version) = from_bridge {
        return Ok(version);
    }
    #[derive(Deserialize)]
    struct Registry {
        #[serde(rename = "crate")]
        package: Package,
    }
    #[derive(Deserialize)]
    struct Package {
        max_stable_version: String,
    }
    let response = client
        .get("https://crates.io/api/v1/crates/proa-cli")
        .send()?
        .error_for_status()?;
    let registry: Registry = serde_json::from_slice(&read_response(response)?)?;
    parse_requested_version(&registry.package.max_stable_version)
}

fn cargo_update(root: &Path, version: Option<&Version>) -> Result<()> {
    let mut command = Command::new("cargo");
    command
        .args([
            "install",
            "--locked",
            "proa-cli",
            "--registry",
            "crates-io",
            "--root",
        ])
        .arg(root);
    if let Some(version) = version {
        command.args(["--version", &format!("={version}"), "--force"]);
    } else {
        command.args(["--version", &format!(">={}", env!("CARGO_PKG_VERSION"))]);
    }
    let cargo = installation::find_program("cargo")?;
    let arguments: Vec<_> = command.get_args().map(|arg| arg.to_owned()).collect();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = Command::new(cargo)
            .args(&arguments)
            .current_dir(root)
            .exec();
        Err(error).context("run Cargo to update its own installation")
    }
    #[cfg(not(unix))]
    {
        let quote =
            |value: &std::ffi::OsStr| format!("'{}'", value.to_string_lossy().replace('\'', "''"));
        anyhow::bail!(
            "Cargo owns this installation. Exit Proa, then run in PowerShell:\n& {} {}",
            quote(cargo.as_os_str()),
            arguments
                .iter()
                .map(|arg| quote(arg))
                .collect::<Vec<_>>()
                .join(" ")
        )
    }
}

fn run_installer(
    client: &Client,
    executable: &Path,
    root: &Path,
    bin_dir: &Path,
    args: &UpdateArgs,
) -> Result<()> {
    let version = match args.version.as_deref() {
        Some(version) => parse_requested_version(version)?,
        None => latest_version(client)?,
    };
    let staging = installation::private_tempdir(root, ".update-")?;
    let filename = if cfg!(windows) {
        "install.ps1"
    } else {
        "install.sh"
    };
    let response = client
        .get(format!("https://proa.so/{filename}"))
        .send()?
        .error_for_status()?;
    ensure!(
        response.url().scheme() == "https" && response.url().host_str() == Some("proa.so"),
        "refusing installer script from unexpected origin: {}",
        response.url()
    );
    let script = staging.path().join(filename);
    let script_body = read_response(response)?;
    ensure!(
        supports_release_downloads(std::str::from_utf8(&script_body)?),
        "the published installer lacks verified download redirects. Retry after the Proa installer has been updated"
    );
    fs::write(&script, script_body)?;
    let program = if cfg!(windows) {
        "powershell.exe"
    } else {
        "sh"
    };
    let mut command = Command::new(installation::find_program(program)?);
    if cfg!(windows) {
        command.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
    }
    command
        .arg(&script)
        .current_dir(staging.path())
        .env("PROA_INSTALL_HELPER", executable)
        .env("PROA_INSTALL_DIR", bin_dir)
        .env("PROA_DOWNLOAD_BASE", DOWNLOAD_BASE)
        .env("PROA_VERSION", version.to_string())
        .env("PROA_NO_MODIFY_PATH", "1")
        .env("PROA_YES", "1")
        .env("PROA_TAILWIND", "skip")
        .env(
            "PROA_LOG",
            installer_log_setting(root, std::env::var_os("PROA_LOG"))?,
        )
        .env(
            "PROA_BUILD_FROM_SOURCE",
            if args.build_from_source { "1" } else { "" },
        )
        .env("PROA_STANDALONE_SOURCE", "1")
        .env("CARGO_TARGET_DIR", staging.path().join("build"))
        .env(
            "PROA_ALLOW_DOWNGRADE",
            if args.version.is_some() { "1" } else { "" },
        )
        .env_remove("PROA_PREBUILT_ONLY")
        .env_remove("PROA_TAILWIND_ONLY")
        .env("TMPDIR", staging.path())
        .env("TEMP", staging.path())
        .env("TMP", staging.path());
    ensure!(
        command
            .status()
            .context("run the Proa standalone installer")?
            .success(),
        "the Proa installer failed; see its output above"
    );
    Ok(())
}

fn installer_log_setting(root: &Path, requested: Option<OsString>) -> Result<OsString> {
    let requested = requested.unwrap_or_default();
    // Match the PowerShell installer's handling of whitespace in PROA_LOG.
    #[cfg(windows)]
    let requested = requested
        .to_str()
        .map(|value| OsString::from(value.trim()))
        .unwrap_or(requested);
    if requested.is_empty() {
        // TEMP points into disposable executable staging on Windows. Keep the
        // diagnostic log beside it so the printed path survives cleanup.
        let path = tempfile::Builder::new()
            .prefix("update-")
            .suffix(".log")
            .tempfile_in(root)?
            .into_temp_path()
            .keep()?;
        return Ok(path.into_os_string());
    }
    if requested
        .to_str()
        .is_some_and(|value| value.eq_ignore_ascii_case("off"))
    {
        return Ok(requested);
    }
    // Resolve caller-supplied relative paths before entering private staging.
    Ok(std::path::absolute(requested)?.into_os_string())
}

fn supports_release_downloads(installer: &str) -> bool {
    installer.contains("PROA_BUNDLE_INSTALLER_V1") && installer.contains("PROA_PINNED_REDIRECTS_V1")
}

#[test]
fn older_installers_must_be_updated_before_use() {
    assert!(!supports_release_downloads("# PROA_BUNDLE_INSTALLER_V1"));
    assert!(!supports_release_downloads("# PROA_PINNED_REDIRECTS_V1"));
    assert!(supports_release_downloads(
        "# PROA_BUNDLE_INSTALLER_V1\n# PROA_PINNED_REDIRECTS_V1"
    ));
}

#[test]
fn redirects_preserve_installer_origin_and_pin_metadata_hosts() {
    let url = |s: &str| reqwest::Url::parse(s).unwrap();
    let installer = url("https://proa.so/install.sh");
    let bridge = url("https://proa.so/downloads/cli/latest.json");
    let release = url("https://release-assets.githubusercontent.com/file");
    assert!(allowed_redirect(&installer, &installer));
    assert!(!allowed_redirect(&installer, &release));
    assert!(allowed_redirect(&bridge, &release));
    for other in [
        "http://proa.so/file",
        "https://proa.so:8443/file",
        "https://github.com.example/file",
    ] {
        assert!(!allowed_redirect(&bridge, &url(other)));
    }
}
