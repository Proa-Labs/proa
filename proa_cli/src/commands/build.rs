// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! `proa build`: build assets and compile one exact Proa binary through the
//! linked RSJS pipeline.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use crate::lifecycle;

#[derive(Debug, Args)]
pub(crate) struct BuildArgs {
    /// Proa project root. Defaults to the nearest root.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Cargo profile override, e.g. release-fast.
    #[arg(long)]
    profile: Option<String>,
    /// Cargo package to build.
    #[arg(short = 'p', long)]
    package: Option<String>,
    /// Cargo binary to build.
    #[arg(long)]
    bin: Option<String>,
    /// Exact Cargo example target to build.
    #[arg(long)]
    example: Option<String>,
    /// Cargo target triple for both descriptor and final compilation.
    #[arg(long)]
    target: Option<String>,
    /// Cargo features enabled for both descriptor and final compilation.
    #[arg(long, value_delimiter = ',')]
    features: Vec<String>,
    /// Enable every Cargo feature.
    #[arg(long)]
    all_features: bool,
    /// Disable Cargo default features.
    #[arg(long)]
    no_default_features: bool,
    /// Require Cargo.lock to remain unchanged.
    #[arg(long)]
    locked: bool,
    /// Disable Cargo network access.
    #[arg(long)]
    offline: bool,
    /// Show the Cargo command, RSJS cache reuse, link plan and internal artifact paths.
    #[arg(short, long)]
    verbose: bool,
    /// Skip Proa format/lint/site checks.
    #[arg(long)]
    no_check: bool,
    /// Skip asset commands and public catalog publication.
    #[arg(long)]
    no_assets: bool,
    /// Save a local build and its assets under a short name. Run it with `proa start <NAME>`.
    /// Reusing a name replaces that build. For --target, use --artifact-out instead.
    #[arg(short = 'n', long, conflicts_with = "artifact_out")]
    name: Option<lifecycle::BuildName>,
    /// Copy the attested final executable to this path after a successful linked build.
    /// Without --artifact-out or --name, a release build of an executable is copied to
    /// `<target-dir>/release/<bin>` (`<target-dir>/<triple>/release/<bin>` with
    /// `--target`), where `proa start` finds it.
    /// With this flag the public asset catalog is written beside the executable as
    /// `<PATH>.assets`, and the server loads it from there: the two together are the
    /// deployable output.
    /// Relative paths are resolved from the Proa project root. For warm rebuilds, prefer
    /// the Cargo target directory or a path outside the selected package source tree.
    #[arg(long, value_name = "PATH")]
    artifact_out: Option<PathBuf>,
    /// Enter the linked build with an exact Cargo build command.
    /// Example: -- cargo build --release -p app --bin app.
    #[arg(last = true)]
    command: Vec<String>,
}

pub(crate) fn run(args: BuildArgs) -> Result<()> {
    let options = lifecycle::BuildOptions {
        root: args.root,
        profile: args.profile,
        package: args.package,
        bin: args.bin,
        example: args.example,
        target: args.target,
        features: args.features,
        all_features: args.all_features,
        no_default_features: args.no_default_features,
        locked: args.locked,
        offline: args.offline,
        no_check: args.no_check,
        no_assets: args.no_assets,
        artifact_out: args.artifact_out,
        command: args.command,
    };
    lifecycle::build_with(options, args.name.as_ref(), args.verbose)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use clap::Parser;

    use crate::cli::Cli;
    use crate::commands::Command;

    #[test]
    fn build_and_start_share_a_name_and_reject_ambiguous_paths() {
        Cli::try_parse_from(["proa", "build", "-n", "demo-2_a", "--bin", "server"]).unwrap();
        Cli::try_parse_from(["proa", "start", "demo-2_a", "--port", "8080"]).unwrap();
        for name in [
            "", "..", "../other", "/tmp/app", "a\\b", "x.assets", "a b", "a$HOME",
        ] {
            assert!(Cli::try_parse_from(["proa", "build", "--name", name]).is_err());
            assert!(Cli::try_parse_from(["proa", "start", name]).is_err());
        }
        for args in [
            &["proa", "build", "--name", "demo", "--artifact-out", "out"][..],
            &["proa", "start", "demo", "--bin", "other"],
        ] {
            assert_eq!(
                Cli::try_parse_from(args).unwrap_err().kind(),
                clap::error::ErrorKind::ArgumentConflict
            );
        }
    }

    #[test]
    fn build_accepts_an_explicit_artifact_output() {
        let cli = Cli::try_parse_from([
            "proa",
            "build",
            "--root",
            "/tmp/demo",
            "--artifact-out",
            "dist/server",
            "--package",
            "demo",
            "--bin",
            "server",
        ])
        .unwrap();

        let Command::Build(args) = cli.command else {
            panic!("expected build command");
        };
        assert_eq!(args.root, Some(PathBuf::from("/tmp/demo")));
        assert_eq!(args.artifact_out, Some(PathBuf::from("dist/server")));
        assert_eq!(args.package.as_deref(), Some("demo"));
        assert_eq!(args.bin.as_deref(), Some("server"));
    }
}
