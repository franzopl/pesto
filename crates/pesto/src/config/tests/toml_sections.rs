use crate::config::*;

#[test]
fn toml_server_section_is_parsed() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "news.example.com"
        port = 119
        ssl = false
        connections = 8
        retry_delay = 5
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(
        file,
        Overrides {
            groups: Some(vec!["alt.test".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(cfg.host, "news.example.com");
    assert_eq!(cfg.port, 119);
    assert!(!cfg.ssl);
    assert_eq!(cfg.connections, 8);
    assert_eq!(cfg.retry_delay, 5);
}

#[test]
fn toml_auth_section_sets_credentials() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [auth]
        username = "test-user"
        password = "test-password"
        [posting]
        groups = ["alt.test"]
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(file, Overrides::default()).unwrap();
    assert_eq!(cfg.username.as_deref(), Some("test-user"));
    assert_eq!(cfg.password.as_deref(), Some("test-password"));
}

#[test]
fn toml_posting_section_sets_all_fields() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [posting]
        groups = ["alt.test"]
        from = "Bot <bot@example.com>"
        article_size = 500000
        line_length = 64
        retries = 5
        par2 = 20
        obfuscate = "full"
        date = "now"
        no_archive = true
        message_id_domain = "example.com"
        upload_rate = "10 MiB/s"
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(file, Overrides::default()).unwrap();
    assert_eq!(cfg.from, "Bot <bot@example.com>");
    assert_eq!(cfg.article_size, 500_000);
    assert_eq!(cfg.line_length, 64);
    assert_eq!(cfg.retries, 5);
    assert_eq!(cfg.par2, 20);
    assert_eq!(cfg.obfuscate, ObfuscateMode::Full);
    assert_eq!(cfg.date.as_deref(), Some("now"));
    assert!(cfg.no_archive);
    assert_eq!(cfg.message_id_domain.as_deref(), Some("example.com"));
    assert_eq!(cfg.upload_rate, 10 * 1024 * 1024);
}

#[test]
fn toml_posting_section_sets_par2_compute() {
    let toml = r#"
        [posting]
        groups = ["alt.test"]
        threads = 4
        simd = "SSSE3"
        "#;
    let resolve = |overrides| Config::resolve(toml::from_str(toml).unwrap(), overrides).unwrap();
    let dry_run = || Overrides {
        dry_run: Some(true),
        ..Default::default()
    };
    let cfg = resolve(dry_run());
    assert_eq!(cfg.threads, 4);
    assert_eq!(cfg.simd, parmesan::SimdPath::Ssse3);

    let cfg = resolve(Overrides {
        threads: Some(0),
        simd: Some(parmesan::SimdPath::Scalar),
        ..dry_run()
    });
    assert_eq!(cfg.threads, 0);
    assert_eq!(cfg.simd, parmesan::SimdPath::Scalar);
}

#[test]
fn par2_slice_size_resolves_auto_article_and_bytes() {
    let resolve = |toml: &str, overrides: Overrides| {
        let file: FileConfig = toml::from_str(toml).unwrap();
        Config::resolve(
            file,
            Overrides {
                dry_run: Some(true),
                article_size: Some(500_000),
                ..overrides
            },
        )
        .unwrap()
    };
    let posting = |line: &str| format!("[posting]\ngroups = [\"alt.test\"]\n{line}\n");

    let cfg = resolve(&posting(""), Overrides::default());
    assert_eq!(cfg.par2_slice_size, None);
    assert_eq!(cfg.par2_effort, DEFAULT_PAR2_EFFORT);

    let cfg = resolve(
        &posting("par2_slice_size = \"article\""),
        Overrides::default(),
    );
    assert_eq!(cfg.par2_slice_size, Some(500_000));

    let cfg = resolve(
        &posting("par2_slice_size = \"4 MiB\""),
        Overrides::default(),
    );
    assert_eq!(cfg.par2_slice_size, Some(4 * 1024 * 1024));

    let cfg = resolve(
        &posting("par2_slice_size = \"4 MiB\"\npar2_effort = 2.5"),
        Overrides {
            par2_slice_size: Some(Par2SliceSize::Auto),
            ..Default::default()
        },
    );
    assert_eq!(cfg.par2_slice_size, None);
    assert_eq!(cfg.par2_effort, 2.5);

    let cfg = resolve(
        &posting("par2_effort = 2.5"),
        Overrides {
            par2_effort: Some(0.5),
            ..Default::default()
        },
    );
    assert_eq!(cfg.par2_effort, 0.5);
}

#[test]
fn par2_slice_size_parses_names_and_sizes() {
    assert_eq!(
        "AUTO".parse::<Par2SliceSize>().unwrap(),
        Par2SliceSize::Auto
    );
    assert_eq!(
        " article ".parse::<Par2SliceSize>().unwrap(),
        Par2SliceSize::Article
    );
    assert_eq!(
        "768000".parse::<Par2SliceSize>().unwrap(),
        Par2SliceSize::Bytes(768_000)
    );
    for bad in ["0", "big", "-1"] {
        assert!(bad.parse::<Par2SliceSize>().is_err(), "{bad}");
    }
}

#[test]
fn article_size_parses_bytes_and_units() {
    for (text, bytes) in [
        ("768000", 768_000),
        ("750K", 768_000),
        ("3M", 3 * 1024 * 1024),
        ("3mb", 3 * 1024 * 1024),
        (" 3 MiB ", 3 * 1024 * 1024),
        ("1.5M", 1_572_864),
    ] {
        assert_eq!(parse_article_size(text).unwrap(), bytes, "{text}");
    }
    for bad in ["", "0", "0.1", "-1", "big", "3X", "3M/s", "3Mbps"] {
        assert!(parse_article_size(bad).is_err(), "{bad}");
    }
}

#[test]
fn toml_article_size_accepts_an_integer_or_a_string() {
    let parse = |value: &str| {
        toml::from_str::<FileConfig>(&format!("[posting]\narticle_size = {value}\n"))
            .map(|file| file.posting.article_size)
    };
    assert_eq!(parse("3000000").unwrap(), Some(3_000_000));
    assert_eq!(parse("\"3 MiB\"").unwrap(), Some(3 * 1024 * 1024));
    assert_eq!(
        toml::from_str::<FileConfig>("[posting]\n")
            .unwrap()
            .posting
            .article_size,
        None
    );
    for bad in ["0", "-1", "1.5", "\"big\"", "true"] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn par2_effort_must_be_positive() {
    for effort in ["0.0", "-1.0", "nan", "inf"] {
        let file: FileConfig = toml::from_str(&format!(
            "[posting]\ngroups = [\"alt.test\"]\npar2_effort = {effort}\n"
        ))
        .unwrap();
        let overrides = Overrides {
            dry_run: Some(true),
            ..Default::default()
        };
        let err = Config::resolve(file, overrides).unwrap_err().to_string();
        assert!(err.contains("par2_effort"), "{effort}: {err}");
    }
}

#[test]
fn toml_posting_section_rejects_an_unknown_simd_backend() {
    let file: FileConfig = toml::from_str(
        r#"
        [posting]
        groups = ["alt.test"]
        simd = "avx9000"
        "#,
    )
    .unwrap();
    let overrides = Overrides {
        dry_run: Some(true),
        ..Default::default()
    };
    let err = Config::resolve(file, overrides).unwrap_err().to_string();
    assert!(err.contains("posting.simd"), "{err}");
}

#[test]
fn toml_output_section_sets_fields() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [posting]
        groups = ["alt.test"]
        [output]
        nzb_title = "My Release"
        nzb_category = "TV > HD"
        nzb_tags = ["hd", "2024", "dts"]
        nzb_dir = "/tmp/nzb"
        history = false
        resume = true
        post_hook = "notify.sh"
        nfo = true
        no_hooks = true
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(file, Overrides::default()).unwrap();
    assert_eq!(cfg.nzb_title.as_deref(), Some("My Release"));
    assert_eq!(cfg.nzb_category.as_deref(), Some("TV > HD"));
    assert_eq!(cfg.nzb_tags, vec!["hd", "2024", "dts"]);
    assert_eq!(cfg.nzb_dir.as_deref(), Some("/tmp/nzb"));
    assert!(!cfg.history);
    assert!(cfg.resume);
    assert_eq!(cfg.post_hooks, vec!["notify.sh"]);
    assert!(cfg.nfo);
    assert!(cfg.no_hooks, "output.no_hooks = true should be honored");
}

#[test]
fn toml_deprecated_nzb_name_still_works() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [posting]
        groups = ["alt.test"]
        [output]
        nzb_name = "My Release"
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(file, Overrides::default()).unwrap();
    assert_eq!(cfg.nzb_title.as_deref(), Some("My Release"));
}

#[test]
fn toml_nzb_title_takes_precedence_over_deprecated_nzb_name() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [posting]
        groups = ["alt.test"]
        [output]
        nzb_title = "New Name"
        nzb_name = "Old Name"
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(file, Overrides::default()).unwrap();
    assert_eq!(cfg.nzb_title.as_deref(), Some("New Name"));
}

#[test]
fn cli_nzb_title_takes_precedence_over_toml_deprecated_nzb_name() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [posting]
        groups = ["alt.test"]
        [output]
        nzb_name = "From File"
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(
        file,
        Overrides {
            nzb_title: Some("From CLI".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(cfg.nzb_title.as_deref(), Some("From CLI"));
}

#[test]
fn toml_compression_section_sets_format() {
    let file: FileConfig = toml::from_str(
        "[server]\nhost = \"h\"\n[posting]\ngroups = [\"a\"]\n[compression]\nformat = \"rar\"\n",
    )
    .unwrap();
    let cfg = Config::resolve(file, Overrides::default()).unwrap();
    assert_eq!(cfg.compress_format.as_deref(), Some("rar"));
}

#[test]
fn compression_level_defaults_to_store_and_is_bounded() {
    let parse = |section: &str| {
        let file: FileConfig = toml::from_str(&format!(
            "[server]\nhost = \"h\"\n[posting]\ngroups = [\"a\"]\n[compression]\n{section}"
        ))
        .unwrap();
        Config::resolve(file, Overrides::default())
    };
    assert_eq!(parse("format = \"7z\"\n").unwrap().compress_level, 0);
    assert_eq!(parse("level = 7\n").unwrap().compress_level, 7);
    let err = parse("level = 12\n").unwrap_err();
    assert!(err.to_string().contains("0-9"), "{err}");
    // The CLI flag wins over the file.
    let file: FileConfig = toml::from_str(
        "[server]\nhost = \"h\"\n[posting]\ngroups = [\"a\"]\n[compression]\nlevel = 7\n",
    )
    .unwrap();
    let cfg = Config::resolve(
        file,
        Overrides {
            compress_level: Some(3),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(cfg.compress_level, 3);
}

#[test]
fn toml_notify_section_sets_webhook_and_ntfy() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [posting]
        groups = ["alt.test"]
        [notify]
        webhook_url = "https://discord.com/api/webhooks/x"
        ntfy_topic = "my-alerts"
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(file, Overrides::default()).unwrap();
    assert_eq!(
        cfg.notify_webhook.as_deref(),
        Some("https://discord.com/api/webhooks/x")
    );
    assert_eq!(cfg.notify_ntfy.as_deref(), Some("my-alerts"));
}

#[test]
fn toml_unknown_field_is_rejected() {
    let result: Result<FileConfig, _> =
        toml::from_str("[server]\nhost = \"h\"\nunknown_key = true\n");
    assert!(
        result.is_err(),
        "deny_unknown_fields should reject unknown keys"
    );
}

#[test]
fn cli_nzb_tags_replace_file_tags() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [posting]
        groups = ["alt.test"]
        [output]
        nzb_tags = ["file-a", "file-b"]
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(
        file,
        Overrides {
            nzb_tags: vec!["cli-only".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(cfg.nzb_tags, vec!["cli-only"]);
}

#[test]
fn file_nzb_tags_used_when_cli_absent() {
    let file: FileConfig = toml::from_str(
        r#"
        [server]
        host = "h"
        [posting]
        groups = ["alt.test"]
        [output]
        nzb_tags = ["config-a", "config-b"]
        "#,
    )
    .unwrap();
    let cfg = Config::resolve(file, Overrides::default()).unwrap();
    assert_eq!(cfg.nzb_tags, vec!["config-a", "config-b"]);
}
