//! Shell profile discovery and launch configuration for [`crate::PtyTerminal`].

use std::path::Path;

/// Describes an executable shell or REPL profile launchable inside a PTY session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalProfile {
    pub id: String,
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
}

impl TerminalProfile {
    /// Constructs a custom shell/command profile.
    pub fn custom(
        id: impl Into<String>,
        label: impl Into<String>,
        program: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }

    /// Detects installed interactive shells on the host, preferring `bash` first as default.
    pub fn discover_profiles() -> Vec<Self> {
        let mut profiles = Vec::new();
        let candidates: &[(&str, &str, &[&str], &[&str])] = &[
            ("bash", "bash", &["/bin/bash", "/usr/bin/bash"], &["-i"]),
            ("zsh", "zsh", &["/bin/zsh", "/usr/bin/zsh"], &["-i"]),
            ("fish", "fish", &["/usr/bin/fish", "/bin/fish"], &["-i"]),
            ("sh", "sh", &["/bin/sh"], &["-i"]),
            (
                "python3",
                "Python REPL",
                &["/usr/bin/python3", "/bin/python3"],
                &["-i"],
            ),
        ];

        for &(id, label, paths, args) in candidates {
            if let Some(found) = paths.iter().find(|p| Path::new(p).exists()) {
                profiles.push(Self {
                    id: id.to_string(),
                    label: label.to_string(),
                    program: (*found).to_string(),
                    args: args.iter().map(|s| (*s).to_string()).collect(),
                });
            }
        }

        if profiles.is_empty() {
            profiles.push(Self {
                id: "sh".to_string(),
                label: "sh".to_string(),
                program: "/bin/sh".to_string(),
                args: vec!["-i".to_string()],
            });
        }
        profiles
    }

    /// Returns the first discovered shell profile on the host (defaulting to `/bin/bash -i`).
    pub fn default_profile() -> Self {
        Self::discover_profiles()
            .into_iter()
            .next()
            .unwrap_or(Self {
                id: "bash".to_string(),
                label: "bash".to_string(),
                program: "/bin/bash".to_string(),
                args: vec!["-i".to_string()],
            })
    }

    /// Looks up a discovered profile by its identifier (`"bash"`, `"zsh"`, `"sh"`, etc.).
    pub fn by_id(id: &str) -> Self {
        Self::discover_profiles()
            .into_iter()
            .find(|p| p.id == id)
            .unwrap_or_else(Self::default_profile)
    }
}
