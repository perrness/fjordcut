//! Editor-initiated agent actions. Opening a project never starts a client.
mod client;
mod connect;
pub(crate) mod extension;
pub(crate) mod share;
mod skill;
#[cfg(windows)]
mod windows;
pub(crate) use client::Run;
pub(crate) use connect::Link;

use serde::{Deserialize, Serialize};
use std::{fs::File, path::Path};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Agent {
    #[default]
    Codex,
    Claude,
}

impl Agent {
    pub const ALL: [Agent; 2] = [Self::Codex, Self::Claude];

    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
        }
    }

    pub fn config(self) -> &'static str {
        match self {
            Self::Codex => ".codex/config.toml",
            Self::Claude => ".mcp.json",
        }
    }

    pub fn session(root: &Path) -> Option<File> {
        let name = std::env::var("FJORDCUT_CLIENT").ok()?;
        let client = Self::ALL.into_iter().find(|a| a.name() == name)?;
        crate::feedback::listen(&root.join(client.config()))
    }
}
