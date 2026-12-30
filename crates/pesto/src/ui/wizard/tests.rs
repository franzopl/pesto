use super::*;

/// Run the wizard on `answers` (one per line); returns its result and output.
fn answer(path: &Path, answers: &str) -> (Result<()>, String) {
    let mut output = Vec::new();
    let result = run_at(
        path,
        &mut Prompter {
            input: answers.as_bytes(),
            output: &mut output,
            hide_secrets: false,
        },
    );
    (result, String::from_utf8(output).unwrap())
}

fn load(path: &Path) -> FileConfig {
    FileConfig::load(path).unwrap()
}

#[test]
fn defaults_produce_a_loadable_config() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("pesto").join("config.toml");
    answer(&path, "news.example.com\n\n\n\nuser\np\"a\\ss\n\n\n\n\n\n")
        .0
        .unwrap();

    let config = load(&path);
    assert_eq!(config.server.host.as_deref(), Some("news.example.com"));
    assert_eq!(config.server.port, Some(563));
    assert_eq!(config.server.ssl, Some(true));
    assert_eq!(config.server.connections, Some(10));
    assert_eq!(config.auth.password.as_deref(), Some("p\"a\\ss"));
    assert_eq!(config.posting.groups.unwrap(), ["alt.binaries.test"]);
    assert_eq!(config.posting.par2, Some(10));
    assert_eq!(config.output.nfo, Some(true));
}

#[test]
fn spelled_out_yes_and_no_are_understood() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    // Port 8119 so the TLS default is yes and "no" has to override it.
    answer(&path, "h\n8119\nno\n\n\n\n\n\n\nYES\n").0.unwrap();
    let config = load(&path);
    assert_eq!(config.server.ssl, Some(false));
    assert_eq!(config.output.nfo, Some(true));
}

#[test]
fn unusable_answers_are_asked_again() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    let (result, output) = answer(
        &path,
        "\nh\nabc\n0\n70000\n8563\nmaybe\ny\nten\n0\n20\n\n,\na.b c.d\na.b, c.d\ny\n\n200\n15%\n\nn\n",
    );
    result.unwrap();
    let config = load(&path);
    assert_eq!(config.server.port, Some(8563));
    assert_eq!(config.server.connections, Some(20));
    assert_eq!(config.posting.groups.as_deref().unwrap(), ["a.b+c.d"]);
    assert_eq!(config.posting.par2, Some(15));
    assert_eq!(config.output.nfo, Some(false));
    assert_eq!(output.matches("between 1 and 65535").count(), 3);
}

#[test]
fn the_plaintext_port_defaults_to_no_tls() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    answer(&path, "h\n119\n\n\n\n\n\n\n\n\n").0.unwrap();
    assert_eq!(load(&path).server.ssl, Some(false));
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
    for answers in ["", "h\n", "h\n\n\n\nuser\n"] {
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

    let rest = "h\n\n\n\n\n\n\n\n\n\n";
    answer(&path, &format!("yes\n{rest}")).0.unwrap();
    std::fs::write(&path, "# second\n").unwrap();
    answer(&path, &format!("y\n{rest}")).0.unwrap();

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

    answer(&path, "y\nh\n\n\n\n\n\n\n\n\n\n").0.unwrap();

    for name in ["config.toml", "config.toml.bak"] {
        let mode = std::fs::metadata(tmp.path().join(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
}
