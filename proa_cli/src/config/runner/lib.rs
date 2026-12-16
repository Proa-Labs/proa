// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! The CLI builds this private crate once for compatible project configs.
mod model;

/// Build `ScriptsConfig::named` from shell strings or full `ScriptConfig` values.
#[macro_export]
macro_rules! commands {
    ($($name:tt : $task:expr),* $(,)?) => {
        ::std::collections::BTreeMap::from([
            $(($name.into(), $crate::config::ScriptConfig::from($task))),*
        ])
    };
}

pub mod config {
    pub use crate::commands;
    pub use crate::model::*;
    pub use tokio;

    pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
}

pub fn run<T, P>(
    future: impl Future<Output = config::Result<config::Config<T, P>>>,
) -> config::Result<()>
where
    T: config::ConfigText + serde::Serialize,
    P: config::ConfigPath + serde::Serialize,
{
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let config = runtime.block_on(future)?;
    let output = std::env::args_os()
        .nth(1)
        .expect("missing config output path");
    serde_json::to_writer(std::fs::File::create(output)?, &config)?;
    Ok(())
}
