// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Command-line entry point: `cargo proa` argument normalization, the rustc
//! wrapper dispatch used by linked RSJS builds, and parsing into
//! [`crate::commands::Command`].

use anyhow::Result;
use clap::Parser;

use crate::commands;
use crate::rsjs::build as rsjs_build;

#[derive(Debug, Parser)]
#[command(name = "proa")]
#[command(version)]
#[command(about = "Developer tooling for Proa templates")]
#[command(
    after_help = "List project tasks with `proa run --list`. If your project defines `build:prod`, run `proa build:prod`."
)]
pub struct Cli {
    #[command(subcommand)]
    pub(crate) command: commands::Command,
}

/// Run the `proa` / `cargo proa` command-line interface.
pub fn run() -> Result<()> {
    crate::util::current_executable()?;
    if rsjs_build::rustc_wrapper_dispatch_requested() {
        let status = match rsjs_build::run_rustc_wrapper_from_env(std::env::args_os()) {
            Ok(status) => status,
            Err(error) => {
                if rsjs_build::emit_rustc_wrapper_diagnostic(&error).is_err() {
                    return Err(error.into());
                }
                std::process::exit(1);
            }
        };
        if !status.success() {
            std::process::exit(status.code().unwrap_or(1));
        }
        return Ok(());
    }

    let args = normalize_args(std::env::args_os());
    let cli = Cli::parse_from(&args);
    commands::dispatch(cli.command, &args[2..])
}

fn normalize_args<I>(args: I) -> Vec<std::ffi::OsString>
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let mut args: Vec<_> = args.into_iter().collect();
    let invoked_as_cargo_proa = args
        .first()
        .and_then(|arg| std::path::Path::new(arg).file_name())
        .and_then(|name| name.to_str())
        .is_some_and(|name| matches!(name, "cargo-proa" | "cargo-proa.exe"));

    if invoked_as_cargo_proa
        && args
            .get(1)
            .and_then(|arg| arg.to_str())
            .is_some_and(|arg| arg == "proa")
    {
        args.remove(1);
    }

    // Only a namespaced command opts into running project code. Keep ordinary
    // typos in clap, and let `run` handle task lookup, flags, and separators.
    if args
        .get(1)
        .and_then(|arg| arg.to_str())
        .is_some_and(is_task_shortcut)
    {
        args.insert(1, "run".into());
    }

    args
}

fn is_task_shortcut(name: &str) -> bool {
    name.contains(':')
        && !name.starts_with('-')
        && name.split(':').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_cargo_subcommand_name() {
        let args = normalize_args([
            "cargo-proa".into(),
            "proa".into(),
            "fmt".into(),
            "--check".into(),
        ]);
        let rendered: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
        assert_eq!(rendered, ["cargo-proa", "fmt", "--check"]);
    }

    #[test]
    fn windows_cargo_subcommand_reaches_the_requested_command() {
        let args = normalize_args([
            "cargo-proa.exe".into(),
            "proa".into(),
            "fmt".into(),
            "--check".into(),
        ]);
        let cli = Cli::try_parse_from(args).unwrap();
        assert!(matches!(cli.command, commands::Command::Fmt(_)));
    }

    #[test]
    fn direct_invocation_keeps_its_first_argument() {
        for executable in ["proa", "proa.exe", "cargo-proa", "cargo-proa.exe"] {
            let args = normalize_args([executable.into(), "fmt".into(), "--check".into()]);
            assert!(Cli::try_parse_from(args).is_ok(), "{executable}");
        }
        assert!(Cli::try_parse_from(normalize_args([
            "proa.exe".into(),
            "proa".into(),
            "fmt".into(),
        ]))
        .is_err());
    }

    #[test]
    fn task_shortcuts_only_expand_in_the_command_position() {
        let normalize = |args: &[&str]| normalize_args(args.iter().map(std::ffi::OsString::from));
        assert_eq!(
            normalize(&["proa", "build:prod", "--locked"]),
            ["proa", "run", "build:prod", "--locked"]
        );
        assert_eq!(
            normalize(&["cargo-proa.exe", "proa", "test:e2e:ci", "--", "--nocapture"]),
            ["cargo-proa.exe", "run", "test:e2e:ci", "--", "--nocapture"]
        );
        for name in [
            "build",
            "bulid",
            "run",
            "--help",
            ":prod",
            "build:",
            "a::b",
            "--x:y",
            "C:\\app",
            "https://example.org",
        ] {
            let args = ["proa", name, "build:prod"];
            assert_eq!(normalize(&args), args);
        }
    }
}
