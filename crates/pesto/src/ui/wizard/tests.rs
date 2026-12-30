use super::*;

/// Run the wizard on `answers` (one per line) with `check` standing in for
/// the connection test; returns its result and output.
fn answer_with(path: &Path, answers: &str, check: Check<'_>) -> (Result<()>, String) {
    let mut output = Vec::new();
    let result = run_at(
        path,
        &mut Prompter {
            input: answers.as_bytes(),
            output: &mut output,
            hide_secrets: false,
        },
        check,
    );
    (result, String::from_utf8(output).unwrap())
}

/// Like [`answer_with`], with a server that accepts everything.
fn answer(path: &Path, answers: &str) -> (Result<()>, String) {
    answer_with(path, answers, &mut |_| Ok(()))
}

fn load(path: &Path) -> FileConfig {
    FileConfig::load(path).unwrap()
}

/// Host, port, no username, then connections, groups, indexable, folder, nfo.
const SHORTEST: &str = "h\n\n\n\n\n1\n\n\n";

#[test]
fn defaults_produce_a_loadable_config() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("pesto").join("config.toml");
    let (result, output) = answer(&path, "news.example.com\n\nuser\np\"a\\ss\n\n\n2\n\n\n");
    result.unwrap();
    assert!(!output.contains("a\\ss"), "{output}");

    let config = load(&path);
    assert_eq!(config.server.host.as_deref(), Some("news.example.com"));
    assert_eq!(config.server.port, Some(563));
    assert_eq!(config.server.ssl, Some(true));
    assert_eq!(config.server.connections, Some(10));
    assert_eq!(config.auth.password.as_deref(), Some("p\"a\\ss"));
    assert_eq!(config.posting.groups.unwrap(), ["alt.binaries.test"]);
    assert_eq!(
        config.posting.obfuscate,
        Some(config::ObfuscateMode::Article)
    );
    assert_eq!(config.posting.par2, Some(10));
    assert_eq!(config.output.nfo, Some(true));
}

#[test]
fn unusable_answers_are_asked_again() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    let (result, output) = answer(
        &path,
        "\nh\nabc\n0\n70000\n8563\nmaybe\nno\n\nten\n0\n20\n,\na.b c.d\na.b, c.d+e.f\n\n3\nindexable\n\nNO\n",
    );
    result.unwrap();
    let config = load(&path);
    assert_eq!(config.server.port, Some(8563));
    assert_eq!(config.server.ssl, Some(false));
    assert_eq!(config.server.connections, Some(20));
    assert_eq!(config.posting.groups.unwrap(), ["a.b", "c.d+e.f"]);
    assert_eq!(config.posting.obfuscate, Some(config::ObfuscateMode::None));
    assert_eq!(config.output.nfo, Some(false));
    assert_eq!(output.matches("between 1 and 65535").count(), 3);
    // Blank is not a choice: neither style is a default.
    assert_eq!(output.matches("(enter 1 or 2)").count(), 2);
}

#[test]
fn the_plaintext_port_means_no_tls() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    let (result, output) = answer(&path, "h\n119\n\n\n\n1\n\n\n");
    result.unwrap();
    assert_eq!(load(&path).server.ssl, Some(false));
    assert!(!output.contains("use TLS?"));
}

#[test]
fn a_failed_test_is_corrected_with_the_previous_answers_as_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    let mut tried = Vec::new();
    let (result, output) = answer_with(
        &path,
        // Wrong host, then only the host is corrected.
        "wrong\n8119\nn\nuser\nsecret\n\nright\n\n\n\n\n\n\n1\n\n\n",
        &mut |server| {
            tried.push((server.host.clone(), server.password.clone()));
            anyhow::ensure!(server.host == "right", "no such host");
            Ok(())
        },
    );
    result.unwrap();
    let secret = Some("secret".to_string());
    assert_eq!(
        tried,
        [
            ("wrong".to_string(), secret.clone()),
            ("right".to_string(), secret.clone())
        ]
    );
    assert!(output.contains("Failed: no such host"));
    assert!(!output.contains("secret") && !output.contains("--test-config"));
    let config = load(&path);
    assert_eq!(config.server.host.as_deref(), Some("right"));
    assert_eq!(config.server.port, Some(8119));
    assert_eq!(config.server.ssl, Some(false));
    assert_eq!(config.auth.password, secret);
}

#[test]
fn a_new_username_does_not_inherit_the_password() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    let mut passwords = Vec::new();
    answer_with(
        &path,
        "h\n\nuser\nsecret\ny\n\n\nother\n\nn\n\n\n1\n\n\n",
        &mut |server| {
            passwords.push(server.password.clone().unwrap());
            bail!("refused")
        },
    )
    .0
    .unwrap();
    assert_eq!(passwords, ["secret", ""]);
}

#[test]
fn untested_settings_can_be_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    let (result, output) = answer_with(&path, "h\n\n\nn\n\n\n1\n\n\n", &mut |_| bail!("offline"));
    result.unwrap();
    assert!(output.contains("pesto --test-config"), "{output}");
    assert_eq!(load(&path).server.host.as_deref(), Some("h"));
}

#[test]
fn a_pasted_url_is_reduced_to_host_and_port() {
    let ok = |raw: &str| parse_host(raw).unwrap();
    assert_eq!(ok("news.x.com"), ("news.x.com".into(), None));
    assert_eq!(
        ok("https://news.x.com:443/a"),
        ("news.x.com".into(), Some(443))
    );
    assert_eq!(ok("news.x.com:563"), ("news.x.com".into(), Some(563)));
    assert_eq!(ok("2001:db8::1"), ("2001:db8::1".into(), None));
    for bad in [
        "",
        "https://",
        "news x",
        "user@news.x.com",
        "news.x.com:abc",
    ] {
        assert!(parse_host(bad).is_err(), "{bad}");
    }
}

#[test]
fn end_of_input_stops_without_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    for answers in ["", "h\n", "h\n\nuser\n", "h\n\n\n\n\n"] {
        let error = answer(&path, answers).0.unwrap_err().to_string();
        assert!(error.contains("input ended"), "{error}");
        assert!(!path.exists());
    }

    // An existing config survives an aborted replacement.
    std::fs::write(&path, "# mine\n").unwrap();
    answer(&path, "y\nh\n").0.unwrap_err();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# mine\n");
}

#[test]
fn replacing_keeps_a_backup_and_declining_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, "# first\n").unwrap();

    answer(&path, "\n").0.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# first\n");

    answer(&path, &format!("yes\n{SHORTEST}")).0.unwrap();
    std::fs::write(&path, "# second\n").unwrap();
    answer(&path, &format!("y\n{SHORTEST}")).0.unwrap();

    let backup = |name| std::fs::read_to_string(tmp.path().join(name)).unwrap();
    assert_eq!(backup("config.toml.bak"), "# first\n");
    assert_eq!(backup("config.toml.bak1"), "# second\n");
    assert_eq!(load(&path).server.host.as_deref(), Some("h"));
}

#[cfg(unix)]
#[test]
fn config_and_backup_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, "").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o664)).unwrap();

    answer(&path, &format!("y\n{SHORTEST}")).0.unwrap();

    for name in ["config.toml", "config.toml.bak"] {
        let mode = std::fs::metadata(tmp.path().join(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
}
