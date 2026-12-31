use super::*;
use std::path::PathBuf;

/// Run the wizard on `answers`, one per line, with no extraction tool found.
fn answer(path: &Path, answers: &str, check: Check<'_>) -> (Result<()>, String) {
    let mut output = Vec::new();
    let result = run_at(
        path,
        &mut Prompter::scripted("penne", answers.as_bytes(), &mut output),
        check,
        Some(Path::new("/home/me")),
        |_| false,
    );
    (result, String::from_utf8(output).unwrap())
}

fn load(path: &Path) -> config::Config {
    let toml = std::fs::read_to_string(path).unwrap();
    RawConfig::parse(&toml).unwrap().resolve().unwrap()
}

#[test]
fn defaults_produce_a_loadable_private_config() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("penne").join("config.toml");
    let (result, output) = answer(
        &path,
        "news.example.com\n\nuser\np\"a\\ss\n\n\n\n",
        &mut |_| Ok(()),
    );
    result.unwrap();
    assert!(!output.contains("a\\ss"), "{output}");
    assert!(output.contains("Missing: unrar") && output.contains("Missing: 7z"));

    let config = load(&path);
    let server = &config.server_tiers[0].members[0];
    assert_eq!((server.port, server.ssl), (563, true));
    assert_eq!(server.connections, config::DEFAULT_CONNECTIONS);
    assert_eq!(server.password.as_deref(), Some("p\"a\\ss"));
    assert_eq!(config.download_dir, PathBuf::from("./downloads"));
    assert_eq!(config.mode, ProcessingMode::Unpack);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn no_means_no_and_unusable_answers_are_asked_again() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    let (result, output) = answer(
        &path,
        "nntps://h/\n0\n8119\nno\n\nmany\n0\n20\n~/usenet\nall\nRepair\n",
        &mut |_| Ok(()),
    );
    result.unwrap();
    let config = load(&path);
    let server = &config.server_tiers[0].members[0];
    assert_eq!(server.host, "h");
    assert_eq!((server.port, server.ssl), (8119, false));
    assert_eq!((server.connections, &server.username), (20, &None));
    assert_eq!(config.download_dir, Path::new("/home/me").join("usenet"));
    assert_eq!(config.mode, ProcessingMode::Repair);
    // Nothing is extracted in this mode, so no tool is missed.
    assert!(!output.contains("Missing"), "{output}");
}

#[test]
fn a_failed_test_can_be_corrected_or_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    let mut check = |server: &pesto::config::ServerEntry| {
        anyhow::ensure!(server.password.as_deref() == Some("right"), "refused");
        Ok(())
    };
    let (result, output) = answer(&path, "h\n\nme\nwrong\n\n\n\n\nright\n\n\n\n", &mut check);
    result.unwrap();
    assert!(output.contains("Failed: refused") && output.contains("OK: logged in"));
    assert!(!output.contains("not confirmed"));

    let (result, output) = answer(&path, "y\nh\n\nme\nwrong\nn\n\n\n\n", &mut check);
    result.unwrap();
    assert!(output.contains("not confirmed"), "{output}");
    assert!(tmp.path().join("config.toml.bak").exists());
}

#[test]
fn end_of_input_stops_without_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.toml");
    for answers in ["", "h\n\n\n\n"] {
        let error = answer(&path, answers, &mut |_| Ok(())).0.unwrap_err();
        assert!(error.to_string().contains("`penne --config`"), "{error}");
        assert!(!path.exists());
    }
}

#[test]
fn only_a_leading_home_is_expanded() {
    let home = Some(Path::new("/home/me"));
    let ok = |raw| expand_home(raw, home).unwrap();
    assert_eq!(ok("~"), "/home/me");
    assert_eq!(ok("/data/~/x"), "/data/~/x");
    assert_eq!(ok("~other/x"), "~other/x");
    assert!(expand_home("~/x", None).is_err());
}
