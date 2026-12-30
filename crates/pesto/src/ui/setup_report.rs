//! What a resolved config will do, shown after `pesto --config` and by
//! `pesto --test-config`. Nothing here runs a hook or an external tool.

use std::path::Path;

use crate::config::{Config, ObfuscateMode, ServerEntry};
use crate::hooks::directory_scripts;

/// `host:port (TLS)`, for one server.
pub fn server_label(server: &ServerEntry) -> String {
    let tls = if server.ssl { "TLS" } else { "no encryption" };
    format!("{}:{} ({tls})", server.host, server.port)
}

/// Report lines for `config`. `hooks_root` holds `hooks/` and `pre-hooks/`;
/// `has_tool` says whether a program is installed.
pub fn setup_report(
    config: &Config,
    hooks_root: Option<&Path>,
    has_tool: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    for server in config.all_servers() {
        lines.push(format!(
            "Server:  {}, {} connections",
            server_label(&server),
            server.connections
        ));
    }
    let style = match config.obfuscate {
        ObfuscateMode::None => "indexable (real names)".to_string(),
        mode => format!("obfuscated ({})", mode_name(mode)),
    };
    let groups = config.groups.join(", ");
    lines.push(format!("Posts:   {style}, to {groups}"));

    let mut before = config.pre_hooks.clone();
    let mut after = config.post_hooks.clone();
    if !config.no_hooks {
        if let Some(root) = hooks_root {
            before.extend(script_names(&root.join("pre-hooks")));
            after.extend(script_names(&root.join("hooks")));
        }
    }
    for (when, hooks) in [("before", before), ("after", after)] {
        if !hooks.is_empty() {
            lines.push(format!(
                "Hooks:   run {when} every upload: {}",
                hooks.join(", ")
            ));
        }
    }

    if config.nfo && !has_tool("mediainfo") {
        lines.push("Missing: mediainfo, so a video's .nfo will only list its files".to_string());
    }
    let rar = config.compress_format.as_deref() == Some("rar");
    if rar && !has_tool("rar") {
        lines.push("Missing: rar, which this config uses to create archives".to_string());
    } else if !rar && !has_tool("7z") {
        lines.push("Missing: 7z, needed for --compress and archive passwords".to_string());
    }
    lines
}

fn mode_name(mode: ObfuscateMode) -> &'static str {
    match mode {
        ObfuscateMode::None => "none",
        ObfuscateMode::Light => "light",
        ObfuscateMode::FullShared => "full-shared",
        ObfuscateMode::Full => "full",
        ObfuscateMode::Article => "article",
    }
}

fn script_names(dir: &Path) -> Vec<String> {
    directory_scripts(dir)
        .iter()
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{FileConfig, Overrides};

    fn config(toml: &str) -> Config {
        let base = "[server]\nhost = \"news.x.com\"\n[posting]\ngroups = [\"a.b\"]\n";
        let file: FileConfig = toml::from_str(&format!("{base}{toml}")).unwrap();
        Config::resolve(file, Overrides::default()).unwrap()
    }

    #[test]
    fn names_the_server_the_style_and_missing_tools() {
        let mut config = config("obfuscate = \"article\"\n[output]\nnfo = true\n");
        config.password = Some("hidden".into());
        let report = setup_report(&config, None, |_| false).join("\n");
        assert!(report.contains("news.x.com:563 (TLS)"), "{report}");
        assert!(report.contains("obfuscated (article), to a.b"));
        assert!(report.contains("Missing: mediainfo") && report.contains("Missing: 7z"));
        assert!(!report.contains("hidden") && !report.contains("Hooks"));
    }

    #[cfg(unix)]
    #[test]
    fn lists_hooks_without_running_them() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("hooks")).unwrap();
        let marker = root.path().join("ran");
        for (name, mode) in [("10-indexer.sh", 0o755), ("notes.txt", 0o644)] {
            let path = root.path().join("hooks").join(name);
            std::fs::write(&path, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }

        let report = setup_report(&config(""), Some(root.path()), |_| true).join("\n");
        assert!(
            report.contains("after every upload: 10-indexer.sh"),
            "{report}"
        );
        assert!(!report.contains("notes.txt") && !report.contains("Missing"));
        assert!(!marker.exists());

        let off = config("[output]\nno_hooks = true\n");
        let report = setup_report(&off, Some(root.path()), |_| true).join("\n");
        assert!(!report.contains("Hooks"), "{report}");
    }
}
