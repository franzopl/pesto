# Changelog — pesto

All notable changes to `pesto` are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

`pesto` is versioned, published, and released independently of the rest of
the workspace — see [`RELEASING.md`](RELEASING.md). Entries here cover the
`pesto` binary/library only; `penne` and `parmesan` keep their own
changelogs (`crates/penne/CHANGELOG.md`, `crates/parmesan/CHANGELOG.md`).

---

## [Unreleased]

## [0.13.0] — 2026-12-31

### Added
- `pesto --test-config` logs in to every configured server and checks that the account may post, without posting. It also lists the hooks that will run and missing tools, and exits non-zero when a server fails.
- The `pesto --config` wizard runs the same test before saving. When it fails, the settings can be corrected, with the previous answers as defaults, or kept untested.
- The wizard asks whether posts should be indexable (`obfuscate = "none"`) or obfuscated (`obfuscate = "article"`), and ends with a summary of the server, hooks and missing tools.

### Changed
- The wizard asks fewer questions. `From` and the PAR2 percentage keep their defaults and can be edited in `config.toml`, TLS is only asked for ports other than 563, 443 and 119, and cross-posting is typed as `group.a+group.b`.
- The default number of connections is 10 (was 4, while the wizard suggested 10). Set `connections` if your provider allows fewer.
- A run stops at once, with a single reason, when every server refuses the login or posting. Before, each article went through all its retries and was reported separately. Connection-limit errors are still retried.
- `--obfuscate=article` is now a supported mode, listed in `--help`. It changes the yEnc name in every article, so indexers that assemble files by yEnc name, which works under `full`, have nothing to group by.
- A bare `--obfuscate` now means `article` instead of `full`. Pass `--obfuscate=full` for the previous behavior; `obfuscate = "full"` in `config.toml` is unaffected.
- `--obfuscate=article` with `--compress` gives the archive a random name in the `.nzb` and in PAR2, as `light` does, instead of the release name. Payload names are restored on extraction.
- `--config <PATH>` pointing to a file other than the default one no longer runs the scripts in `~/.config/pesto/hooks/` and `~/.config/pesto/pre-hooks/`, so a test run cannot reach the indexers set up there. Set `no_hooks = false` under `[output]` in that file to run them. `--pre-hook`, `--post-hook` and their config values are unaffected.

### Fixed
- Cancelling the upload of a file larger than 8 MiB could stall until a second Ctrl-C or the forced-stop deadline, because the task reading ahead was never released.
- Disabled scripts in `~/.config/pesto/pre-hooks/` (`.bak`, `.old`, `.off`, `.disabled`) no longer run, as was already the case for `hooks/`.
- The `pesto --config` wizard checks each answer and asks again instead of writing a config that does not load, such as `port = abc`. `yes` and `no` are understood: before, `no` to TLS kept it on and `yes` to `.nfo` turned it off. A pasted URL is reduced to its hostname, and port 119 defaults to no TLS.
- The wizard stops when its input is closed (`docker run` without `-it`, Ctrl-D) instead of repeating the question forever or accepting the remaining defaults.
- The wizard no longer shows the password while it is typed, writes `config.toml` readable only by the current user (mode 0600 on Unix), and keeps the replaced config as `config.toml.bak`. Existing files keep their permissions until rewritten: `chmod 600 ~/.config/pesto/config.toml`.
- Random names are now 24–40 characters long (was 10–30). NZBGet kept shorter names instead of the real one from the `.nzb`, so in the obfuscated modes a file whose first article was missing often could not be repaired despite enough PAR2 data. `light` is not covered: its `.nzb` carries the random name.
- Two uploads of the same release name within one second no longer replace the first upload's `.nzb` with the second's. Overwriting an existing `--out` file also no longer changes the archived copy of the earlier upload.
- `--nzb-title` documentation: SABnzbd ignores the title and names the job after the `.nzb` file.
- `pesto::yenc::decode_part` reads the `=ypart` line and `pcrc32=` of single-article files instead of decoding `=ypart` as data. Affects library users such as `penne`; posting is unchanged.

## [0.12.2] — 2026-12-24

### Added
- `--article-size` and `posting.article_size` accept units, such as `750K`, `3M` or `"3 MiB"`, as well as plain bytes. Units are powers of 1024, as in `--slice-size`. The default is still 768000 bytes.

### Changed
- An article size of 0 is now rejected with an error.

## [0.12.1] — 2026-12-19

### Added
- `--season` goes back to incomplete episodes at the end of the batch, up to two more times, before giving up on the combined NZB (#238).
- `--season --reuse-nzb` finishes a season pack without posting completed episodes again: they are taken from their `.nzb` files, and only the missing episodes and the season PAR2 are posted (#238).

### Fixed
- `--season --out <FILE>` gave every episode the same `.nzb` and `.pesto-state` path, so one episode could delete another's saved progress and a failed season left a single episode's NZB under the pack's name. `--out` (and `output.nzb`) now applies only to the combined NZB; episodes get their own files.
- `--cleanup` and `--cleanup-to` with `--season` removed each episode before the season PAR2 was computed, so the pack was written without it. Sources are now cleaned up only after the pack is written, and all are kept if it fails.
- `--cleanup` and `--cleanup-to` no longer delete or move sources under `--dry-run` or `--par2-only`, where nothing was uploaded.

## [0.12.0] — 2026-11-30

### Added
- `--compress-level <0-9>` / `compression.level`: opt-in real compression for archives pesto builds (default 0 = store). 7z/zip use `-mx=<level>`, RAR `-m0`…`-m5`; the `.nzb` tag becomes `archive:<fmt>-compressed`, a warning is printed for video/audio inputs, and `--resume` never reuses an archive built at another level (#229, part B).
- `.nzb` output declares the payload packaging as `<meta type="tag">archive:…</meta>`: `archive:<7z|zip|rar>-store` when pesto created the archive, `archive:none` for loose files, `archive:mixed` for season packs packaged differently (#229). Covers the CLI, `--season` packs and the library `run_upload` path.
- Archives pesto did not create are inspected from local disk before posting (headers only): `archive:<fmt>-store`, `archive:<fmt>-compressed`, or `archive:<fmt>` when encrypted headers hide the mode; unreadable archives get no tag (#229, part A).
- `pesto::archive`: RAR4/RAR5 header parsers, 7z metadata limits and `probe_volumes`, shared with penne. New dependency: `sevenz-rust2` (already used by penne).

### Changed
- Library: `Config` gained `compress_level` and `RunFingerprint` gained `compress_level` (serde default 0, so older `--resume` state still loads). Code that builds `Config` with a struct literal must set the new field.

### Fixed

- Building from source no longer fails at dependency fetch. `bdinfo-rs-core`
  1.0.1 now comes from crates.io instead of the `agentjp/bdinfo-rs` git
  repository, which is gone. The crates.io release was published from the
  same commit the lockfile pinned, so the code is unchanged (#226).

## [0.11.0] — 2026-11-03

### Added

- PAR2 sets for files with non-ASCII names now carry a Unicode Filename
  (`UniFileN`) packet next to the File Description, as ParPar does. This
  includes the season-wide set built by `--season`.
- `threads` and `simd` can now be set under `[posting]` in the config file, as
  well as with `--threads` and `--simd` (#218).
- `--slice-size article` (`par2_slice_size = "article"`) uses one PAR2 slice
  per article, so the `par2` percentage repairs that share of lost articles
  however they are scattered. `--par2-effort` (`par2_effort`) scales the CPU
  budget of automatic slicing. `--slice-size` can also be set in the config
  file now, as `par2_slice_size` (#217).

### Changed

- The automatic PAR2 thread count is capped at 16 and never exceeds the CPUs
  the process may use (CPU affinity and cgroup quotas). It used to start one
  thread per physical core of the host: 64 on a shared 64-core seedbox, where
  they encoded no faster than 16 but used twice the CPU. An explicit
  `--threads` is not capped. The PAR2 progress event and the memory reserve
  now use the same count, including an explicit `--threads` (#218).
- Automatic PAR2 slices are now a whole multiple of the article size, so a
  lost article costs exactly one recovery block instead of often two.
  Releases up to about 2.4 GiB get one slice per article: with 10 % PAR2 they
  survive 10 % of scattered lost articles, up from 4 to 8 %, and smaller ones
  encode faster. Larger releases keep about 2000 slices and the same CPU cost,
  and survive slightly more scattered loss than before. Sets of mostly
  sub-article files keep the old geometry. Recovery data stays at the `par2`
  percentage. See `docs/par2-geometry.md` (#217).
- `--resume` discards state recorded by an older version when PAR2 is
  enabled, since this version builds different PAR2 volumes for the same
  config. `RunFingerprint::par2_file_id_order` and `PAR2_FILE_ID_ORDER` are
  renamed `par2_layout` and `PAR2_LAYOUT`. `RunFingerprint` gained
  `par2_effort` and no longer implements `Eq` (#217).
- File and folder names with non-ASCII characters (accents, `ç`, CJK, …) are
  now posted unchanged as UTF-8 in the Subject, yEnc `name=`, `.nzb` and PAR2
  File Description, matching nyuu, ngPost and ParPar. They were previously
  rejected unless the upload used `--compress`. No Unicode normalization is
  applied. NZBGet decodes PAR2 names as Latin-1 and can restore them garbled;
  SABnzbd restores them correctly (#209).
- A compressed upload whose source name is non-ASCII now keeps that name for
  the archive (`Lição.7z`) instead of falling back to `archive.7z`. The
  `pesto::compress::portable_archive_stem` function was removed (#209).

### Fixed

- Under `full`, `article` and `full-shared`, an obfuscated recovery volume's
  yEnc name keeps its `.volNNN+NNN.par2` suffix instead of only `.par2`.
  NZBGet otherwise renamed every volume to `+01` and counted one recovery
  block per volume, so a repair needing more blocks than there were volumes
  failed without fetching them. A `--check` repost under `article` also keeps
  the suffix now.
- Multi-file PAR2 sets (per-run and `--season`) now list and order files by
  File ID as the PAR2 spec, par2cmdline and ParPar do, so they match ParPar
  byte for byte. `--resume` discards state recorded by an older version when
  PAR2 is enabled, instead of reusing PAR2 volumes built with the old order
  (#212).
- The retry command printed for `--resume` used `--par2-slice-size`,
  `--par2-slice-count` and `--par2-recovery-count`, which do not exist. It now
  prints `--slice-size`, `--slice-count` and `--recovery-count`, and
  `--par2-effort` when it is not the default.
- An invalid `--slice-size` value is now rejected. It used to be silently
  ignored, leaving the slice size automatic.

## [0.10.6] — 2026-10-27

### Fixed

- `--season` no longer gets OOM-killed under a cgroup memory limit in the
  season-wide PAR2 step. The step now sizes its passes against the headroom
  left after what the process already holds (resident set at that point,
  after returning free allocator pages to the OS on glibc), instead of
  against the whole ceiling (#205).
- Under a cgroup, host-RAM or `--memory-limit` ceiling, the automatic PAR2
  budget now leaves room for the encoder's flush queue, including its 256 MiB
  floor, as the `RLIMIT_AS` path already did. This can add passes on tightly
  limited hosts. An explicit `--par2-memory-limit` is validated as before
  (#205).

## [0.10.5] — 2026-10-19

### Added

- Linux ARM64 release artifact `pesto-linux-aarch64`, built natively against
  Debian 12 / glibc 2.36 and validated with the full package test suite (#199).
- Repeatable `--exclude <GLOB>` and `--no-exclude`, with root-level TOML
  `exclude` and `no_exclude` keys. Exclusions prune discovered directories,
  warn for skipped entries, and reject an empty upload. Explicit file arguments
  bypass exclusions. CLI custom patterns replace the config's custom list.
- Root-level TOML `ext` extension allowlist, overridden by CLI `--ext`.
  Extension matching is case-insensitive; an empty list allows all extensions.
  The resolved allowlist also applies to library uploads used by UpaPasta.

### Fixed

- The Linux installer and `--update` select assets by CPU architecture as well
  as libc, and reject unpublished combinations instead of downloading x86_64
  binaries on ARM64 or other unsupported platforms (#199).
- Flush recovery-volume writes before reopening or posting PAR2 files, including
  season-wide sets, to prevent silently truncated recovery data (#200).
- Split `--each`, `--season` and `--watch` uploads keep path exclusion globs
  relative to the original discovery root instead of each child directory.
- Season-wide PAR2 uploads bypass the source extension allowlist so a filter
  such as `ext = ["mkv"]` cannot discard generated `.par2` volumes.

### Changed

- Directory discovery now skips common macOS, Windows, Synology and FUSE
  metadata by default (#194). Other hidden files, including `.courseid`, remain
  eligible. `--no-exclude` restores discovery without exclusions while leaving
  any extension allowlist active.

## [0.10.4] — 2026-09-12

### Fixed
- **`--season`/`--each` kept the media extension in `PESTO_NAME`.** Batch entries used the raw filename (`Show.S01E01.mkv`), while a single-file upload already stripped known extensions. Indexer pre-hooks that exact-match a Newznab search then queried `….mkv` and missed the existing release (stored without the extension). `--season`/`--each`/`--watch` now share the same `release_label` helper as the single-file path.

### Added

- Docker image and Compose example for `pesto --watch` as a long-lived
  daemon (`Dockerfile`, `docker/compose.yaml`). Each `pesto-v*` tag also
  publishes `ghcr.io/franzopl/pesto:<semver>` from the linux-gnu release
  artifact. See #185.

### Changed

- The `pesto-linux-x86_64` GitHub Release artifact is built on Ubuntu 22.04
  (glibc 2.35) so it runs on Debian 12 and inside the Docker image. Musl
  and Windows artifacts are unchanged.

## [0.10.3] — 2026-09-05

### Changed

- Verbose output now reports the effective PAR2 scratch directory when it is
  created, summarizes the files materialised there, and confirms its removal.
  Scratch creation/write errors include the affected path, while cleanup
  failures are warned instead of being silently discarded. Documentation now
  clarifies that recovery is computed in RAM before the short-lived directory
  appears. Fixes #183.

## [0.10.2] — 2026-09-02

### Fixed

- Restored `--obfuscate=light`'s shareable Subject contract: generated NZBs
  now mirror the wire Subject. For compressed uploads, the random archive stem
  is reused by the wire, NZB, and PAR2 FileDesc, so one opaque token plus the
  archive password is sufficient to locate and identify the release.

## [0.10.1] — 2026-09-01

### Added

- JSON progress now emits `aborted` when an interrupt escalates to an immediate
  I/O abort, before the terminal `finished` event.

### Changed

- Ctrl-C and SIGTERM now use a two-stage shutdown: the first signal drains
  in-flight articles gracefully, while a second signal or a 10-second deadline
  drops active NNTP connections and saves resumable progress immediately.
- Interrupted uploads now retain a partial NZB for confirmed articles alongside
  their `.pesto-state`, even when `--resume` was not set for that run.

### Fixed

- A second Ctrl-C/SIGTERM is no longer swallowed after graceful shutdown has
  started, preventing a stalled NNTP command from keeping a process alive until
  its normal command timeout.

## [0.10.0] — 2026-09-01

### Added

- Added centralized, testable wire contracts for `none`, `light`,
  `full-shared`, `full`, and the hidden experimental `article` mode. The old
  `paranoid` value remains accepted as an alias.
- Unhid the `article` (legacy `paranoid`) obfuscation mode as a public experimental mode.
- Resume and version-2 spool records now persist the exact Subject, yEnc name,
  From, and Date identity used by each obfuscated article.

### Changed

- Message-ID local parts are now opaque 128-bit random values without the old
  timestamp/counter grammar. Existing NZBs and Message-IDs remain readable.
- Obfuscation no longer implicitly enables randomized Date headers. Date is
  omitted by default; explicit `random` remains temporarily accepted with a
  deprecation warning.
- `full` mode has been redefined to use independent Subject and From headers per
  article, while keeping the yEnc `name=` stable per physical file. This provides
  strong header fragmentation while remaining compatible with NZBGet PAR2 cleanup.
- Recovery volumes under `full` mode now retain the `.par2` extension in their
  opaque yEnc names so clients can properly classify and remove them after repair.
- Generated NZB subjects and PAR2 FileDesc packets now consistently use one
  validated canonical client path, including nested directories.
- `full` and `article` no longer post the standalone PAR2 index. Recovery
  volumes retain Main, FileDesc, and IFSC packets and work without the index;
  discovery modes retain the conventional index.
- Release-wide Subject file counters are rejected in `full` and `article`
  because they contradict those modes' correlation contract.

### Compatibility

- Legacy obfuscated resume state without persisted wire identities is rejected
  rather than silently splitting a file across identities. Legacy spool
  entries are re-encoded. Existing NZBs require no migration.
- SABnzbd 5.1.1 passes the documented `article` raw-file, 7z extraction,
  nested UTF-8 path, per-segment identity, volume-only PAR2 repair, and
  FileDesc rename gates. `article` remains hidden until NZBGet passes the same
  end-to-end matrix.
- `header-fragmented` is now accepted as a configuration alias for `full`.

### Fixed

- Compressed obfuscated uploads no longer expose their random local scratch
  archive name in the NZB Subject or PAR2 FileDesc. Clients now consistently
  receive the canonical archive name while NNTP headers remain obfuscated.
- Resolved a 7z compression issue where the staging prefix was included in the archive
  by converting inputs to absolute paths before invoking 7z.

## [0.9.1] — 2026-08-25

### Changed

- Streaming STAT checks, reposts, and final recovery now share the strict
  `--connections` budget. The check pool is capped at one fewer than the total
  so at least one posting connection remains available; checking with only one
  total connection is rejected.
- Resume state now records confirmed and no-check segments. `--resume --check`
  rechecks unconfirmed and legacy-state Message-IDs with STAT before deciding
  whether another POST is necessary.
- Combined `--season` NZBs are now written only when every episode is complete;
  `--allow-incomplete-nzb` remains limited to individual episode NZBs.

### Fixed

- Failed STAT paths are now reported as Inconclusive instead of confirmed
  missing. Timeouts, connection/authentication failures, and unexpected server
  replies no longer trigger a duplicate repost, cannot be overridden by
  `--allow-incomplete-nzb`, and block NZB output and post-upload hooks.
- Check connections are returned to the shared pool exactly once after the
  final drain/recovery pass, preventing both temporary socket-budget overruns
  and lost pool capacity.

## [0.9.0] — 2026-08-24

### Changed

- `--tmdb`, `--imdb`, `--tvdb`, and `--mal` now emit conventional repeated
  NZB `<meta type="tag">` values (`tmdb:<kind>:<id>`, `imdb:<id>`,
  `tvdb:<kind>:<id>`, and `mal:<id>`) instead of undocumented custom meta
  types.

## [0.8.7] — 2026-08-24

### Added

- Native SOCKS5 proxy support for every NNTP connection via `--proxy` / `-p` and `proxy` configuration, including username/password authentication and proxy-side DNS resolution.
- Pre-upload SOCKS5 and NNTP authentication validation, an optional `--proxy-check-ip` exit-IP check, and a persistent dedicated proxy panel in terminal progress output.

## [0.8.6] — 2026-08-22

### Added

- Rich terminal progress for season PAR2 generation and recovery-volume uploads,
  including explicit reading, computing, writing, and uploading phases.
- Frequent, monotonic multi-pass PAR2 source-reading progress with pass labels.
- Compact terminal acceptance tests covering clean success, recovered POST retries,
  recovered availability checks, narrow terminals, and unresolved failures.

### Changed

- Recovered transient retries now appear as a secondary amber summary line:
  `Recovered automatically after N temporary retries`.
- Final success summaries keep the confirmation and throughput information in the
  foreground and wrap instead of truncating on narrow terminals.
- Quiet and plain output use the same final success/recovery semantics as the full
  terminal panel.

### Fixed

- `--season` no longer suppresses progress while generating or uploading PAR2
  volumes.
- Recovered 440 responses and STAT misses no longer count as permanent failures or
  leave duplicate `issues`/retry messages in the live panel.
- Terminal summaries now reserve red for unresolved failures and never claim
  articles are confirmed when availability checks are disabled.

## [0.8.5] — 2026-08-21

### Performance

- Bundled Parmesan 0.5.5: its Affine512 packed create path adds progressive
  output-tile prefetch, a register-resident six-source loop, and batched SIMD
  slice MD5. On c7i.2xlarge, `movie-1080p` create reached **553.2 MiB/s**
  against ParPar 0.4.6 at 577.8 MiB/s (**4.3% gap, practical parity**), while
  `many-small` reached **464.3 vs 234.9 MiB/s (1.98x)**.
- Posting remains ahead of Nyuu in the release-validation CPU-bound rows. On
  an i5-10400 with three repetitions and governor `performance`, movie
  post-only reached **2226.1 vs 1339.4 MiB/s (1.66x)** and `many-small`
  reached **1760.6 vs 505.6 MiB/s (3.48x)**. At 30 ms simulated latency,
  movie posting was effectively tied at 92.2 vs 92.0 MiB/s.
- Like-for-like movie two-phase end-to-end is within **6.3%** of ParPar+Nyuu
  at 0 ms and **2.1%** at 30 ms. Pesto's default streaming pipeline reached
  82.8 MiB/s at 30 ms, **1.21x** the competing two-phase pipeline.

### Changed

- Added a publishable benchmark snapshot with committed raw data, hardware
  fingerprints, competitor versions, exact reproduction command, and all nine
  official interoperability checks passing.

### Fixed

- Release binaries and crates.io installs now report the Cargo package version
  instead of `dev`, restoring `pesto --update` for release builds.
- Restored aarch64 builds after the bundled Parmesan encoder module split.

## [0.8.4] — 2026-08-21 [YANKED]

- Yanked because release binaries reported `dev`, which also disabled
  `pesto --update`. Use 0.8.5.

## [0.8.3] — 2026-08-21 [YANKED]

- Yanked because bundled Parmesan 0.5.3 did not compile on aarch64. Use 0.8.4.

## [0.8.2] — 2026-08-20

### Fixed
- **Season-mode global PAR2 no longer holds the whole recovery set in RAM (#110).** The encoder was already split into memory-budgeted read passes, but every pass's recovery slices were concatenated into one `Vec` until all volumes were written. A ~120 GB `--season` pack at `--par2 10` is ~12 GiB of recovery data — Linux overcommit allowed the allocation, then the OOM killer took the process (~17 GiB RSS) after the upload had already finished. Each pass is now appended to the volume files and dropped, matching the per-file `producer` path.

## [0.8.1] — 2026-08-20

### Performance

- **AVX2 yEnc** (nyuu `encoder_avx_base.h` style, VBMI2 `mask_expand` + `vpternlog 0xF8`) on non-hybrid CPUs. Measured ~2312 MiB/s on c7i.
- **AVX-512 BW + VBMI2** yEnc path added (available but not default — AVX2 wins on current hardware).
- **IEEE CRC-32 folded into yEnc encode**: CRC is now computed during the encode pass via `crc32fast`, eliminating a second walk over the payload.
- **encode off the POST path**: yEnc encoding now runs on a dedicated pool thread with a ready-article queue, fully decoupling CPU-bound encode from I/O-bound NNTP posting.
- One yEnc encode thread on CPUs with ≤4 cores to avoid starvation.

medialab i5-10400 post-only (0 ms): ~1050 → **1477 MiB/s** (+41%).

## [0.8.0] — 2026-08-18

### Added
- **Real pause/resume in the poster.** New public `post_pausable` (alongside `post`/`post_cancelable`) takes an
  `external_pause: Arc<AtomicBool>`; setting it suspends every posting worker at the next segment-batch boundary
  — connections stay open and are kept alive via the same `MODE READER` keepalive already used for idle time —
  and clearing it resumes immediately with no reconnect. A producer racing ahead while paused naturally blocks
  on the bounded article channel, so pause propagates to the encode side for free. New
  `ProgressEvent::Paused`/`Resumed`. This is the library-side mechanism `upapasta`'s TUI needs for its pause key;
  `upapasta` had removed its own pause UI specifically because this didn't exist yet (a "paused" state that only
  froze the stats display while the upload kept running underneath was judged dishonest).
- **`upload::run_upload` takes a new `pause: Option<Arc<AtomicBool>>` parameter**,
  threaded straight through to `poster::post_files_inner`'s `external_pause` above. Existing callers pass `None`
  for the same behavior as before; the CLI's own `season-par2` sub-upload does this, since PAR2 volumes have no
  pause UI to drive it.
- **Connections are reused across `--each`/`--season` episodes instead of reconnecting for every one.** New
  `nntp::pool::ConnectionBroker`: a long-lived set of connections checked out per episode and checked back in
  (instead of `QUIT`) when a worker finishes, kept alive between episodes by the same keepalive mechanism workers
  already use within a run. `--jobs N` shares one broker across its concurrent episodes via a semaphore, which
  also fixes those episodes independently over-opening up to `N × --connections` real sockets — usage is now
  capped at the configured budget. `--watch` and the single-file path are unaffected (no broker, exact prior
  behavior) and are a candidate for the same win as a follow-up.
- **`--tvdb-id`/`--tvdb` accepts a media kind: `movie/<id>` or `series/<id>`** (`tv/<id>` accepted as an alias
  for `series/<id>`; `:` also accepted as the separator, matching `--tmdb`'s convention). TheTVDB catalogs both
  movies and series, but the `.nfo` dereferrer link needs the right URL segment
  (`/dereferrer/movie/<id>` vs. `/dereferrer/series/<id>`) — previously hardcoded to `series`, so a movie's TVDB
  ID produced a broken link. A bare numeric ID (e.g. `81189`) is still accepted and defaults to `series`, so
  existing configs and scripts keep working unchanged. When `--nzb-category` and `--tmdb` are both unset, the
  category now also defaults to `movies`/`tv` from `--tvdb-id`'s kind, same as `--tmdb` already does.
- **The final automatic recovery pass (`check::recover_missing`) gets its own "recover" box and phase label in
  the terminal panel**, instead of leaving it to look frozen. Before this, once the streaming check queue
  drained, `CheckDone` already turned `check_active` off — so the panel had nothing to show but a static 100%
  upload bar, an idle connection grid, and a header that fell through to a mislabeled "writing PAR2" (nothing
  distinguished the recovery phase from that fallback branch). New `ProgressEvent::CheckRecoverStarted`/
  `CheckRecoverProgress` events carry a real done/total count and per-article outcome for this pass, including
  on failure — a repost or final-STAT failure inside the pass used to be completely silent (a `tracing::warn!`
  only, invisible without `-v`).
- **The `conns` line shows real check-pool activity, not just its configured size.** New
  `ProgressEvent::CheckConnectionBusy`/`CheckConnectionIdle` events (only fired while a check-pool connection is
  actually doing a STAT or repost) drive a per-connection dot row and an `X/N check` count, the same treatment
  the upload pool's own connections already got. `CheckPoolScaledUp` also keeps that count accurate once the
  upload's connections join in to help drain a backlog (`CheckCoordinatorHandle::scale_up`) — previously the
  panel kept showing the smaller pool size announced at `Started` even after it grew.
- **`ui::render::wrap()`**: word-wraps long panel status/failure text across a few lines (capped at 4, so a
  status with no natural size limit — arbitrary hook output, a long list of empty-file names — still can't grow
  the panel unbounded) instead of silently cutting it with `truncate()`'s single `…`. Dense one-line status
  messages, like the PAR2 memory-budget banner (`memory: address-space limit … | reserved for overhead … |
  PAR2 budget …/pass`), lost their back half on a normal-width terminal with no way to read the rest.

### Changed
- **Auto PAR2 geometry now uses `parmesan::ops::calculate_geometry` (#154).** The poster
  used to pick `slice_size = (articles / target) × article_size`, which cannot merge
  slices *across* files. On `many-small` (2000 × 256 KiB) that produced 1.5–3 MiB
  slices — 6–12× padding — so Reed-Solomon ran over gigabytes of zeros. Slice size
  is now chosen from file sizes (256 KiB on that corpus), with the same ≤15% padding
  shrink `parmesan create` already uses. Official e2e, 0 ms, 3 reps, 500 MiB:
  streaming **56 → 209 MiB/s** (726 → 198 MiB RSS), two-phase **55 → 191 MiB/s**
  (710 → 176 MiB RSS), both ahead of `parpar+nyuu` at 166 MiB/s / 168 MiB.
  [#144](https://github.com/franzopl/pesto/issues/144) close-out on the issue's
  own command (`--scale 0.25 --reps 5 --latencies 0,30`, governor `performance`):
  streaming **0.78s** vs parpar+nyuu **1.75s** at 0 ms (was 9.38s vs 1.73s);
  **16.29s** vs **17.20s** at 30 ms.
- **`--par2-only` / `--par2-before-upload` pre-pass and season-pack PAR2 now ingest through
  `parmesan::ops::ingest_files_with`** instead of a second file-by-file loop in the poster.
  Small files take parmesan's one-read fast path; last-slice/`is_last_of_file` bookkeeping lives
  in one place. The overlapping post+PAR2 producer path is unchanged (one disk read for articles
  and slices).
- **The final automatic recovery pass (`check::recover_missing`) now runs concurrently**, bounded by
  `Config::effective_check_connections()` — the same connection budget the streaming check itself uses — instead
  of reposting-and-verifying one stubborn article at a time. A batch near `check_recover_max`'s default of 50
  could previously take minutes strictly serially (repost + `check_delay_secs` + STAT, one article after
  another) with the upload already sitting at 100% and every connection idle.

### Fixed
- **Small-file ingest no longer calls `block_in_place` on the current-thread
  runtime.** `#[tokio::test]` (and any `current_thread` runtime) panicked in
  the five `dry_run_*` poster tests: `can call blocking only when running on
  the multi-threaded runtime`. Those files now use `tokio::fs::read`.
- **`TaskDispatcher` no longer pins articles to a stalled worker (#145).** Round-robin
  `send` used to `await` the chosen per-worker channel even when it was full, so a
  slow/erroring server (depth 4) blocked the producer and starved the fast workers.
  Offer now `try_send`s around the ring and only waits if every channel is full.
  Heterogeneous bench (`4+4` connections, mixed-folder `--scale 0.25`, governor
  `performance`): mixed 0+50 ms was **10.07s** (identical to both-slow 10.01s)
  against both-fast 0.94s; after this change the mixed case is **3.17s**.
- **Distributing PAR2 slice checksums no longer divides by zero** when the chosen
  slice is smaller than the yEnc article (the `many-small` geometry). Per-file
  slice count is `ceil(file_size / slice_size)`.
- **Connection-pool contention capped single-file posting throughput at ~0.5× nyuu, and regressed instead of
  scaling past 4 connections.** Every posting worker dequeued from one shared `mpsc::Receiver<PostTask>` behind
  a single `tokio::sync::Mutex`; at low latency, where a ~768 KB article encodes and posts in sub-millisecond
  time, dequeues happen thousands of times per second — frequent enough for that one lock to become the
  bottleneck once connection count passed ~4 (`perf stat` confirmed the mechanism directly: total instructions
  executed stayed flat across every connection count tested, while measured CPU parallelism fell as more workers
  were added, the signature of coordination overhead rather than a capacity limit). Fixed by giving each worker
  its own channel with round-robin dispatch instead, so no lock sits on the dequeue hot path. `movie-1080p`
  posting-only throughput: 618 → 1236.7 MiB/s (+100%), now ahead of nyuu instead of behind it; the
  connection-scaling curve no longer regresses. See `bench/FINDINGS.md` §5/§6 for full before/after tables.
  (issue #129)
- **A connect that got a TCP accept but stalled inside the TLS handshake hung forever, at ~0% CPU.**
  `Connection::connect` ran the TCP connect and TLS handshake before `read_timeout` was ever set on the
  connection, so neither was actually bounded by it — a peer that accepted the socket but never completed (or
  never continued) the handshake left the connecting task parked indefinitely, with the socket sitting
  `ESTABLISHED` the whole time. `read_timeout` only ever protected operations after this point. Observed in
  practice against a real provider that drops a sustained connection mid-batch and then stalls the automatic
  reconnect's handshake. (issue #108)
- **Season PAR2 generation could overflow the GF(2^16) exponent space instead of failing with an actionable
  error.** Unifying season and per-file PAR2 geometry onto one shared `par2_geometry_from_sizes` dropped the
  season path's old silent `.min(65535)` clamp on `recovery_count` without carrying over the
  `total_slices`/`recovery_count` spec-limit checks the per-file path already enforced, so an oversized season
  could exceed the PAR2 spec's block-count limits silently rather than `bail!`ing.
- **A resumed run could reuse a Message-ID recorded under posting parameters that had since changed.**
  `RunFingerprint` (the record `--resume` compares the current run's settings against before trusting saved
  segments) didn't track `--par2-slice-size`/`--par2-slice-count`/`--par2-recovery-count`,
  `--compress-volume-size`, the compression password, or `--line-length` — a resume across a change to any of
  those looked identical to the fingerprint and was trusted anyway, even though the recorded segments no longer
  describe what the new run would actually post. All now included (the compression password is hashed with
  SHA-256, never stored in the plaintext state file).
- **A corrupt or partially-written resume state file could abort the run instead of starting fresh.** `load` now
  treats a file that exists but fails to parse the same as a missing one (empty state, fresh start) rather than
  a hard error; `save` writes to a temp file and renames it into place, so a crash mid-write can no longer leave
  a half-written state file behind for the next run to trip over.
- **NEON's `encoded_size` underflowed on an empty input**, an edge case the x86 SIMD backends' differential
  tests already covered but the NEON path didn't have an equivalent test for. Fixed alongside a new
  `test-aarch64` CI job so an aarch64-only regression like this doesn't require an ARM box to catch again.

### Security
- **PAR2 File Description names are sanitized before touching the filesystem.** A name from a PAR2 index or
  volume — data that, for `--check`'s repost path and for any tool reading back a posted release, originates
  outside this process — could previously contain `..`, an absolute path, or a drive prefix and escape the
  intended destination directory when joined onto it. Every read now goes through sanitization plus a
  belt-and-braces `contained_path` check (`parmesan::recovery_set`) that rejects a joined path landing outside
  its base, hard-failing instead of writing outside the intended directory.
- **Header and subject injection from untrusted file names closed.** C0 control characters are now stripped from
  input file names at the point they're read from disk; NNTP header values have CR/LF neutralized before being
  written to the wire (a file or NZB name containing a literal newline could previously inject extra header
  lines); `nzb::escape` drops XML-illegal control characters instead of passing them through; and a literal `"`
  in a subject is replaced with `'` so it can't break the `"{name}" yEnc (n/m)` format indexers parse it with.

## [0.7.0] — 2026-08-11

### Added
- **`--obfuscate=light`**: like `full-shared` — one shared random prefix across every file in the release — but
  the yEnc `name=` is that prefixed string verbatim, the same as the Subject, instead of adding its own random
  suffix. This is `full-shared`'s behavior prior to `v0.6.1`, which added the random suffix to close an
  exact-match fingerprint (Subject header == yEnc body name=); some indexers key their own grouping off that
  exact match (reportedly including NZBIndex), so `light` restores it for anyone who needs that over avoiding
  the fingerprint (issue #106). Its generated `.nzb` mirrors the actual wire subject instead of the real
  filename — every other mode preserves the real name there — so the file you keep locally matches what's
  findable/verifiable through the indexer; the real name is still recoverable via PAR2 File Description packets,
  same as under any other obfuscated mode.

### Changed
- **`full-shared`/`light`'s loose (non-archive-volume) multi-file fallback suffix changed from `{prefix}-NN{ext}`
  to `{prefix}.partNN{ext}`.** Empirically, Usenet indexer subject-cleaning regexes (e.g. nZEDb's
  `CollectionsCleaning::generic()`) strip a `\.part\d*(\.rar)?` marker together with the trailing extension as
  one unit — the same way they already strip `.volNNN+NNN.par2` — collapsing every file back to the same
  collection key. A bare `-NN` ahead of the extension isn't part of that pattern and survived cleaning, giving
  each loose file its own key and defeating the grouping these modes exist for (confirmed against a real
  upload: the PAR2 set grouped on binsearch, the loose `-NN.mkv` files did not).
- **`benches/par2_encoder.rs` only times kernels this CPU actually runs**, printing `—` for the rest. The
  ALTMAP and Shuffle2x columns call their layout constructors rather than forcing a path, and those fall back
  to the portable layout when their kernel is absent — so the ALTMAP row on a GFNI machine was reporting the
  portable kernel's throughput under an ALTMAP heading (and, before the parmesan fix that landed alongside
  this, a no-op drain's). Availability now comes from `parmesan::encoder::{altmap,shuffle2x}_kernel_available`.
  Header, rows and the speedup section are driven from one column list, which fixes two further bugs: on GFNI
  hardware the table printed six values under a seven-column header, shifting every number one heading to the
  left, and it hid the Shuffle2x column there even though that kernel runs on GFNI (it measures 2.21× scalar
  and 1.24× plain AVX2 on the dev machine).
- **`--nzb-name` renamed to `--nzb-title`** (`output.nzb_name` → `output.nzb_title` in `config.toml`,
  `PESTO_NZB_NAME` → `PESTO_NZB_TITLE` for hooks) — the flag only ever set `<meta type="title">` in the
  `.nzb`, never the `.nzb` file's own name (that's `--out`/`--nzb-dir`), so `nzb-name` was misleading.
  `--nzb-name`, `output.nzb_name`, and `PESTO_NZB_NAME` still work as deprecated aliases (a warning is
  printed for the CLI flag and the config key; the env var is set silently alongside the new one, since hook
  scripts have no way to observe a deprecation warning) and will be removed in a future release.

### Fixed
- **`--file-counter`'s `[N/M]` now follows the release's volume order.** The counter was assigned from `metas`'
  order, which is sorted by PAR2 File ID (an MD5-derived key the par2 spec requires the encoder to slice in) and
  therefore bears no relation to volume numbers: a live `--obfuscate=full-shared` release came out as
  `[5] part1.rar, [3] part2.rar, [4] part3.rar, [1] part4.rar, …`. Since indexers sort a collection by Subject
  and the counter is the Subject's leading field, that listed the release scrambled. `file_index` is now assigned
  by natural name order (digit runs compared numerically, so `part2.rar` precedes `part10.rar` even when `rar`
  leaves the volume number unpadded) while `metas` keeps its File-ID order for the encoder; the PAR2 index and
  volumes still close out the release. The `.nzb`'s own file list is sorted by the same natural order.
- **Every stage that orders a release's files now uses one natural-order comparator** (`walk::natural_cmp`,
  the same `lexical_sort` ordering `--each`/`--season` already sorted their entries with). Two places sorted
  byte-wise and could disagree with the file counter above: `expand_inputs` (which is also what numbers
  `--obfuscate=full-shared`'s `{prefix}-NN` wire names, so a release of `ep1/ep2/ep10` got `-01` on `ep10`
  while the counter called it `[3/3]`), and `--compress-volume-size`'s volume listing (`rar` pads `.partNN`
  only to the digit count the volume total needs, so an unpadded set was collected `part1, part10, part2`).
- **`--obfuscate=paranoid` posted every segment of a multi-segment file under the same Subject when using more
  than one connection.** The connection-pool `worker()` built the outgoing `Subject:` header from
  `task.meta.subject_name` (the file-level identity, fixed once per file — correct for `full`/`full-shared`)
  instead of `task.subject_name`, the per-article field `make_task` already randomises fresh for paranoid. The
  bug happened to be invisible with a single connection, which isn't the mode's default or realistic use, so it
  went unnoticed: every segment of the same file shared one Subject (only the `(part/total)` suffix varied),
  defeating paranoid's whole point of making segments ungroupable by wire metadata. `From` and `Date` were not
  affected — they already read from the per-article field correctly.
- **PAR2 index/volumes for a `--compress-volume-size` archive no longer borrow one volume's name.** The PAR2
  set's local/NZB name was built from `metas[0].real_name` verbatim — for a volume-split archive that's one
  specific `.partNN.rar`/`.NNN` file, so the set showed up as e.g. `archive.part04.rar.par2` even though the
  recovery data covers every volume together. Misleading on its own, and for `--obfuscate none`/`full` (where
  the real name *is* the wire name) it put a single volume's name on every PAR2 article's Subject too. The
  base name is now stripped of its volume suffix first, so the whole set is named after the shared archive stem
  (`archive.par2`, `archive.vol000+001.par2`, ...) regardless of which volume happens to be `metas[0]`.
- **`--obfuscate=full-shared`'s yEnc `name=` now keeps the release's shared prefix.** `bb9e3b2` (0.6.1) made the
  Subject and yEnc `name=` independently random for every obfuscated article, closing an exact-match
  fingerprint — correct for `full`/`paranoid`, but for `full-shared` it also stripped the shared prefix from the
  yEnc body, which is what a decoding client (and an indexer's own file-listing logic) actually uses to name a
  file, not the Subject. Losing it there defeated the grouping `full-shared` exists to provide (issue #58),
  causing indexers to mismatch PAR2 volumes against the wrong archive file when reconstructing a release
  (issue #106). The yEnc name now carries the same shared prefix plus its own random suffix
  (`{prefix}-{random}`), so an indexer can still recognise every article as part of the release from the yEnc
  body alone, without an exact Subject/yEnc match.

## [0.6.1] — 2026-08-07

### Fixed
- **`--season`'s internal PAR2-only NZB no longer leaks onto disk.** `post_season_par2_volumes` posted the
  season's global PAR2 volumes through the normal upload pipeline and wrote the resulting NZB to a
  `NamedTempFile`, expecting it to be discarded once posting finished. `run_upload` never writes to the exact
  path it's given, though — `versioned_nzb_path` normalizes the extension and creates a sibling `{stem}.nzb`
  file instead. The `NamedTempFile` (empty) was cleaned up on drop, but the sibling actually holding the
  PAR2-only NZB content was never deleted, so it could sit on disk and get picked up and submitted to an
  indexer ahead of the real season NZB. The temp NZB is now written inside the same `TempDir` already used for
  the PAR2 volumes, so it's removed along with everything else in that directory when the function returns.
- **`--season`'s internal PAR2-only upload no longer runs the user's configured `post_hooks`.** Setting
  `no_hooks = true` for this internal upload only ever suppressed the `~/.config/pesto/hooks/` directory scan —
  `hooks::run_hooks` documents that explicit `post_hooks` entries "still run regardless". A configured
  post-hook (e.g. an indexer-submission script) fired against this PAR2-only NZB mid-batch, submitting it to
  an indexer before the real season NZB existed — the same leaked-artifact problem as above, reachable even
  once the disk leak itself is fixed. Both `post_hooks` and the directory scan are now disabled for this
  upload.
- **`--season`'s global PAR2 now covers what was actually posted, not the original episode files.** Under
  `--compress`/`--password`, each episode is compressed into an archive that's segmented and posted — the
  archive, not the source file — and its temp dir is deleted right after that episode finishes. The season's
  global PAR2 step ran afterward against the original `entries` paths regardless, producing a recovery set
  whose File Description packets named data (filename, size, hash) that was never on the wire at all — useless
  for verification or repair against what a downloader actually receives. Each episode's upload now optionally
  keeps its compressed archive on disk (`keep_compress_temp`) until the season PAR2 step has read the real
  posted bytes, then a `Drop` guard cleans it up regardless of how the batch exits.
- **`--season`'s PAR2 volumes no longer get compressed/encrypted themselves under `--compress`/`--password`.**
  The internal upload that posts the season's own `.par2` volumes cloned the season `Config` — including
  `compress_password`/`compress_format` — so `run_upload`'s independent compression step wrapped each already-
  generated `.par2` volume in its own password-protected archive before posting it. The result was a season
  "PAR2" set that was really an encrypted blob no downloader could read as PAR2 at all. Compression is now
  explicitly disabled for this upload, alongside the PAR2-generation and hook settings already cleared above.

## [0.6.0] — 2026-08-07

This cycle overhauls how `--obfuscate` interacts with the generated `.nzb`: the `.nzb` itself must always be
recoverable to the real release (it's already private to whoever holds it), while the actual NNTP article — Subject
header and yEnc body — is what obfuscation is supposed to scramble. Several rounds of fixes below converge on that
one rule and close the gaps where the two got mixed up.

### Added
- **Obfuscation mode tags in NZB metadata.** `--obfuscate full` / `paranoid` / `full-shared` now adds a matching
  `<meta type="tag">obfuscated:<mode></meta>` to the generated `.nzb` (Nyuu's `metaData` convention, standard NZB
  1.1), so an indexer can tell an obfuscated release apart from a plain one without inspecting article headers —
  without weakening privacy: wire subjects stay obfuscated, only the *mode* is disclosed.
- **`PESTO_WIRE_SUBJECT` post-hook variable and a `wire_subjects` array in `history.jsonl`.** Surfaces the actual
  `Subject:` header sent to the NNTP server — distinct from the real filename that `.nzb`/`history.jsonl`'s
  `subject` field always carries under obfuscation. Previously there was no way to learn what an obfuscated post's
  wire identity actually was after the run finished, short of a manual NNTP `HEAD` against a segment's Message-ID.
  `PESTO_WIRE_SUBJECT` reflects the first posted file (same single-value scope as `PESTO_NAME`); `wire_subjects`
  in the history record covers every file in the release, since `full`/`paranoid` draw an independent wire
  identity per file.

### Fixed
- **NZB `<file subject="...">` now always carries the real filename — on every code path, never the obfuscated
  wire subject.** `PostedSegment.subject_name` used to capture whichever string was actually put on the wire (a
  random hash under `full`/`paranoid`), which then leaked into the generated `.nzb` and caused downloaded files to
  land named after garbage hashes instead of their real names — including in the consolidated `--season` NZB,
  where it affected every episode at once. Fixed across the initial post, resume, dry-run, retry, and
  season-consolidation paths alike; obfuscation now only ever changes what gets posted to the NNTP server, never
  what the `.nzb` itself records.
- **Removed the non-standard `<file name="...">` NZB attribute.** It was never part of the real NZB 1.1 DTD and
  duplicated the real name already carried in `subject`'s quoted string. `--nzb-name` now emits the standard,
  SABnzbd-documented `<meta type="title">` (a brief regression to the also-non-standard `<meta type="name">` is
  fully resolved).
- **`Full`/`Paranoid` obfuscation now draws independent Subject and yEnc `name=` tokens**, instead of reusing the
  same random string for both. An exact match between the NNTP header and the yEnc body fingerprinted pesto as the
  specific posting tool, undermining part of what obfuscation is for. `FullShared` keeps its shared subject prefix
  (indexers key "same release" grouping off of it) but randomizes the yEnc name independently, since the body
  carries no grouping role.
- **`--check`'s STAT-miss repost no longer leaks the real filename onto the wire for obfuscated releases.** The
  repost path (including the automatic recovery pass) was rebuilding the reposted article's Subject/yEnc name from
  the segment's real filename instead of the identity actually used the first time — any article needing a repost
  after a STAT miss silently undid `--obfuscate` for that one article.
- **`--season` batches now force every episode onto the same newsgroup(s).** Each episode used to call its own
  internal `pick_post_group` independently, so a multi-group config could scatter a season's episodes across
  different newsgroups — the merged season NZB's `<groups>` list was just the union of whatever each episode
  randomly landed on. `run_batch` now resolves the target once, up front, exactly like it already does for
  `season_password`, and forces it onto every episode's `Config`.
- **Season-wide global PAR2 (`--season`, Phase 47) now carries real File Description/IFSC packets.** The global
  recovery set introduced in Phase 47a was parity data only — its Main packet listed zero File IDs and no File
  Description/IFSC packets were ever written, so no PAR2 client (par2cmdline, MultiPar, SABnzbd) could verify,
  repair, or — under `--obfuscate` — de-obfuscate a season pack's episodes against it. See `ROADMAP.md`'s Phase 47c
  for the full writeup; verified end-to-end against the real `par2cmdline` binary in `tests/season_par2_file_desc.rs`.

## [0.5.10] — 2026-08-06

### Added
- **`--cleanup` and `--cleanup-to` flags:** general-purpose source cleanup after successful upload, works with any upload mode (`--watch`, `--each`, `--season`, or direct file uploads). `--cleanup` deletes sources, `--cleanup-to DIR` moves them to an archive directory (non-destructive). Cleanup only occurs when an upload completes successfully with no failures or cancellation.
- **Unit tests for `CleanupMode`:** comprehensive coverage of cleanup behavior (leave/delete/move for both files and directories).

## [0.5.9] — 2026-08-05

### Added
- **Memory management, Phase 0 — reduce the address-space floor.** `pesto`
  was aborting on seedboxes with `memory allocation of N bytes failed` even
  with system RAM to spare, because the wall being hit is `RLIMIT_AS`
  (`ulimit -v`), not RAM. New `pesto::memory` module: caps glibc malloc's
  per-core arena reservations (`mallopt(M_ARENA_MAX, 2)`, ~8 GiB saved on a
  128-core host, no-op on musl), replaces `#[tokio::main]`'s defaults with an
  explicit runtime (workers capped at `min(ncores, 16)`, 1 MiB stacks), and
  shrinks the rayon pool's stacks the same way — measured 803.5 → 443.3 MiB
  peak address space on a 128-thread profile before a single PAR2 slice is
  accounted for. Also corrects the PAR2 memory-budget model against a live
  83.4 GiB / 116 619-segment run (predicted vs observed peak: 1.1% error),
  fixing an over-sized per-thread reserve constant that was silently
  compensating for a missing cross-pass-retention term. See
  `docs/memory-management.md`.
- **`--memory-trace`**: logs address-space and RSS usage roughly once a
  second, tagged with the run's current stage (compress/par2/posting/check/
  nzb/nfo/hooks). The peak address space and the stage it occurred in are
  now always reported at exit, regardless of the flag — attribution matters
  most exactly when a run dies with no unwind to explain why.
- **Memory management, Phase 1 — observability.** `CountingAlloc` (an opt-in
  `GlobalAlloc` wrapper, declared only in `pesto`'s own binary) tracks this
  process's exact live-heap bytes, for comparison against the kernel's
  `VmSize`/`VmPeak`; a large gap between the two is the signal that
  allocator/VA overhead — not live data — is consuming the address-space
  budget. `Ceiling::discover` computes the effective memory budget as the
  minimum of `RLIMIT_AS`, cgroup `memory.max`, and host RAM, each with its
  own haircut for how tolerant its failure mode is. cgroup v1/v2 and PSI
  (`memory.pressure` / `/proc/pressure/memory`) are read directly, resolved
  through `/proc/self/cgroup` rather than assumed at the cgroup root. A
  `Normal`/`Elevated`/`Critical`/`Emergency` pressure level is computed every
  ~1s (with hysteresis and a 5s de-escalation ratchet) and logged on every
  transition — nothing reacts to it yet, that's a later phase. New
  **`--memory-report`** flag prints a one-shot summary at exit: the ceiling
  breakdown, the live-heap-vs-`VmPeak` gap, and the worst pressure level
  reached.
- **`PostedSegment` slimming.** Every posted segment was held twice at
  once — once in the final results list, once again in the streaming check
  queue while it awaits its `STAT` — and `file_path`/`subject_name`/`from`
  were plain `PathBuf`/`String`, so the second copy re-allocated all three
  in full. On an 83.4 GiB / 116 619-segment run the two copies together cost
  ~150 MiB. The three fields are now `Arc<Path>`/`Arc<str>`, so the clone
  that feeds the check queue is a refcount bump instead of a second
  allocation — `file_name`/`message_id` stay owned `String` since they're
  unique per segment. No behaviour change.
- **Memory management, Phase 2 — unified budget.** `--memory-limit` used to
  bound only the PAR2 recovery-encoding pass; it's now a **global** budget
  for the whole process, with PAR2 drawing a 60% share of it (upload/check
  shares are defined for a later phase, not enforced yet). Accepts an
  absolute size, a percentage of host RAM (`"70%"`), or `auto` (default).
  **New `--par2-memory-limit`** takes over the exact old PAR2-only behavior
  for anyone who wants to override PAR2's share directly. Migration is safe
  by construction: an existing `--memory-limit 8G` now means "the whole
  process may use 8 GiB" rather than "PAR2 may use 8 GiB" — PAR2's actual
  share only gets smaller, never larger. PAR2's existing RLIMIT_AS-specific
  pass-sizing model (validated against a live 83.4 GiB run, see
  `docs/memory-management.md` §9) is unchanged; the new global ceiling is
  folded in as an additional, independent cap via `Ceiling::
  effective_excluding_address_space` — deliberately excluding RLIMIT_AS from
  that composition to avoid haircutting it twice (once inside `Ceiling`,
  again as PAR2's stage share), which would otherwise silently starve PAR2's
  budget far below either model alone.
- **Memory management, Phase 4 — fallible allocation at the big sites.**
  Five large buffer allocation sites are now fallible: `parmesan`'s
  `RecoveryEncoder` constructors (`try_new`, `try_new_altmap`,
  `try_new_shuffle2x`, `try_new_smart`) and `take_buffer` (now
  `try_take_buffer`); `Par2Worker::try_take_buffer` for buffer pool
  recycling; `pesto`'s PAR2 pass loop now uses `try_new_smart` with
  graceful error handling; article-body buffers via `Shared::
  try_acquire_buffer`; and the repost read buffer in `check.rs`. On
  allocation failure, callers now receive an `anyhow::Result` or `TryReserveError`
  instead of a panic/`SIGABRT`. Existing infallible methods in `parmesan`
  remain unchanged (zero behavior risk for backward compatibility). See
  `docs/memory-management.md` §5 and §8.
- **Config error hints**: When a TOML config field is placed in the wrong
  section, `pesto` now hints at the correct section (e.g. "`temp_dir` belongs
  under [compression], not here") instead of just reporting "unknown field".
  This improves UX for common mistakes like confusing `[posting]` and
  `[compression]` sections.

## [0.5.8] — 2026-08-04

### Added
- **`--compress-volume-size` (`compression.volume_size`)**: splits the
  archive built by `--compress` into multiple volumes (e.g. `500m`, `4g`)
  instead of one monolithic file. Supported with `--compress=rar`
  (`stem.partNN.rar`) and `--compress=7z` (`stem.7z.NNN`); rejected with
  `--compress=zip` (7z's zip backend has no volume support). Added to test
  whether smaller per-file article counts help indexer grouping on very
  large releases — see issue #68.

### Fixed
- **`--compress-volume-size` archive parts lost their volume suffix under
  `--obfuscate=full-shared`, breaking indexer grouping entirely.**
  Full-shared's per-file wire naming renamed every extra data file to a
  generic `prefix-NN.ext` suffix — fine for unrelated files (a season
  pack), but it discarded the `.partNN.rar` / `.NNN` pattern indexers key
  their "same release" grouping off of. A live test posted 10 rar volumes
  that each showed up as its own disconnected 1-file release. The volume
  suffix is now preserved verbatim onto the shared prefix instead.

## [0.5.7] — 2026-08-04

### Fixed
- **`--par2-before-upload` progress display double-counted data segments,
  running the percentage/segment count past 100%.** The generation-only
  pre-pass (`producer(.., None, .., 0)`) reused the same code path
  `--par2-only` takes, which fakes a `SegmentDone` per data article since
  `--par2-only` never posts anything for real. Under `--par2-before-upload`
  the data files *do* get posted for real afterward, so every data segment
  was counted twice — once fake during generation, once real during
  posting — while the actual upload and NZB output were unaffected. Fake
  progress is now gated on `--par2-only` specifically.

## [0.5.6] — 2026-08-04

### Fixed
- **`--nfo` no longer looks hung while `bdinfo` scans a large Blu-ray disc.**
  NFO generation ran `bdinfo`/`mediainfo` synchronously with no output in
  between, which on a big disc could sit silent long enough to look like the
  process had frozen. Prints a message before starting and a heartbeat every
  10 seconds while it works.

### Changed
- **`--par2-before-upload` no longer reserves PAR2 memory budget for
  connections that aren't open yet, and no longer opens them during
  generation at all.** Previously the connection pool was created (and its
  8 MiB/connection overhead reserved against `--memory-limit`) before PAR2
  generation started, even though nothing gets posted until generation is
  fully done — wasted budget that could otherwise mean fewer read passes,
  and idle connections sitting open (and needing keepalives) for however
  long generation takes. The pool now spins up only once generation has
  finished.

## [0.5.5] — 2026-08-04

### Added
- **`--par2-before-upload` (`posting.par2_before_upload`)**, default off:
  generates all PAR2 recovery data before posting anything, instead of
  concurrently with the upload (the default), then posts the data files
  followed by the already-generated PAR2 index/volumes back to back with no
  gap between them. Closer to the two-phase ParPar+nyuu workflow than
  pesto's usual streaming/overlapped pipeline. On a memory-constrained host,
  PAR2 generation for a large release can need multiple read passes (see
  `--memory-limit`); by default only the first pass posts data, so later
  passes — pure re-reads, nothing posted — can leave a real gap between a
  release's last data article and its last PAR2 article, which some
  indexers fail to group as one release. See `ROADMAP.md` and GitHub issue
  #68.
- **`--tmdb-id`, `--imdb`, `--tvdb`, `--mal` aliases** for `--tmdb`,
  `--imdb-id`, `--tvdb-id`, and `--mal-id` respectively: the `-id` suffix
  was inconsistent across the four flags (only `--tmdb` lacked it), so both
  spellings now work for all of them.

## [0.5.4] — 2026-08-04

### Added
- **`--compress-temp-dir <DIR>` (`compression.temp_dir`) controls where the
  `--compress` archive is staged**, fixes #84: mirrors the existing
  `--par2-temp-dir` / `posting.par2_temp_dir` pattern (same `~/` expansion,
  same `std::env::temp_dir()` fallback when unset), letting the scratch
  archive live on a different filesystem (SSD/RAM disk) than the
  destination disk instead of always using the OS temp directory.

## [0.5.3] — 2026-08-03

### Added
- **`--ext <EXT[,EXT...]>` filters `--each`/`--season`/`--watch` entries and
  uploads by file extension** (comma-separated, case-insensitive, no-op by
  default): fixes a real foot-gun where a subtitle file (`.srt`) sitting
  loose next to a `.mkv` in a watched/each directory was posted as its own
  standalone release, and a `.srt` nested inside an episode folder was
  bundled into that episode's upload alongside the video. `--ext mkv` keeps
  only matching files; directories are always kept while filtering
  top-level entries so nested matches are still found.

## [0.5.2] — 2026-08-03

### Fixed
- **A bare `--password` (auto-generated) is no longer shared by every entry
  under `--each`/`--watch`, fixes #67**: `Cli::overrides()` used to call
  `random_password()` once, at CLI-parse time, and bake the result into the
  single `Config` shared by the whole process — so every top-level folder
  posted in one `--each`/`--watch` run silently reused the exact same
  archive password instead of getting its own. The password is now resolved
  per entry, right before it's used (`run_single_upload`'s
  `resolve_entry_password`), so plain `--each`/`--watch` mint a fresh random
  password for every independent upload. `--season` batches are unaffected:
  since every episode's NZB gets merged into one at the end, they still
  deliberately share a single password (resolved once per season in
  `run_batch`'s `season_password` and forced onto every entry) — otherwise
  the merged release would need a different password per episode. An
  explicit `--password VALUE` also keeps behaving as before: reused verbatim
  by every entry in the run, `--each`/`--season`/`--watch` alike.
- **A single-segment file's subject now always carries `(1/1)` instead of
  omitting it, fixing an indexer grouping gap tracked in #68**: the yEnc
  spec allows dropping the `(part/total)` trailer for a file that fits in
  one article — the bare PAR2 index in a `--par2` release is the common
  case — and `default_subject()` used to do exactly that. That left the
  single-segment file's subject shaped differently from every multi-segment
  sibling in the same release (`.rar`, each `.volNNN+MMM.par2`). Confirmed
  live against Binsearch: some indexers' "collection cleaning" regexes key
  off that trailer to recover a release's shared base name, so the
  differently-shaped subject hashed the file into its own collection
  instead of grouping it with the rest — a real release with `--compress`
  went from "8 of 9 files grouped" (bare `.par2` excluded) to "9 of 9"
  once every file emitted `(1/1)`/`(part/total)` uniformly. No downside:
  `(1/1)` is still a spec-valid subject, and reading NZBs/subjects without
  it (other tools, older pesto releases) is unaffected — `nzb::strip_part_suffix`
  already handled both forms.

## [0.5.1] — 2026-08-03

### Added
- **Startup notice for new releases**: a normal run (not `--update` itself)
  now prints a one-line notice when a newer `pesto-v*` release exists on
  GitHub, pointing at `pesto --update`. Backed by a 24h cache
  (`~/.config/pesto/update_check.json`) so most runs never touch the network;
  on a cache miss/expiry the check uses a 2s timeout and any failure is
  swallowed silently, so a slow or unreachable GitHub can never hold up an
  actual upload.

## [0.5.0] — 2026-08-03

### Added
- **Cross-posting via `+`**: a `groups`/`--groups` entry can now join several
  newsgroup names with `+` (e.g. `"alt.a+alt.b"`) to post to all of them in
  the same run, instead of only picking one at random from the pool. Entries
  can be mixed, e.g. `["alt.a+alt.b", "alt.c"]` picks between cross-posting
  a+b or posting to c alone, each run. The config wizard (`pesto --config`)
  now asks whether to cross-post when more than one group is entered.
  A `groups` entry with an embedded `,` (only reachable via a hand-edited
  TOML config — `--groups` on the CLI already splits on `,`) was previously
  treated as a single literal group name that happened to cross-post once
  it reached the `Newsgroups:` header, purely as a parsing accident; `,` is
  now an explicit, documented (deprecated) alias for `+` with the same
  effect, so existing configs relying on it keep working and print a
  one-line warning nudging towards `+`. See #66.
- **`--check-recover-percent` / `--check-recover-max`**: after every
  `--check-post-retries` round is exhausted, `pesto` now makes one more
  automatic repost-and-verify attempt for whatever is still missing, as long
  as that's cheap — at most `--check-recover-max` articles (default 50) and
  within `--check-recover-percent` of the release's total segments (default
  15%, whichever cap is smaller). This resolves the common case of "posting
  finished, the check failed for a handful of articles" without requiring a
  second `--resume` invocation. Set `--check-recover-max 0` to disable.
- **Resume state now protects itself against corruption instead of trusting
  blindly** (issue #18): before skipping any recorded segment, `--resume`
  checks that this run's posting parameters (`--article-size`, `--obfuscate`,
  `--compress`, `--par2`) and, per file, its size and modification time,
  match what the state was recorded under. Any mismatch is discarded
  (safely) instead of reused — a run-level mismatch clears the whole state,
  a single changed file clears only that file's segments (and, when `--par2`
  is active, the whole state — PAR2 recovery blocks are computed over every
  file together, so one file changing invalidates all of them, not just its
  own). On mismatch or failure, `pesto` now prints a ready-to-copy retry
  command with the original parameters filled in.
- **Resume state is now tracked for every run, not just ones started with
  `--resume`**: if a run ends incomplete, its progress is always saved so a
  later `--resume` has something to load — previously, deciding you needed
  `--resume` only happened *after* a failure, which was too late if nothing
  had been recorded. `--resume` itself still only controls whether a *prior*
  run's saved state is loaded and reused, so nothing changes for a run that
  already used it from the start.
- **A segment that was sent but never confirmed (e.g. the connection dropped
  between `POST` and reading the `240`) can now be resumed safely**: its
  fully-encoded article is cached in a `.pesto-spool` sidecar directory as
  soon as it's encoded, and replayed byte-for-byte under its original
  Message-ID on `--resume`, instead of being silently re-encoded and posted
  under a fresh one — which risked a duplicate article if the original
  `POST` had, in fact, succeeded. Only active when `--resume` is passed.
- The obfuscated archive name produced by `--compress`+`--obfuscate`, and the
  shared identity used by `--obfuscate=full-shared`, now persist across
  `--resume` runs with matching parameters instead of being regenerated
  every time — needed for either to be resumable at all, since the resume
  key is the name itself.

### Fixed
- **`--resume` no longer trusts stale or mismatched state, closing several
  silent-corruption paths reported in issue #18**: a `.pesto-state` file
  left over from an unrelated run, an edited file reusing the same output
  name, or a retry using a different `--article-size`/`--obfuscate`/
  `--compress`/`--par2` no longer gets blindly reused — see "Added" above.
- **Resume state is deleted once a run completes successfully** —
  previously left on disk indefinitely, so a later unrelated run at the same
  output path could silently skip every segment and post nothing at all.
- **Resumed segments now report their real wire size in the `.nzb`** instead
  of a hardcoded `0`.
- **`--compress` on a directory input no longer bundles sibling folders into
  the archive** (issue #67): the helper that resolves which filesystem path
  to hand to the compressor stripped one path component too many, landing on
  the folder's *parent* instead of the folder itself. Most visible under
  `--watch`, where the parent is the watch directory — `--compress` would
  silently archive every other top-level entry present there alongside the
  one actually being posted.

### Changed
- Resume-state persistence moved off the posting hot path: every confirmed
  segment used to trigger a full rewrite of the state file while holding a
  shared lock across all workers (O(n²) disk I/O on large uploads); it is
  now written once, at the end of the run, based on the final outcome.

## [0.4.7] — 2026-08-02

### Added
- **`--par2-temp-dir` / `[posting] par2_temp_dir`**: overrides where
  intermediate PAR2 files are written during a normal posting run, before
  they're read back and posted. Previously this always used the OS temp
  directory (`std::env::temp_dir()`, usually `/tmp`), which can sit on a
  different filesystem — with less free space or a stricter disk quota —
  than the destination disk, causing spurious `Disk quota exceeded`
  failures even when the destination has plenty of room. Ignored with
  `--par2-only`, which writes PAR2 files next to the sources instead.

## [0.4.6] — 2026-08-02

### Added
- **`pesto --update`**: downloads the latest `pesto-v*` GitHub release for
  the current platform, verifies its SHA256 against the `SHA256SUMS` file
  now published alongside every release, and replaces the running binary in
  place. Intended for prebuilt-binary installs (`scripts/install.sh`/
  `install.ps1`); `cargo install` users should keep using `cargo install
  pesto-poster`. Note: this only works against releases cut *after* this
  change ships, since `SHA256SUMS` is a new release asset — running
  `--update` against an older release without one fails with a clear error
  instead of installing an unverified binary.

### Fixed
- **`PESTO_INPUT_PATHS` sent to post-upload hooks now lists the original
  input filenames even when `--compress` is active.** The `pesto` CLI was
  overwriting its internal file list with the single compressed archive
  before building the hook environment, so any hook that detects a video
  file by extension (e.g. to capture thumbnails) never saw a `.mkv`/`.mp4`
  path and silently skipped that step whenever compression was used. The
  `pesto` library (used by `upapasta`/`sugo`) was unaffected — it already
  reported the pre-compression paths.

## [0.4.5] — 2026-08-01

### Added
- **`scripts/install.ps1` / `scripts/install.sh`**: one-line installers
  (`irm ... | iex` on Windows, `curl ... | bash` on Linux) that download the
  latest release binary, add it to `PATH`, and create the hooks folder.
  Indexer-agnostic — no indexer name, URL, or key is hardcoded in this repo.
  `-HookUrl`/`--hook-url` and `-ConfigUrl`/`--config-url` let a distributor
  point users at a hook/config they host themselves, so installs need no
  manual file editing: if the downloaded hook contains the `YOUR_API_KEY` or
  `YOUR_IMGBB_API_KEY` placeholders (used by `examples/hooks/generic-indexer.*`),
  the installer prompts for them interactively and substitutes them in.
  `install.ps1` also detects and warns when an older `pesto.exe` elsewhere on
  `PATH` would shadow the one just installed, and both installers warn about
  pre-existing files in the hooks folder that could double-run alongside a
  newly installed hook.

### Changed
- **`--config` wizard**: "Generate .nfo file alongside the .nzb?" now
  defaults to yes. Most people running the wizard have no strong reason to
  say no, and an NFO improves automatic categorization on indexers that read
  it. Only the wizard's default changed — pesto's own behavior when the
  `--nfo` flag or `nfo` config key is simply absent is unaffected.

## [0.4.4] — 2026-07-31

### Fixed
- A `producer` error (bad PAR2 geometry, a memory-budget check, file I/O, …)
  set the same `cancelled` flag as a real Ctrl-C, so both the CLI and the
  human-readable renderer printed a generic "interrupted" message — the TTY
  summary even showed a green `✓`, as if the run had succeeded — with no way
  to tell a genuine failure apart from a user cancellation or see *why* it
  failed. Since the failure is a deterministic function of the file and the
  config, retrying the same file failed identically every time with no
  indication that retrying wouldn't help. `PostOutcome`/`UploadOutcome` now
  carry `failure_reason`, and the CLI and both renderers (TTY summary and
  `--quiet`) surface it instead of a bare "interrupted" (fixes #57).

## [0.4.3] — 2026-07-31

### Added
- **`--obfuscate=full-shared` mode**: like `full`, but every file posted in the
  same run (archive/loose files and every PAR2 index/volume) shares one
  random name instead of each getting an independently-random one. Under
  `full`, the archive and its PAR2 set share nothing on the wire, so several
  public indexers fail to group them into one release; `full-shared` fixes
  that at the cost of the correlation resistance `paranoid` mode provides
  (fixes #58).

## [0.4.2] — 2026-07-30

### Fixed
- A producer-side failure (e.g. the `--memory-limit` address-space check
  introduced in 0.4.0 rejecting a limit that doesn't fit) was silently
  swallowed by the human-readable renderer — both the TTY panel and the
  non-TTY plain output dropped `ProgressEvent::Failed` entirely, and no
  `tracing` log line was emitted either, so the run just printed
  "interrupted — upload incomplete" with no indication of why. The failure
  description is now logged and shown as a `⚠` line in both renderers;
  `--output-format json` already surfaced it via `{"type":"failed",...}`
  and is unaffected.

## [0.4.1] — 2026-07-26

### Added
- Pre- and post-upload hooks now receive `PESTO_TMDB_ID`, `PESTO_IMDB_ID`,
  `PESTO_TVDB_ID`, and `PESTO_MAL_ID` (from `--tmdb`, `--imdb-id`,
  `--tvdb-id`, `--mal-id`), empty when not set.
- `--each`/`--season` now also apply to directories detected by `--watch`,
  splitting each one per top-level entry instead of always posting it as a
  single combined NZB.

## [0.4.0] — 2026-07-24

### Fixed
- **PAR2 memory auto-detection now respects this process's own address-space
  ceiling (`RLIMIT_AS` / `ulimit -v`), not just host RAM and cgroup
  limits.** Shared hosting/seedbox accounts commonly cap `RLIMIT_AS` well
  below host RAM via PAM `limits.conf`, invisible to the RAM/cgroup checks
  already in place — a process that blew past it aborted immediately via
  `handle_alloc_error`, and with the release profile's `panic = "abort"`
  nothing unwound long enough to flush a log line, so it looked like the
  upload just vanished mid-run with no explanation anywhere. `pesto` now
  reads `RLIMIT_AS` at startup, folds it into the auto-detected memory
  budget, and rejects a manually-set `--memory-limit` up front with an
  actionable error if it doesn't fit safely, instead of aborting partway
  through. See the new "Memory budget" section in the README.
- **A separate, related crash** in the PAR2 encoder's internal
  producer→hasher→encoder pipeline (`parmesan`, see that crate's own
  changelog) is fixed alongside this. Both fixes were needed together: the
  `RLIMIT_AS` fix alone still left far less real headroom than expected on
  many-core hosts, traced to that pipeline's channels defaulting to a
  depth that could itself hold several GB, invisible to any memory budget.
- **ETA now stays readable when PAR2 is data-starved by a slow upload.**
  PAR2 encoding is fed by the same read loop as posting, so on a slow or
  bandwidth-throttled connection its progress is bursty. The remaining-time
  estimate used to average slices/sec since the encode phase started; a
  slow start (or a mid-run stall) skewed that average for a long time
  afterward, swinging the displayed ETA by many minutes tick to tick. It
  now uses a smoothed recent-rate estimate (like the upload's own ETA
  already did) that reacts in seconds instead of minutes, and the overall
  ETA line folds in PAR2 encode/write's own remaining time (taking the
  most pessimistic of the two) instead of showing them as separate,
  easily-conflicting numbers.
- **A low–high ETA range read as two conflicting estimates rather than one
  with uncertainty.** Now shows only the pessimistic (worst-case) bound.
- **`Status` progress events (e.g. the memory-budget banner, "PAR2
  recovery data split into N passes") never appeared in redirected/logged
  (non-TTY) output** — the plain-mode renderer's per-phase branches each
  returned before reaching a generic status print. It now prints each new
  status line exactly once, immediately.
- **PAR2 progress reset to zero once per input pass on a multi-pass
  encode.** A tight memory budget splits the recovery set across several
  passes, and every pass re-reads the whole input; the counter behind
  `Par2InputProgress` is per-pass, so a 7-pass encode showed its bar climb
  to full and snap back to zero seven times, with no indication why. The
  panel now tracks the pass count (already reported by `Par2EncodeStarted`)
  and accounts encode work across every pass, so the bar rises monotonically
  and names the pass it is on (`encode 455/912 (pass 7/7)`). The encode's
  remaining-time estimate is counted over all passes too, instead of
  reporting the job as nearly done at the end of pass 1.
- **The panel drew the current status line twice** — once plain and once
  again prefixed with `▸` and an elapsed time.
- **The panel was a fixed 60 columns wide.** On a narrower terminal the
  width-truncation added in 0.3.59 ate the right-hand border of every box
  (`┌─ upload ────…`); on a wider one it left half the screen empty. Boxes
  and bars now size themselves from the detected terminal width.
- **`-q` percentage could freeze short of 100%** (commonly at ~95%) while
  the full panel already read `100%  N/N seg`. Quiet mode divided bytes,
  whose total carries a pre-seeded PAR2 estimate whose remainder is never
  consumed; both now derive the percentage from segments.
- **`-v` and the progress panel corrupted each other.** Only `-vv` (DEBUG)
  suppressed the panel, so an INFO-level `-v` run wrote pool/connection log
  lines straight into the panel's redraw region, where the next tick erased
  them — losing the very output `-v` was asked for and leaving torn frames
  behind. Any verbose level sharing stderr with the panel now switches to
  the append-only plain renderer, which coexists with scrolling logs
  (`--log-file` still keeps the full panel).
- **The phase label in the header did not match the work actually running.**
  It announced `writing PAR2` during the data pass merely because a `0/N`
  write phase had been declared, and stayed on `posting PAR2` through the
  entire streaming-check tail with every connection idle. It now follows
  the remaining work: `posting data` → `posting PAR2` → `verifying` →
  `writing PAR2` → `done`.
- **Width math counted code points instead of terminal columns**, so a
  file name containing CJK characters or emoji (each two columns wide)
  pushed box borders and grid cells out of alignment. Display width is now
  measured with `unicode-width`, and truncation no longer places a
  double-width glyph into a single remaining column.
- **The PAR2 indicator could read `100%` while recovery slices were still
  being written** (`100%  write 258/273`), from rounding a 99.8% fraction
  up. It now floors, so 100% means finished.

### Added
- **A one-time startup line reporting the PAR2 memory budget's inputs**:
  the detected address-space ceiling (or "none detected"), how much is
  reserved for connection/thread overhead, and the resulting per-pass
  budget — visible in both the terminal panel and redirected/logged
  output, not gated on `-v`.
- **Connection counts now show the configured total alongside the
  upload/check split** (e.g. `8 total · 7/7 active · 1 check`) instead of
  just the split on its own, which read as unrelated to whatever total the
  user had actually configured.
- **A compact two-line run summary replaces the frozen panel when a run
  ends** — outcome glyph, bytes, elapsed, average speed, segment count and
  verification result — instead of leaving the whole live frame (idle
  connection row, empty PAR2 lines and all) sitting in the scrollback.

### Changed
- **The per-connection grid is now a single row of state-coloured dots**
  (`conns ●●●●●○○  8 total · 5/7 active`). It was up to six rows of
  `conn N ▸ file` cells which, since every worker posts the same file,
  repeated one truncated name N times and then sat as N rows of `idle`
  for the whole check phase.
- **PAR2 encode and write are now one progress bar instead of two.** They
  were separate free-floating bars with inconsistent grammar (only encode
  carried a percentage) and fixed widths that ignored the terminal size;
  to the user, generating PAR2 is one activity whose two stages run back to
  back. A single responsive bar spans the combined work and names the
  active stage (`par2  [███░░░]  33%  encode 257/912`).
- **The streaming check box no longer draws its own bar or ETA.** The
  upload bar already paints check progress as its trailing blue band, so a
  second bar duplicated it; and the check's throughput is bimodal —
  throttled to the upload's pace while data is still going out, then
  bursting once the connections free up — so any remaining-time estimate
  swung wildly at exactly the moment it was read most. The box keeps the
  verified/pending/missing/reposted tally and elapsed time, and the check
  is excluded from the overall ETA.

### Removed
- **The six-line PAR2 encoder detail block** (slice size, chunking, SIMD
  path, thread count, memory budget) **and the `process ram/cpu` line are
  no longer in the default panel.** Both are diagnostics rather than
  progress; `poster` already logs the same encoder geometry under `-v`,
  and the process line is now shown only with `-v` (its `/proc/self`
  polling is skipped entirely otherwise).
- **The standalone `check: all N article(s) verified` line**, which
  duplicated the verification result already reported by the run summary
  (TTY) and the plain renderer's final line (non-TTY).

## [0.3.62] — 2026-07-22

### Added
- **External-ID reference flags**: `--tmdb <movie|tv>/<id>` (`:` also
  accepted as the separator, e.g. `movie:12345`), `--imdb-id <id>`,
  `--tvdb-id <id>` and `--mal-id <id>`. Each is written as a structured
  `<meta type="tmdbid"/"imdbid"/"tvdbid"/"malid">` element in the `.nzb`
  and, when `--nfo` is set, as an `IMDb:`/`TMDb:`/`TVDB:`/`MAL:` header
  line in the generated `.nfo`. `--tmdb`'s `movie`/`tv` prefix also derives
  a default `--nzb-category` (`movies`/`tv`) when the user hasn't set one
  explicitly — resolved entirely from the flag's own value, no TMDb/IMDb
  API calls are made (metadata *lookup*/enrichment stays `upapasta`'s job
  per the workspace's architecture principles). `--imdb-id` accepts the ID
  with or without its `tt` prefix and zero-pads it to 7 digits (`133093`
  normalizes to `tt0133093`); `--tvdb-id`/`--mal-id` take a plain numeric
  ID.

---

## [0.3.60] — 2026-07-15

### Added
- **The streaming `--check` queue now skips the patient STAT retry wait for
  an isolated miss once it has enough data to trust that it really is
  isolated.** Previously every miss waited through the full
  `check_retries` × 20s backoff before triggering a repost, even when the
  run's overall miss rate made it obvious early on that this particular
  article was genuinely gone rather than just slow to index. Once a run
  has made at least 20 first-time checks (of original, non-reposted
  copies) with a miss rate at or below 5%, a new miss reposts immediately
  instead of waiting out an already-foregone verdict — cutting the tail
  latency for a typical low-miss-rate upload's stragglers from ~45-65s
  down to whatever the repost itself takes. A high miss rate (above 5%)
  looks like the server falling behind on indexing rather than individual
  lost articles, so it keeps the original patient behavior instead of
  flooding an already-struggling server with immediate reposts.
  Covered by unit tests on the rate/threshold decision and an end-to-end
  integration test (mock NNTP server, 40 articles with one isolated miss)
  confirming the repost happens in well under a second instead of the
  20s+ a patient retry would need.

---

## [0.3.59] — 2026-07-15

### Fixed
- **The panel header could repeat itself over and over instead of updating
  in place, on any terminal narrow enough for the line to wrap** — not a
  terminal-compatibility gap (0.3.58's fix, while correct on its own
  terms, didn't address the real cause). The header line had no width
  limit; once it grew past the target label added in 0.3.57 (`→
  host1 + host2`), it could exceed the actual terminal width — common on
  narrow clients like a phone SSH session. The redraw logic moves the
  cursor up by the *logical* line count before erasing and rewriting, but
  a wrapped line occupies more than one *physical* row, so that count
  undershoots the true top of the previous frame: each redraw only
  overwrites the last physical row of the wrap, leaving a fragment of the
  previous frame stranded above on every tick.
  Every panel line (header and box) is now truncated to the actual
  detected terminal width (queried via `TIOCGWINSZ`, already used
  elsewhere in the renderer but not applied to redraw output) before being
  written, with a `…` marker when cut — guaranteeing the one-logical-line-
  per-physical-row invariant the redraw's cursor arithmetic depends on.
  Covered by new unit tests pinning that truncated output never exceeds
  the requested width, with or without embedded ANSI colour codes.

---

## [0.3.58] — 2026-07-15

### Fixed
- **The panel's redraw could repeat the header line dozens of times
  instead of updating in place, on Linux terminals (not just Windows).**
  The renderer moved the cursor back to the top of the panel with
  `\x1b[{n}F` (Cursor Previous Line), which per spec moves up *and* returns
  to column 1 — but that specific sequence is less universally implemented
  than plain Cursor Up (`\x1b[{n}A`); some terminals and SSH clients honour
  `A` but treat `F` as a no-op or as `A` without the column reset. When
  that happens the cursor never returns to column 0, so each redraw's text
  lands right after the previous one instead of overwriting it — visible
  as the same header line concatenated over and over with no separator.
  Replaced `\x1b[{n}F` with `\x1b[{n}A\r`: Cursor Up (widely supported)
  followed by a literal carriage return, a bare control character every
  terminal honours, to guarantee the column reset instead of relying on
  `F`'s.

---

## [0.3.57] — 2026-07-15

### Fixed
- **A multi-server (failover) run looked single-server everywhere except the
  actual connections.** The live panel header (`→ host:port`), the
  `PESTO_SERVER` hook variable, and the `history.jsonl` server field were
  all built from `config.host`/`config.port` alone — the primary server —
  never looking at `extra_servers`, even though every configured server
  gets a real share of worker connections from the start. A run posting
  across two providers (e.g. 50 + 50 connections) would show only the
  primary's hostname for its entire duration, making it look like the
  second provider was never used, even though it was.
  - The panel header and the `Started` progress event's `target` now list
    every configured server (`host1 + host2`, or `N servers (M conn)`
    beyond three).
  - A new `PESTO_SERVERS` hook variable carries the colon-separated list of
    servers that actually accepted an article this run (derived from
    `PostedSegment::server_idx` on the real posted results); `PESTO_SERVER`
    is kept as the first entry for backward compatibility. Available in
    both the `pesto` CLI hooks and `upapasta`'s hook context.
  - `history.jsonl`'s `server` field now records the actual server(s) used
    instead of only the configured primary.

---

## [0.3.56] — 2026-07-15

### Changed
- **The streaming `--check` queue is now partitioned per configured server**
  instead of sharing one queue across every check worker. In a multi-server
  (failover) config, articles for different providers used to interleave in
  a single shared queue, so a worker's connection would `retarget` — a full
  reconnect + re-auth — on almost every item once two providers' articles
  were mixed. Each worker now has a "home" server (round-robin across the
  configured list) and drains its own queue first, only stealing a ready
  item from another server's queue once its own is empty — so every
  server's backlog still gets drained even with fewer check connections
  than servers, without paying for a reconnect on every STAT.
- **A STAT failing due to a connection error (not a plain "article not
  found") is now visible in the UI.** It used to be silent — only a
  `tracing::warn!`, a no-op unless the user ran with `-v`/`--session-log` —
  so a run of connection-error retries was indistinguishable from a hang.
  `ProgressEvent::CheckRetrying` now carries a `reason` ("article not
  found" vs. "connection error"), shown in both the panel and plain-text
  renderer.
- **The check panel's retry line is now a live countdown** ("connection
  error — retry 1/3 in 14s" counting down each redraw) instead of a static
  string that got wiped by the next resolved article from any other
  worker — it used to disappear almost immediately with more than one
  check worker active, which is the common case.
- **Reposted articles now have a persistent counter** in the check panel
  (and the plain-text renderer), instead of only a one-line `Status`
  message shared — and instantly overwritten — by every other kind of
  status text in the app.

---

## [0.3.55] — 2026-07-14

### Fixed
- **The terminal dashboard printed raw ANSI/VT100 escape codes as garbled
  text instead of a redrawn panel on legacy Windows consoles**
  (`conhost.exe`, PowerShell/cmd hosts without Windows Terminal), because
  `ENABLE_VIRTUAL_TERMINAL_PROCESSING` is off by default there and `pesto`
  never enabled it before writing cursor-movement and color sequences. The
  renderer now attempts to turn on VT processing on Windows before drawing,
  and falls back to the existing escape-free plain-text renderer (one line
  per tick, no cursor movement) whenever that can't be confirmed — instead
  of spamming unreadable output. This was very likely the real cause behind
  reports of the streaming `--check` phase "hanging" or being slow on
  Windows: the check panel was progressing normally, but the broken redraw
  made it unreadable.

---

## [0.3.54] — 2026-07-14

### Fixed
- **`PESTO_GROUP`/`PESTO_GROUPS` (post-upload hooks), history records, and
  completion notifications always reported the *first* entry of the
  configured `groups` list**, even though `pick_post_group` actually posts
  every run to one group chosen at random from that list (by design, so a
  single upload stays together in one group while the footprint spreads
  across groups over many runs). Hooks, `history.jsonl`, and Discord/ntfy
  notifications now report `outcome.groups` — the group(s) actually posted
  to — instead of re-reading the static config. A consolidated `--season`
  NZB's post-hook reports the union of groups actually used across its
  episodes instead of the config's static list, for the same reason.
- **The streaming `--check` queue could `STAT` an article against the wrong
  server in a multi-server (failover) config**, since `check_worker` picked
  a server purely from `worker_idx % servers.len()` — with no relation to
  which server actually accepted that article's `POST` — and
  `PostedSegment` never recorded that in the first place. With more
  failover servers configured than `check_retries` (default 3), or simply
  an unlucky worker/server pairing, this could permanently miss the server
  that actually has the article: it gets reported "missing" (surfaced to
  the user as unconfirmed) and reposted as a needless duplicate, even
  though the original is sitting on the network untouched.
  `PostedSegment` now carries `server_idx` (the server actually used, set
  at the point of a real `POST`), and the check queue retargets its
  connection to that exact server before every `STAT` — falling back to
  the existing rotate-and-retry behavior only if that server turns out to
  be genuinely unreachable.

---

## [0.3.53] — 2026-07-14

### Changed
- **The check queue reuses the upload's connections once posting finishes**,
  instead of leaving them idle while a small dedicated pool drains whatever
  backlog is left on its own. The dedicated pool is sized for running
  *alongside* an active upload (where POST dominates the cost and STAT is
  comparatively cheap); a fast upload or a slow/high-latency check path can
  leave a real backlog once posting is done, and there's no reason not to
  reuse connections that just went idle to clear it quickly.
- **Fixed the auto-derived check pool taking a disproportionate share of a
  small `--connections` total.** It was a flat "up to 4", which is a
  sensible ~8% at a real-world `connections=50` but tried to reserve 3 out
  of a 4-connection total — starving the upload that actually matters. The
  pool now scales as a fraction of the total (~8%, still capped at 4)
  instead of a flat number, so `-n 4` reserves 1 for checking (not 3), while
  `-n 50`/`-n 200` behave the same as before (4).

---

## [0.3.52] — 2026-07-14

### Changed
- **The streaming check queue now gets its own bordered box in the terminal
  panel, right under the upload box**, instead of a single unboxed line near
  the bottom of the screen. It now also shows how many posted articles are
  still waiting on a STAT confirmation (`N verified · M pending`), so it's
  visible that the queue is keeping up with the upload rather than falling
  behind.
- **`--check-connections`'s auto-derived default is now carved out of
  `--connections`, not opened on top of it** — `-n 50` means 50 connections
  to the server total (46 for posting, 4 for checking), since that total is
  frequently a hard provider-enforced cap. An *explicit* `--check-connections`
  is still additive, since that's a deliberate separate budget the user
  stated on purpose. If `--connections` is too small to spare any for
  checking (e.g. `-n 1`), checking is silently skipped for that run rather
  than exceeding the configured total.

### Fixed
- **The upload progress percentage visibly jumped backwards partway through
  a PAR2-enabled upload**, once PAR2 encoding finished and its recovery
  volumes were queued as additional segments to post. The byte total was
  already pre-seeded with a rough PAR2 size estimate to avoid this, but the
  *segment* total (which the percentage is actually based on) had no such
  estimate and simply jumped by the real PAR2 segment count. Both totals are
  now seeded with an exact (not estimated) PAR2 geometry computed up front
  with the same slice-sizing formula the encoder itself uses — since the
  PAR2 redundancy percentage and input sizes are already known before
  encoding starts, the real numbers don't need to wait for the encoder to
  finish to be known.

---

## [0.3.51] — 2026-07-14

### Changed
- **`--check` now runs as a streaming background queue during the upload,
  and is on by default.** Investigation on two independent Newshosting
  ingest endpoints (US and NL) confirmed a small, consistent rate of
  articles that POST cleanly (`240`) but are never `STAT`-findable is a
  structural characteristic of posting at volume — not a `pesto` bug — and
  that `nyuu` "never fails" only because it checks and reposts by default,
  as a background queue running concurrently with the upload
  (`check.delay`/`check.tries`/`check.postRetries` in its `config.js`),
  rather than pesto's old model of a single STAT sweep that only started
  after 100% of segments had posted. `pesto` now does the same: each posted
  article is queued for a STAT check `--check-delay` seconds later (default
  lowered 30s → 5s, matching `nyuu`), on a small dedicated connection pool
  (`--check-connections`, default a handful rather than the full upload
  connection count), while posting keeps going. Misses are reposted under a
  fresh Message-ID and re-checked automatically. This removes the serialized
  end-of-run wait the old sweep added on every large upload.
- `upapasta` (via `pesto::upload::run_upload`) now gets the same
  multi-attempt repost robustness the CLI always had — previously it only
  got a single repost pass instead of the full `--check-post-retries`-bounded
  behavior.

### Removed
- **`--verify`**: superseded by the streaming check above. Its guarantee
  (nothing is reported as posted before confirmation) is preserved — the
  run doesn't return until the streaming check queue has fully drained —
  without `--verify`'s per-article round-trip cost, which forced posting
  sequential and killed throughput.

---

## [0.3.50] — 2026-07-14

### Fixed
- **A multi-part file's last segment never carried the whole-file CRC-32**:
  found by comparing `pesto`'s yEnc article construction against `nyuu`'s,
  which always includes a `crc32=` field (the aggregate CRC-32 of the entire
  file) on the `=yend` line of the last part, alongside the per-part
  `pcrc32=` every segment already carries — `pesto` passed `None` for this
  unconditionally, on all three post/repost paths. This wasn't the cause of
  the missing-article investigation (at most one segment per posted file can
  be "the last one", far fewer than the simultaneous failures observed
  across many uploads), but it's a real yEnc spec-completeness gap, now
  closed: the whole-file CRC-32 is computed once per file and carried
  through every post and repost path.

---

## [0.3.49] — 2026-07-14

### Fixed
- **Articles genuinely posted but never findable via `STAT`**: found by
  comparing against `nyuu` on Newshosting, some servers substitute their own
  Message-ID at accept time and echo the *actual* one used in the `240`
  response text instead of confirming the client-supplied one. `pesto` only
  checked the response code, ignored the text, and kept tracking the ID it
  generated — meaning `STAT` (and the `.nzb`) referenced an ID the server
  never actually stored anything under. This wasn't a server-side drop; it
  was `pesto` tracking the wrong ID. `nyuu` has handled this since 2016 (its
  `RE_POST` matcher). `pesto` now parses the `240` response and adopts the
  server's returned Message-ID whenever it differs from the one sent, across
  every post path (initial post, pipelined post, `--check`'s repost pass,
  and the end-of-run failed-task retry).

---

## [0.3.48] — 2026-07-13

### Fixed
- **A PAR2 segment that came up missing during `--check` could never be
  reposted**: the PAR2 temp directory (holding the intermediate `.par2`
  files generated for a normal, non-`--par2-only` run) was deleted as soon
  as the main post loop finished — before `--check`'s repost pass and the
  end-of-run failed-task retry, both of which run afterward and need to
  re-read a segment's source file from disk to repost it. Any PAR2-file
  segment that STAT couldn't find was therefore permanently unrepostable
  ("cannot open file: No such file or directory"), regardless of
  `--check-post-retries`. Confirmed via `-vvv --log-file` trace on a real
  upload. Cleanup now happens once the entire run — including all repost
  passes — is done. `.7z`/`.zip`/`.rar` compression temp files were never
  affected; their cleanup was already correctly placed at the end of the
  run.

---

## [0.3.47] — 2026-07-13

### Fixed
- **`--verify` had the same cursed-Message-ID risk as `--check`'s repost
  pass**: its inline per-article retry, triggered when a `STAT` right after
  posting comes back empty, reused the original Message-ID. Now generates a
  fresh one on every retry, same reasoning as the `--check` fix in 0.3.46.
- **The end-of-run retry could silently defeat `--verify`'s guarantee**:
  `repost_failed_tasks` (which runs for *any* segment left failed after the
  main post pass, including ones `--verify` gave up on) treats a `240`/`441`
  POST response as proof of success, with no `STAT` check of its own — that's
  correct for its original connection-drop use case, but for a segment that
  landed here specifically because `--verify` couldn't confirm it, silently
  counting the blind repost as "recovered" would ship it into the `.nzb`
  without ever actually confirming it. When `--verify` is set, recovered
  segments now get a quick single-attempt `STAT` check before counting as
  recovered; anything still missing stays a real failure instead.

---

## [0.3.46] — 2026-07-13

### Fixed
- **A repost could get permanently stuck on the same cursed Message-ID**:
  `--check`'s repost pass reused the original Message-ID on every attempt.
  Real-world observation shows some servers register an ID in their dedup
  history at `240`-accept time regardless of whether the article body
  actually lands in the readable spool — if that happens, every future
  repost under the *same* ID gets a genuine-looking `240` again without the
  article ever becoming `STAT`-findable, not even hours later. Reposts now
  use a freshly generated Message-ID on every attempt instead, giving each
  one an independent chance of landing correctly.

### Changed
- **Repost is now parallelized** across the same number of connections as
  the STAT check pass (`--check-connections`, default: the upload connection
  count) instead of a single sequential connection. Reposting a large batch
  one article at a time could eat most of `--check-delay` by itself, leaving
  little of that window for the server to actually store the article before
  the follow-up STAT pass ran.

---

## [0.3.45] — 2026-07-13

### Fixed
- **Windows users following `--help` couldn't find their config file** (#43):
  `--help` unconditionally told everyone to use `~/.config/pesto/config.toml`,
  but the Windows build only ever checks `%APPDATA%\pesto\config.toml` — a
  config placed at the documented path was silently ignored there. `--help`
  now states the correct path per OS, and when no config is found at the
  resolved default location, `pesto` prints exactly which path it checked
  instead of silently falling back to CLI-only defaults.
- **History, NZB archiving and session logs silently did nothing on native
  Windows**: `catalog_dir()` re-derived the default catalog directory from
  `$HOME`, which native Windows (cmd/PowerShell) doesn't set — it uses
  `%APPDATA%` instead, same as the config file's own default path. It now
  reuses that shared resolution instead of drifting from it.

---

## [0.3.44] — 2026-07-13

### Added
- **`--allow-incomplete-nzb` / `posting.allow_incomplete_nzb`**: `pesto`
  already refused to write the `.nzb` when a segment failed to POST after
  all retries, but that guard never covered the separate case of an article
  `--check` confirmed missing on the server after every
  `--check-post-retries` round — the `.nzb` was written anyway, post-upload
  hooks ran, and any indexer/notification wired to those hooks reported the
  release as complete even though it referenced content the server never
  confirmed was retrievable. `pesto` now refuses to write the `.nzb` and
  skips post-upload hooks in that case too, unless `--allow-incomplete-nzb`
  is explicitly passed (e.g. when PAR2 recovery is expected to cover the
  gap); the process still exits non-zero either way.

### Fixed
- **A `441` "already exists" rejection on repost was wrongly counted as
  success**: `--check`'s repost pass re-posts a confirmed-missing article
  under its original `Message-ID`, and (like the original post's own retry
  logic) treated a `441` duplicate rejection as proof the article was
  already there. That assumption doesn't hold here — the server's dedup
  history can remember a Message-ID from an accept that never actually
  landed in the readable spool (a "ghost" article), in which case every
  repost attempt gets rejected as a duplicate of nothing, forever, while
  being misreported as "reposted successfully". `--check`'s repost path now
  requires a genuine `240` accept; only the original post and the
  connection-drop retry (`repost_failed_tasks`) still treat `441` as success,
  since that assumption is correct for them.

---

## [0.3.43] — 2026-07-12

### Fixed
- **`441` rejection with "Message-ID is not unique" wording treated as a hard
  failure**: when a connection drops right after the server accepts an
  article but before the `240` confirmation is read, a retry re-sends the
  same article and gets rejected as a duplicate. Pesto already recognized
  this as an already-posted success when the server's `441` text mentioned
  `435`/"already exists" (#23), but some servers instead phrase it as a
  non-unique Message-ID with neither of those. That variant was retried
  against the same rejection until attempts were exhausted, marking an
  already-successful segment as failed. `already_exists()` now also matches
  "not unique".

---

## [0.3.42] — 2026-07-11

### Added
- **`output.no_hooks` config field**: every other `--no-*` flag had a matching
  `config.toml` field (`--no-history` ↔ `output.history`, `--no-archive` ↔
  `posting.no_archive`, …) except `--no-hooks`, which previously had to be
  passed on every single CLI invocation. Setting `no_hooks = true` under
  `[output]` now makes it the persistent default; the CLI flag still works
  and overrides the config value. (#42)

### Fixed
- **`.ps1` hook scripts hardcoded Windows PowerShell 5.1, breaking the bundled
  `generic-indexer.ps1` example**: the hook runner always launched `.ps1`
  scripts via `powershell` (PS 5.1), which does not support the `-Form`
  parameter of `Invoke-RestMethod` (added in PS 6.0). The bundled example uses
  `-Form` for both the ImgBB screenshot upload and the indexer submission, so
  every upload on a stock Windows install (no `pwsh` installed) failed with a
  misleading "cannot find a parameter that matches parameter name 'Form'"
  error — with all 6 screenshots silently dropped. Fixed two ways: pesto now
  prefers `pwsh` (PowerShell 7+) when it is on `PATH`, falling back to
  `powershell` otherwise; and the bundled `generic-indexer.ps1` /
  `generic-indexer.bat` examples no longer depend on `-Form` at all, so they
  work correctly on a stock Windows install with no optional PowerShell
  version. (#41)

---

## [0.3.41] — 2026-07-10

### Added
- **Round-aware progress events for post-check repost**: consumers had no way
  to tell which `--check-post-retries` round was in flight or how many
  articles it actually recovered — the JSON stream only carried a generic
  `check_done{failed}` per round, indistinguishable from the initial check,
  and the terminal UI had no equivalent status at all. Added
  `repost_round_started{round,max_rounds,missing}` and
  `repost_round_done{round,max_rounds,reposted,still_missing}` JSON events,
  and matching terminal check-bar status text
  (`↻ reposting N missing article(s) — round X/Y`).

---

## [0.3.40] — 2026-07-10

### Fixed
- **Post-check repost always failed with a premature EOF**: `repost_missing_segments`
  read `seg.bytes` (the wire size — headers + yEnc-encoded body, only meant for
  the NZB `<segment bytes="...">` attribute) as if it were the number of raw
  bytes to re-read from the source file. yEnc encoding only grows data, so this
  always over-read past the actual segment and failed with "early eof",
  meaning **every** post-check repost silently failed regardless of the
  0.3.39 `file_path` fix — the two bugs were stacked on the same code path.
  The raw read length is now derived from `seg.file_size` and the configured
  article size, the same way the already-correct `repost_failed_tasks`
  (end-of-run retry) computes it. Caught by a new end-to-end test
  (`tests/check_post_retries.rs`) that runs the actual compiled binary
  against a mock NNTP server and drives a real repost.

---

## [0.3.39] — 2026-07-10

### Fixed
- **Post-check repost couldn't find the source file off a flat working
  directory**: `repost_missing_segments` rebuilt the path to re-read from with
  `PathBuf::from(&seg.file_name)` — the *published* name, not a real path —
  the same bug already fixed for the end-of-run retry path (`FailedTask`) in
  0.3.24 (#23), but never applied here. Whenever the process CWD didn't happen
  to match the source layout (direct CLI use outside the upload directory,
  directory-mode uploads), the repost silently failed to open the file and
  the article stayed missing, failing the whole upload even though nothing
  was actually wrong with the source data. `PostedSegment` now carries the
  absolute `file_path` alongside `file_name`, populated at every construction
  site, and the repost path reads from it directly.

### Added
- **`--check-post-retries`** [config: `posting.check_post_retries`, default
  `1`]: the post-check repost/reverify cycle now loops up to this many rounds
  instead of giving up after a single repost + reverify pass. Mirrors nyuu's
  `check-post-tries`. Raise this on providers with slower or less reliable
  propagation where one repost round isn't enough to clear transient misses.
  As part of this, the reverify pass after each round now re-checks only the
  segments that were actually reposted instead of the full article set, so
  cost scales with the shrinking missing set instead of the total upload
  size.

---

## [0.3.38] — 2026-07-09

### Fixed
- **Hook scripts in `hooks/` could run twice, with no way to disable a
  backup copy** — the v0.3.36/v0.3.37 `.ps1` fix made scripts in
  `~/.config/pesto/hooks/` actually start on Windows, which surfaced a
  latent gap: `post_hooks` entries and the `hooks/` directory scan never
  checked against each other, so a script referenced by both ran twice per
  upload, and any backup/legacy script left in `hooks/` ran silently on
  every upload (#40).
  - pesto now warns when a `post_hooks` entry resolves to a script inside
    `hooks/`, since it will also be picked up by the directory scan.
  - Files ending in `.disabled`, `.off`, `.bak`, or `.old` (or living in a
    `disabled/` subfolder) are now skipped by the directory scan, so old
    copies can safely sit next to the active script.
  - The directory scan now logs a summary (`discovered N hook script(s) in
    <dir>`) before running anything, instead of only showing each script as
    it runs.
  - The bundled `generic-indexer` example hooks no longer instruct users to
    both copy the script into `hooks/` and reference it via `post_hook`.

---

## [0.3.37] — 2026-07-08

### Fixed
- **`.ps1` hooks still failing on Windows after 0.3.36** — the fix in 0.3.36
  only touched the `pesto::hooks` library module. The `pesto` CLI binary has
  its own separate `run_hooks_dir`/`run_pre_hooks_dir` functions that never
  called into that module, so the CLI kept invoking `.ps1` scripts directly
  and hitting `os error 193`. Applied the same `powershell.exe -File` wrapping
  in `bin/pesto.rs`, where the CLI actually runs hook scripts.

---

## [0.3.36] — 2026-07-08

### Fixed
- **`generic-indexer.bat` example hook** — the file was checked into the repo
  with LF-only line endings, which breaks `cmd.exe`'s parser for multi-line
  `if (...)`/`for (...)` blocks (`". was unexpected at this time."`). Added
  `.gitattributes` forcing CRLF on checkout for `*.bat`/`*.ps1`.
- **`.ps1` hook scripts failing to start on Windows** (`os error 193`, "%1 is
  not a valid Win32 application") — `CreateProcess` has no association for
  `.ps1` files, unlike `.exe`/`.bat`/`.cmd`. `run_script` now invokes `.ps1`
  hooks through `powershell -NoProfile -ExecutionPolicy Bypass -File <path>`
  on Windows.

---

## [0.3.35] — 2026-07-01

### Fixed
- **JSON progress output now matches the terminal renderer's accuracy**
  (`--output-format json`):
  - `progress_pct` is now computed from bytes (`done_bytes`/`total_bytes`)
    instead of segment counts, and `total_bytes` is pre-seeded with the same
    PAR2 byte estimate the terminal panel already used
    (`Started.par2_bytes_hint`), absorbing the real PAR2 segments as they
    arrive via `QueueExtended` instead of adding on top. Previously the JSON
    stream tracked segments with no PAR2 pre-seed, so `progress_pct` visibly
    dropped once PAR2 segments were queued.
  - Added `par2_encode_started` / `par2_encode_progress` JSON events (mirrors
    of `Par2EncodeStarted` / `Par2InputProgress`), which were previously only
    rendered in the terminal UI and silently dropped in JSON mode. Consumers
    can now show real progress for the PAR2 computation phase, not just the
    write phase (`par2_write_started` / `par2_slice_written`).

---

## [0.3.34] — 2026-06-30

### Added
- **NNTP keepalive** — workers send `MODE READER` on idle connections to prevent
  server-side disconnections during PAR2 computation, check-phase waits, and
  `--each` transitions. Configurable via `[server] keepalive` (default 60 s;
  set to `0` to disable). Workers poll independently so no connection blocks
  another.

- **Multi-hook support** — `pre_hook` / `post_hook` config fields now accept a
  list of strings (`pre_hooks` / `post_hooks`). Single-value configs remain
  fully backward-compatible (old scalar fields are merged into the array at
  parse time). The CLI flags `--pre-hook` and `--post-hook` can be repeated to
  register multiple hooks in one invocation.

- **Newznab dedup hook example** — `examples/hooks/newznab-dedup.sh` added as a
  reference implementation for checking an upload against a Newznab indexer
  before posting.

### Fixed
- **NFO selection logic** — flat movie folders (single MKV at root alongside
  subtitles/NFO) now run `mediainfo` on the root video instead of the generic
  folder tree. Course and collection folders (videos nested in subdirectories)
  continue to use the folder NFO. Series detection (`S01` / `S01E01` patterns)
  still takes priority.

- **Merged season NZB tags** — `run_merge_season` now reads `nzb_tags` from the
  config file or `--nzb-tag` CLI flags instead of always writing an empty tag
  list. Fixes silent tag omission in merged season NZBs (#26).

- **Segment repost group targeting** — `repost_missing_segments` now posts to
  the groups selected for the upload run (`outcome.groups`) instead of all
  configured groups (`config.groups`). Previously timed-out segments retried
  at end-of-run were cross-posted to every configured newsgroup, making the NZB
  inconsistent with the articles actually on the server.

### Changed
- **Structured trace logging** — upload trace log now includes `file=`,
  `segment=`, `conn=`, `attempt=`, and `retries=` fields for machine-readable
  parsing.

---

## [0.3.33] — 2026-06-27

### Added
- **Hook environment variables expanded** — post-upload and pre-upload hooks
  now receive five additional variables alongside the existing set:
  - `PESTO_CATEGORY` — value of `--nzb-category` (empty string when not set);
    useful for passing the Newznab category code directly to indexer API calls
    without parsing the NZB file.
  - `PESTO_GROUPS` — colon-separated list of all newsgroups (previously only
    `PESTO_GROUP` exposed the first one).
  - `PESTO_NZB_NAME` — value of `--nzb-name` (empty string when not set).
  - `PESTO_OBFUSCATE` — obfuscation mode in use: `none`, `full`, or `paranoid`.
  - `PESTO_PAR2` — PAR2 redundancy percentage (e.g. `10`).
  - `PESTO_TAGS` — space-separated list of NZB tags set via `--nzb-tag`
    (empty string when none).

- **Pre-upload hook directory** — executable scripts placed in
  `~/.config/pesto/pre-hooks/` now run automatically before every upload in
  alphabetical order, matching the post-hook directory behaviour. The directory
  is suppressed by `--no-hooks`; the `--pre-hook` flag and `output.pre_hook`
  config value are not affected.

### Fixed
- **`--no-hooks` now also leaves `--pre-hook` / `--post-hook` running in the
  `pesto` CLI**: the library side was aligned in 0.3.31, but the CLI binary still
  blocked both explicit hooks behind the `--no-hooks` guard. Explicit hooks now
  always run; `--no-hooks` disables only the executable scripts in
  `~/.config/pesto/hooks/` and `~/.config/pesto/pre-hooks/`.

### Docs
- Pre-upload hook section updated: documents the `pre-hooks/` directory,
  clarifies `--no-hooks` scope, and adds the full list of env vars available
  to pre-hooks (`PESTO_GROUPS`, `PESTO_CATEGORY`, `PESTO_NZB_NAME`,
  `PESTO_OBFUSCATE`, `PESTO_PAR2`, `PESTO_TAGS`).

---

## [0.3.31] — 2026-06-25

### Fixed
- **Release label truncated for directory inputs** — `file_stem()` strips
  everything after the last dot, so a release like
  `Show.S01.NTSC.DVD.DD5.1-Group` posted as a directory would have its label
  (and therefore `PESTO_NAME`, NZB filename, and NFO filename) truncated to
  `Show.S01.NTSC.DVD.DD5` at the hook stage. The fix applies `file_stem()`
  only when the input path has a recognised media or archive extension (mkv,
  mp4, avi, ts, m2ts, iso, rar, zip, 7z, …); directory inputs and names
  without such an extension use the full `file_name()` unchanged.

- **PAR2 file descriptions correct for directory uploads**

  1. *Wire name stripping*: PAR2 File Descriptions and yEnc subjects now use
     the path relative to the release root (first component stripped).
     Download clients place all files in the release folder; `par2 repair`
     run from inside that folder can now find files without an extra path
     prefix. File IDs are computed consistently so the pre-sort order and
     the written packets agree.

  2. *Zero-byte file hash alignment*: files with `size == 0` were never fed
     to the PAR2 worker, so `worker.finish()` returned one fewer hash than
     there were files. All File Descriptions for files sorted after the empty
     file received the wrong `file_len` and md5 values, producing
     `"Incorrectly sized verification packet"` errors in par2cmdline. The fix
     inserts a synthetic `FileHashes` entry (md5 of the empty string,
     `length = 0`) at the correct position without affecting the RS encoder.
     The IFSC packet for empty files now correctly carries zero checksums, as
     required by the PAR2 spec.

- **Obfuscated uploads: 0-byte files use their real name on the wire** —
  download clients identify obfuscated files via md5_16k matching and cannot
  match empty files. Since a 0-byte file has no content to protect, pesto now
  publishes it under its real wire name even in `--obfuscate` mode, so the
  client can at least derive the correct filename from the article subject.

### Added
- **Warning for releases containing 0-byte files** — download clients identify
  obfuscated files by their md5_16k hash and cannot match empty files, so they
  end up misplaced after download. pesto now emits a `status` warning at the
  start of the upload listing the affected files and suggesting
  `--compress=rar` or `--compress=7z` as a clean alternative. The upload
  proceeds normally; nothing is blocked.

- **`generic-indexer` hook: automatic screenshots for video releases** — when
  the uploaded file is a video (mkv, mp4, m2ts, etc.), the hook now captures
  6 evenly-spaced frames via `ffmpeg` (at 10 / 24 / 38 / 52 / 66 / 80 % of
  the total duration, avoiding intros and credits), uploads each frame to
  ImgBB, and passes the resulting URLs to the indexer via the
  `screenshot_urls` field. Screenshots are captured at the video's **native
  resolution** (no forced rescaling). If `ffmpeg`, `ffprobe`, or `jq` are not
  available, a warning is printed and the hook proceeds without screenshots.
  The ImgBB API key is set at the top of each script. Implemented for all
  three variants: `generic-indexer.sh`, `generic-indexer.ps1`, and
  `generic-indexer.bat`.

---

## [0.3.30] — 2026-06-23

### Fixed
- **NNTP write operations now respect the configured `timeout`**: all
  `write_all` and `flush` calls in `Connection` are now wrapped in
  `tokio::time::timeout(read_timeout, …)`. Previously, when a server silently
  dropped a TCP connection (no FIN/RST), writes would stall for the OS TCP
  retransmission timeout — ~2 minutes on Windows, up to ~15 minutes on Linux —
  regardless of the `[server].timeout` setting. The user-configured timeout now
  bounds both reads and writes uniformly. A timed-out write surfaces as
  `"NNTP write timed out after {N}s (connection likely dead)"`. Affected paths:
  `enqueue_post`, `flush_pipeline`, `post_parts`, `post`, and `send_command`
  (AUTHINFO / STAT / QUIT). Reported by **Johnmde** (issue #30).

---

## [0.3.29] — 2026-06-23

### Fixed
- **Default pipeline depth changed from adaptive to 1**: pesto was pipelining
  `POST` commands — sending `POST\r\n` plus the article body in one burst
  without waiting for the server's `340` response. This violates RFC 3977 and
  caused strict servers such as Newshosting to reject every pipelined article
  with `441 Posting Failed. Article header field contains invalid characters`.
  The first article (posted sequentially during the adaptive warm-up) always
  succeeded, making the failure pattern hard to diagnose. The fix sets
  `pipeline_depth = 1` as the new default: each connection posts one article at
  a time in strict request-response order. Throughput is unchanged because it
  comes from the pool of parallel connections, not from intra-connection
  pipelining. Users who need higher depth for high-latency links can still set
  `pipeline_depth` explicitly in `config.toml`. Thanks to **Brimm** for
  reporting the issue and providing test credentials that isolated the root cause.

---

## [0.3.28] — 2026-06-23

### Changed
- **BDInfo is now a pure Rust library dependency**: Blu-ray disc analysis is
  now performed by [`bdinfo-rs-core`](https://github.com/agentjp/bdinfo-rs)
  (LGPL-2.1) linked directly into pesto. The previous subprocess-based backends
  — `go-bdinfo` and `BDInfoCLI-ng` (.NET 8) — have been removed entirely. No
  external BDInfo tool needs to be installed.
- **Minimum Rust version bumped to 1.96**: required by `bdinfo-rs-core 1.0.1`.

### Removed
- **`go-bdinfo` and `BDInfoCLI-ng` runtime dependencies**: pesto no longer
  shells out to external BDInfo executables. Playlist selection, stream
  analysis, and QUICK SUMMARY generation all happen in-process via
  `bdinfo-rs-core`. The mediainfo fallback path is kept for the rare case where
  the in-process scan fails (e.g. severely damaged disc structure).

---

## [0.3.27] — 2026-06-22

### Changed
- **BDInfoCLI-ng is now the default BDInfo backend**: pesto now prefers
  [`BDInfo`](https://github.com/tetrahydroc/BDInfoCLI) (tetrahydroc's .NET 8
  fork) over `bdinfo` (go-bdinfo). The tool is tried first; go-bdinfo is kept
  as a fallback. Download pre-built binaries from the
  [Releases page](https://github.com/tetrahydroc/BDInfoCLI/releases).
- **Scan only the main playlist with BDInfoCLI-ng**: pesto passes the playlist
  selected by `find_main_mpls` directly to `BDInfo -m`, scanning only the main
  feature instead of the whole disc.

### Fixed
- **Wrong playlist passed to BDInfoCLI-ng on seamless-branch discs**: the
  initial implementation relied on BDInfo's own playlist sorting (`-l`), which
  orders by total duration and can put seamless-branch playlists ahead of the
  actual main feature (e.g. Drive 2011 DUAL: 00006.MPLS at 3h17 vs 00000.MPLS
  at 1h40). BDInfoCLI-ng now uses the same `find_main_mpls` heuristic as the
  mediainfo fallback path, which selects by mediainfo-reported duration and is
  already tested against this class of disc.

---

## [0.3.26] — 2026-06-22

### Added
- **BDInfo integration for Blu-ray NFO generation**: when
  [`bdinfo`](https://github.com/autobrr/go-bdinfo) is installed and in `PATH`,
  pesto uses it to generate Blu-ray NFO sections instead of `mediainfo`. BDInfo
  automatically selects the main feature playlist, reports all audio and
  subtitle streams with correct language tags, and produces a compact summary.
  Install with `go install github.com/autobrr/go-bdinfo/cmd/bdinfo@latest`.
- **Binary MPLS parser** (`parse_mpls`, `parse_stn_table`): when BDInfo is not
  available, pesto parses the main `.mpls` file directly to extract PID→language
  mappings and injects `Language` tags into the `mediainfo` output for any
  stream that is missing them.
- **Warning when BDInfo is absent**: if `bdinfo` is not found, pesto prints a
  message to stderr advising installation for accurate Blu-ray NFO output.

### Fixed
- **Phantom `=== Blu-ray Disc: BDMV ===` section**: `BDMV/BACKUP/index.bdmv`
  (a mandatory copy required by the Blu-ray spec) was being treated as a second
  disc root, producing a spurious `[no playable stream found]` section in every
  Blu-ray NFO. The `BDMV/BACKUP/` subtree is now skipped during disc-root
  detection.
- **Missing `Language` tags on audio and subtitle streams**: NFOs were generated
  by running `mediainfo` on the raw `.m2ts` stream file, which does not carry
  language metadata. Language information on Blu-ray lives in the `.mpls`
  playlist. pesto now runs `mediainfo` on the main feature `.mpls` (selected by
  longest duration), and the MPLS parser supplements any remaining gaps.
- **Wrong playlist selection by file size**: the previous heuristic picked the
  largest `.mpls` by file size, which could select short looping playlists
  (e.g. a 252-clip seamless-branch playlist on Top Gun: Maverick) over the
  actual main feature. Selection is now based on duration via `mediainfo`,
  matching the approach used for DVD title set selection.

### Fixed (parmesan)
- **PAR2 padding inflation on Blu-ray / DVD disc structures**: discs with many
  small files (`.clpi`, `.mpls`, `BDMV` metadata, etc.) much smaller than the
  computed slice size caused each such file to occupy a full slice of zeros,
  inflating the effective parity ratio well beyond what the user requested (a
  10% request could silently produce 20–30% parity). `calculate_geometry` now
  detects this condition — when the padded-to-actual-data ratio exceeds 1.15 —
  and iteratively halves the slice size until the ratio is acceptable or the
  slice count approaches a CPU-cost ceiling (~6 000 slices). Peak memory usage
  is unaffected: recovery buffer memory is proportional to
  `total_slices × slice_size ≈ total_padded_bytes`, which is invariant to slice
  size for a fixed input set.

---

## [0.3.24] — 2026-06-19

### Added
- **nyuu-compatible short flags**: the most common connection flags now accept
  the same single-letter aliases used by nyuu, making it easier to migrate
  scripts and integrate with tools that target nyuu:
  `-s` (`--host`), `-P` (`--port`), `-u` (`--username`), `-p` (`--auth-password`),
  `-n` (`--connections`), `-g` (`--groups`), `-f` (`--from`).
  The `-o` short form for `--out` was already present. Long-form flags are
  unchanged.

### Changed
- **`--no-hooks` no longer suppresses `--post-hook` / `--pre-hook`**: the flag
  now disables only the directory scripts in `~/.config/pesto/hooks/`. Hooks
  passed explicitly via `--post-hook` or `--pre-hook` are unaffected, so you
  can combine `--no-hooks --post-hook <cmd>` to run a single explicit hook
  without triggering the directory scripts.

### Fixed
- **`435 Already exists` is no longer treated as a post failure**: when a
  connection dropped after the server had already accepted an article, the retry
  re-sent the same Message-ID and the server answered `441 … 435 Already exists
  in history`. pesto treated that as a fatal error and burned the full retry
  budget (reconnect + auth + POST) on segments that were already posted. All
  three `441` POST paths now recognise a `435`/"already exists" rejection as
  success (RFC 3977 §6.2.2) and continue. (#23)
- **NNTP reads now have a timeout**: when a TCP connection died silently (no
  RST/FIN), `read_response` blocked until the OS keepalive aborted the socket
  (~4.5 min on Windows, ~2 h on Linux). Each connection now enforces a
  per-command read timeout, configurable via `[server].timeout` (per-server in
  `[[servers]]`), defaulting to a conservative 120 s — generous enough never to
  trip a slow-but-healthy upload. (#23)
- **End-of-run retry can find the source file again**: `FailedTask` only stored
  the published/base file name, so the retry pass did `PathBuf::from(file_name)`
  and resolved it against the current working directory, failing with `os error
  2` unless the CWD happened to be the source folder. It now also stores the
  absolute `file_path` and re-reads from that. (#23)
- **End-of-run retry re-posts with the original Message-ID**: the retry pass
  previously generated a *fresh* Message-ID per attempt, so an article that had
  actually reached the server during the run (lost `240` ack) would be posted a
  second time under a new ID — a duplicate. `FailedTask` now carries the
  original Message-ID and the retry re-uses it, letting the server deduplicate
  via `435 Already exists` (now treated as success). This mirrors nyuu's
  same-Message-ID repost strategy. In-run retries already reused the ID. (#23)

## [0.3.23] — 2026-06-16

### Fixed
- **`--each` no longer emits or reposts orphan `.nfo`/`.nzb` files**: when a
  segment failed during an `--each` upload, pesto still wrote the `.nfo` next to
  the source files (no `.nzb` is produced on failure, so the path fell back to
  the input directory). A later `pesto … --each --resume` then picked that
  `.nfo` up as a new top-level entry and posted it as a standalone release.
  The CLI now generates the `.nfo` only when the upload actually succeeded, and
  `--each`/`--season`/watch enumeration skips any top-level `.nfo`/`.nzb` file
  so a stray artifact is never reposted. `.nfo` files *inside* a release folder
  (e.g. scene releases) are still uploaded as normal content. (#22)

### Added
- **upapasta now writes verbose per-upload session logs**: pesto's internal
  DEBUG traces (NNTP connections, retries, per-segment results) are routed to a
  timestamped file in `~/.config/upapasta/logs/` for each upload, mirroring
  what the pesto CLI already does. All progress events are also written to
  `upload.log` without filtering.

### Fixed
- **Missing articles after check now block NZB writing and hooks**: when the
  post-upload STAT check found missing articles and repost still left some
  unresolved, `run_upload` was writing the NZB and running post-upload hooks
  anyway (incomplete upload sent to indexers). `had_failures` is now set when
  articles remain missing after repost; NZB writing and hooks are skipped, and
  `status=failed` is recorded in the session log summary.
- **Repost logic moved into `run_upload`**: the automatic repost of missing
  articles after check was only implemented in the `pesto` CLI, not in
  `run_upload` (used by upapasta). Upapasta was detecting missing articles,
  logging them, and continuing without reposting. The full repost + second
  STAT pass is now part of `run_upload` so all callers benefit.

### Added
- **CHECK progress bar in the upapasta dashboard**: when the post-upload STAT
  check is running, a dedicated `CHECK` bar appears below the UPLOAD bar showing
  `checked/total articles` with a cyan progress gauge. If missing articles are
  found, the bar turns yellow and shows `Reposting N missing article(s)…` while
  the reposts are in flight.
- **Check events now emit log lines in the dashboard**: `CheckStarted`,
  `CheckDone` (✓ or ✗), `CheckRetrying`, and `CheckWaiting` all produce
  visible lines in the Logs panel so the user can see the outcome without
  inspecting the session log file.
- **Check toggle in the upapasta upload panel**: the post-upload STAT check
  (`check`) is now exposed as a toggleable field in the upload confirmation
  panel (alongside Verify). Toggle with `←→` or `Enter`; the setting is
  persisted across sessions like other upload preferences. Also shown in the
  Effective Upload Settings summary on the Dashboard and the Config overrides
  panel.

### Changed
- **Session log always ends with a one-line summary**: after every upload
  (success, failure, or cancel) a structured summary line is appended to the
  session log file, e.g.
  `2026-06-11T16:20:11Z  summary  status=ok  label="Movie.mkv"  bytes=4321.5MiB  nzb=Movie.nzb`.
  The file is never empty after a run; `tail -1` is a reliable way to check
  the outcome of any past upload.
- **Session logs now record only errors and warnings by default**: the
  per-upload session log (written to `~/.config/upapasta/logs/` and the pesto
  CLI equivalent) was previously fixed at DEBUG level, capturing every NNTP
  command and progress event. It is now fixed at WARN, keeping the log small
  and focused on actionable failures. Pass `-vv` or set `RUST_LOG=debug` when
  full trace detail is needed.
- **Check-phase and retry errors now emit structured log events**: failures
  during the post-upload STAT pass, missing-article reposts, and segment
  retries were previously only written to stderr (`eprintln!`). They now also
  emit `error!`/`warn!` tracing events so the reason is captured in the session
  log.

### Security
- **Credentials and server hostname redacted in all log levels**: the NNTP
  username, server hostname, and server greeting text were logged in plain text
  at DEBUG level (and hostname also at INFO level), appearing in session logs
  and `-vv` output. All sensitive fields now emit `<redacted>`; the password
  masking token is also standardised to `<redacted>` (was `[MASKED]`).

### Fixed
- **Pipeline error messages no longer repeat the first rejection's message-id**:
  when a pipelined batch fails mid-way, articles that never received a server
  response were logged with the same error text (including the message-id) as
  the first rejected article. They now log `"pipeline interrupted after previous
  failure"`, making it clear which article was actually rejected by the server.

### Fixed
- **`check_delay` in the config file now implies `check`**: the post-upload
  STAT check was only auto-enabled when `--check-delay` was passed on the CLI.
  Setting `posting.check_delay` in `config.toml` without an explicit
  `check = true` silently skipped the check; it now enables it, matching the
  documented CLI behaviour. (#17)
- **Every segment of a file now shares one `Date:` header**: in full obfuscation
  with `date = "random"`, the date was resolved once per *segment*, so each
  segment of a file got a different wire timestamp while the `.nzb` records a
  single date per file — the wire and the NZB disagreed for all but the first
  segment. The date is now resolved once per file and threaded through to every
  segment; paranoid mode keeps its per-article dates. Fixed dates and
  retry/repost dates are also preserved exactly instead of being regenerated.
  (#16)

## [0.3.22] — 2026-06-10

### Added
- **Per-upload debug log saved with the history**: every upload now writes a
  DEBUG-level log to `<history_dir>/logs/<timestamp>_<name>.log`, independent of
  the `-v` flag, so any run can be analysed afterwards — including exactly which
  articles a server rejected and why — without reproducing it with `-vv`. Only
  the 50 most recent pesto logs are kept; files that don't match pesto's naming
  (e.g. legacy upapasta logs sharing the directory) are never pruned. Disable
  per-run with `--no-session-log` or permanently with `output.session_log = false`.
- **Per-article `Date` header logged at DEBUG**: each posted article now logs its
  generated `Date:` value next to its `Message-ID`, so `TooOld`/duplicate
  rejections can be traced to the exact timestamp that triggered them.

### Changed
- **`"random"` date window narrowed from 24 hours to 2 hours**: the 24-hour
  window still tripped `441 437 ... TooOld` rejections on some servers (e.g.
  blocknews) for the random subset of articles whose `Date` landed near the old
  end of the window, failing a small group of segments on every obfuscated
  upload. The window is now 2 hours, which stays well inside server acceptance
  limits while still preventing identical timestamps across a batch.

## [0.3.21] — 2026-06-09

### Added
- **Upload flags summary before posting**: a compact settings block is printed
  below the file tree at the start of each upload showing which non-default
  options are active (obfuscation mode, compression format, password, PAR2
  percentage, resume, verify). Only lines that differ from the default are
  shown, so a plain upload produces no extra output.
- **`resume` option documented in `config.example.toml`**: the `[output]`
  section now includes a commented-out `resume = false` entry with a full
  description of the `.pesto-state` sidecar file lifecycle.

### Changed
- **`"random"` date window narrowed to 24 hours**: previously `date = "random"`
  picked a timestamp anywhere in the last 30 days, causing `TooOld` rejections
  on servers with short retention windows. The window is now 24 hours, which
  is safe for all known NNTP servers while still preventing identical timestamps
  across articles in the same batch.
- **Obfuscation automatically enables random dates**: when any obfuscation mode
  is active and no explicit `date` is configured, pesto now defaults to
  `"random"` instead of omitting the `Date:` header. This closes the timing
  side-channel where all articles in an obfuscated batch shared the same
  server-assigned timestamp. Override with `--date now` or a fixed timestamp
  if needed.

## [0.3.20] — 2026-06-09

### Fixed
- **NZB now reflects actual poster and date from the wire**: generated `.nzb`
  files previously always used `config.from` and `SystemTime::now()` regardless
  of what was sent on the wire. In full/paranoid obfuscation mode this produced
  incorrect metadata. `PostedSegment` now carries the `date` timestamp used for
  each article; `nzb::generate` reads it back instead of inventing a fresh
  value. The `poster` field is also taken from the segment's `from` so rotating
  identities in paranoid mode are correctly reflected per `<file>` element.
- **NZB parse preserves poster/date per segment**: `nzb::parse` now populates
  `PostedSegment.from` and `PostedSegment.date` so the parse → generate → parse
  round-trip used by `--merge-season` produces correct output.

## [0.3.19] — 2026-06-09

### Added
- **Automatic retry of upload failures**: segments that fail during the main
  upload run (e.g. `NNTP connection closed by server`) are now automatically
  reposted before the check STAT pass. A fresh `Message-ID` is generated so
  the recovered segment is fully valid. Retries honour the configured
  `retries` and `retry_delay` values.
- **`FailedTask` in `PostOutcome`**: the public API now exposes
  `PostOutcome::failed_tasks` — a typed list of segments that could not be
  posted, carrying enough information for callers to attempt their own retry
  logic.
- **`repost_failed_tasks` public function**: re-posts a slice of `FailedTask`
  values with fresh `Message-ID`s and returns the resulting `PostedSegment`s.

### Changed
- **NZB is not written when segments remain unrecoverable**: if one or more
  segments still fail after all retry attempts, the NZB file is withheld to
  prevent an incomplete NZB from reaching download clients. The resume state
  file is preserved and the exact `--resume` command is printed so the upload
  can be completed later.
- **Exit code 1 on unrecoverable failures**: the process now exits with a
  non-zero code when any segment could not be posted even after retry,
  making the failure visible to scripts, automation, and Sonarr/Radarr hooks.
- Notifications and post-upload hooks are skipped (marked as failed) when
  there are unrecoverable segment failures.

## [0.3.18] — 2026-06-08

### Added
- **`--obfuscate=paranoid` mode** (experimental, hidden from `--help`): every
  individual article gets a unique, freshly generated subject and `From` header,
  making segment grouping by wire metadata impossible. Requires the NZB to
  download. Must be set explicitly; the `--obfuscate` flag alone still selects
  `full`.
- **Per-file `From` rotation in `full` obfuscation**: each file in a batch
  gets a distinct random sender address, improving anonymity across multi-file
  uploads.
- **Variable-length alphanumeric obfuscated names** (schizo-style): subjects
  and yEnc `name=` fields are now 10–30 random `[A-Za-z0-9]` characters
  instead of a fixed 32-character hex string, eliminating the fingerprint that
  made obfuscated posts identifiable.
- **Random TLD in `From` header**: the generated sender domain now uses a
  random 2–5 character alphabetic TLD instead of a fixed list of real TLDs.
- **`PostOutcome.groups`**: the actual newsgroup used for each post is now
  surfaced in the outcome, enabling accurate NZB generation when only one of
  many configured groups is selected per post.

### Fixed
- **NZB `name=` attribute carried an obfuscated filename**: `--obfuscate=full`
  was randomising the `name=` attribute in the generated `.nzb`, breaking
  download clients that rely on it to restore the original filename without
  PAR2. The NZB now always carries the real filename; only the wire subject and
  yEnc `name=` field are obfuscated.
- **NZB `<groups>` listed all configured groups**: the NZB was including every
  group from `config.groups` even when only one was actually used for posting.
  The actual posted group is now written to the NZB.

### Changed
- **`ObfuscateMode::Subject` removed**: the mode that only obfuscated the
  subject (not the yEnc `name=`) has been removed. Use `full` for standard
  obfuscation. (Existing configs using `subject` will need to be updated.)
- **`--obfuscate` without a value now selects `full`** (unchanged from before,
  but now explicitly documented).

### Docs
- Updated `ROADMAP.md` with completed obfuscation milestones.

## [0.3.17] — 2026-06-08

### Added
- **Parallel STAT pass**: the post-upload check now runs N parallel NNTP
  connections instead of a single sequential one. By default the number of
  connections matches the upload connection count (`posting.connections`),
  giving a proportional speedup — 50 connections → ~50× faster check.
  Override with `--check-connections <N>` or `posting.check_connections` in
  `config.toml`.
- **Check progress bar with countdown**: the terminal now shows a live panel
  during the check delay (`waiting for propagation · 28s remaining`) and a
  progress bar during the STAT pass, coloured green on success and red on
  missing articles.

### Fixed
- **Panic in parallel check workers**: `worker_idx` was passed directly as a
  server index, causing an out-of-bounds panic when the number of workers
  exceeded the number of configured servers (the common single-server case).
  Fixed by taking `worker_idx % servers.len()`.
- **Check panel invisible after upload**: the check renderer is a fresh
  `RenderState` with no upload events, leaving `started = false` and causing
  `draw_panel` to return immediately. `CheckStarted` and `CheckWaiting` now
  set `started = true` so the panel renders correctly.
- **`--check-delay` without `--check` was silently ignored**: passing
  `--check-delay <N>` alone now activates the STAT pass automatically.
- **Repost errors now visible in terminal**: per-attempt repost failures are
  emitted as `Status` events so the reason for a failed repost appears in the
  panel instead of only in the debug log.

### Changed
- **Post-upload check retry interval**: increased from 5 s to 20 s between
  each STAT retry.
- **Default `check_retries`**: raised from 2 to 3.
- **Automatic repost of missing articles**: when `--check` finds articles not
  confirmed by the server, pesto re-reads each missing segment from the
  original file, re-encodes it as yEnc, and reposts it with the same
  `Message-ID` so the existing `.nzb` remains valid. A second STAT pass
  confirms the reposts landed.

### Docs
- Added a dedicated **Post-upload check** subsection under *Reliability*
  documenting both verification modes (`--verify` vs `--check`/`--check-delay`),
  retry mechanics, parallel connections, and terminal output.
- Added `--check`, `--check-delay`, `--check-retries`, and
  `--check-connections` to the flags table.

## [0.3.16] — 2026-06-08

### Added
- **Automatic repost of missing articles**: when `--check` finds articles not
  confirmed by the server, pesto now automatically re-reads each missing
  segment from the original file at the correct byte offset, re-encodes it as
  yEnc, and reposts it with the **same `Message-ID`** so the existing `.nzb`
  remains valid without regeneration.
- After reposting, a second STAT pass confirms the articles landed. Terminal
  output reports each step clearly:
  ```
  check: 1 article(s) not found — reposting…
  check: reposted 1/1 article(s)
  check: all article(s) confirmed after repost
  ```

## [0.3.15] — 2026-06-08

### Fixed
- **`--check-delay` implies `--check`**: passing `--check-delay <N>` alone now
  activates the post-upload STAT pass automatically. Previously both flags had
  to be specified together; the delay value was silently ignored without
  `--check`.

### Changed
- **Post-upload check retry interval**: increased from 5 s to **20 s** between
  each STAT retry, giving slow-propagating servers adequate time between
  attempts.
- **Default `check_retries`**: raised from 2 to **3** (covers up to 40 s of
  additional propagation time after `check_delay` expires).
- **Terminal retry feedback**: when an article is not found on a STAT attempt,
  a yellow notice is shown in the check panel:
  `⏳ article not found — retry 1/3 in 20s`. Clears automatically on the next
  progress update.

### Docs
- Added a dedicated **Post-upload check** subsection under *Reliability*
  explaining both verification modes (`--verify` vs `--check`/`--check-delay`),
  the implied-`--check` behaviour, retry mechanics, and the terminal output.
- Added `--check`, `--check-delay`, and `--check-retries` to the flags table.

## [0.3.14] — 2026-06-08

### Fixed
- **`--verify` mode**: `stat()` now normalises angle brackets before sending
  the `STAT` command (RFC 3977 §6.2.4). The sequential verify path was passing
  `Message-ID`s that already contained `<…>`, causing the server to receive
  malformed commands like `STAT <<<id@domain>>>` and reject them as "not found",
  triggering useless retries. Thanks to **@fabricionaweb** for the fix.

### Changed
- **Docs**: removed references to the `curupira.sh` hook example, which is no
  longer shipped in the repository. The `generic-indexer.sh` example is now
  used in all installation snippets.

### Tests
- Added two async unit tests for `nntp::Connection::stat()` covering both
  calling conventions: message-id with and without angle brackets.

## [0.3.13] — 2026-06-05

### Fixed
- **Windows compatibility**: `find_binary` now uses `std::env::split_paths`
  instead of hardcoded `split(':')`, so `7z.exe` and `rar.exe` are correctly
  located on Windows where PATH uses `;` as separator. Also checks `.exe`,
  `.cmd`, and `.bat` extensions on Windows.

## [0.3.12] — 2026-06-03

### Added
- **`pesto --merge-season <dir>`** — offline command that reads all `.nzb` files
  in a directory, groups them by season identifier (`S01`, `S02`, …) and writes
  one combined season `.nzb` per group beside the source files. No server
  connection is required. Each included episode is printed to the terminal with
  its file and segment counts. Useful when a folder was posted with `--each` and
  a combined season NZB is needed after the fact.
- **`pesto::nzb::parse()`** — public function that reconstructs a
  `Vec<PostedSegment>` from an existing `.nzb` document, enabling NZB-level
  tooling without re-posting.

### Changed
- **upapasta season pack retry**: when one or more episodes in a `--season`
  upload fail with segment errors (e.g. server rejects an article with `441`),
  `upapasta` now automatically retries only the failed episodes. Resume state
  (`resume = true`) is forced for every episode in a season pack so that
  already-accepted segments are skipped on retry and only the missing parts are
  re-sent. If every failed episode recovers, the combined season NZB is
  generated and forwarded to the indexer as normal.
- **upapasta Prowlarr HTTP timeout**: increased from 15 s to 90 s to prevent
  spurious timeouts on slow Prowlarr instances.

## [0.3.11] — 2026-05-31

### Removed
- **Newznab indexer upload** (`[output.indexer]`, `--no-upload`). The built-in
  `t=addnzb` POST path had poor real-world server support and could not carry
  an NFO file. Post-upload hooks (e.g. `curupira.sh`, `generic-indexer.sh`)
  cover the same use case with full NFO support and more flexibility.
  The `[output.indexer]` TOML key is still read to supply the Prowlarr URL
  and API key for the upapasta search/download integration.

## [0.3.10] — 2026-05-30

### Fixed
- `--each` / `--season`: NZB files for entries with long release names could
  end up **zero bytes** on disk (the user-visible copy in `--nzb-dir` and the
  archive copy alike). The history archiver truncated the upload name to 80
  characters, which dropped the file extension; the resulting
  `<stamp>_<name>.nzb` path then collided with the canonical archive copy that
  the NZB is already hard-linked to. `hard_link` failed with `EEXIST` and the
  `fs::copy` fallback copied the file onto itself — `O_TRUNC` zeroed the shared
  inode before the source was read. `archive_nzb` now detects when source and
  destination are the same file (device + inode) and skips the copy entirely.

## [0.3.9] — 2026-05-27

### Changed
- NZB files are now placed **next to the uploaded file** by default when
  `nzb_dir` is not configured and `--out` is not passed. Previously they were
  only written to the internal archive (`~/.config/pesto/nzb/`), which left
  no user-visible copy without explicit configuration. This makes `.nzb` and
  `.nfo` behaviour consistent — both now land beside the source files.
- `pesto --config` wizard now includes an **Output** section with two new
  questions: the NZB output directory (blank = next to uploaded file) and
  whether to generate `.nfo` files. The generated TOML always contains an
  `[output]` block with comments explaining the defaults.

## [0.3.8] — 2026-05-27

### Fixed
- NZB stem no longer truncates release names that contain dots (e.g.
  `Show.S01E01.1080p` was previously shortened to `Show`). The stem is now
  derived from `file_name()` for directories and files with multiple dots,
  matching the behaviour described in the inline comments.

## [0.3.7] — 2026-05-27

### Changed
- `--watch` leaves processed entries in place by default. Files are no longer
  moved or deleted after a successful upload unless explicitly configured.

## [0.3.6] — 2026-05-27

### Added
- NZB archive: every upload now writes a canonical copy to
  `~/.config/pesto/nzb/TIMESTAMP_stem.nzb`, ensuring the NZB is never lost
  regardless of `--out` or `nzb_dir` settings.
- `pesto-poster` crate alias and `README.md` symlink for crates.io publish.

### Fixed
- `--watch` settle check prevents uploads from starting before a file has
  finished being written; failed uploads are retried automatically.

### Changed
- `upapasta`: `nzb_conflict` field added to `Config` initializer.

## [0.3.5] — 2026-05-26

### Fixed
- Strip Windows `\\?\` prefix from `mediainfo` **Complete name** field in NFO
  output, which appeared when `canonicalize()` returned an extended-length path
  on Windows.

## [0.3.3] — 2026-05-26

### Fixed
- `mediainfo` now receives the absolute path to the media file (via
  `canonicalize`), so the **Complete name** field in the NFO no longer shows
  a relative-path prefix (`.\` on Windows, `./` on Linux).

## [0.3.2] — 2026-05-25

### Fixed
- `--nfo` now generates the `.nfo` file unconditionally — it no longer
  requires a successful upload. The flag works correctly with `--dry-run`
  and when the upload fails or is cancelled. NFO is a local artifact (reads
  files, runs `mediainfo`) and has no network dependency.
- `mediainfo` failures now produce an actionable message: the error includes
  whether the binary was not found in `PATH` or exited with a non-zero status
  and its stderr output. Previously the failure was silent.

### Changed
- `nfo.rs` gains `tracing` instrumentation (`debug`/`warn`/`info`) throughout
  `generate()`, `generate_season()`, `write()` and `run_mediainfo()`, making
  NFO decisions visible under `--verbose`.

## [0.3.1] — 2026-05-24

### Added
- `bench/` benchmark suite: `yenc.sh`, `par2.sh`, `posting.sh` with shared
  `lib.sh`; produces copy-paste–ready Markdown tables and CSV results per host.
- `bench/yencode.js` moved from root into `bench/` (was `bench_yencode.js`).
- Performance section in `README.md` with yEnc and PAR2 throughput tables vs
  `node-yencode` and `parpar`.

### Changed
- `node_modules/`, `bench_*.sh`, `GEMINI.md` removed from git tracking.
- `.gitignore` updated to cover `node_modules/`, `bench/results/`,
  `bench/par2_out/`, and legacy `bench_*_out/` directories.

## [0.2.24] — 2026-05-23

### Fixed
- Optimized SIMD paths to avoid register spills, improving performance on Intel mobile CPUs (Raptor Lake) from 500 MB/s to 2.1 GB/s.

## [0.2.23] — 2026-05-23

### Performance
- **yEnc Performance Parity (>2.2 GB/s)**:
  - SIMD-accelerated yEnc escaping using `PSHUFB` expansion tables.
  - Refactored encoder to use direct pointer writes, eliminating vector bounds checks.
  - Optimized AVX2 path for 32-byte chunks.
  - Benchmarked to exceed `node-yencode` throughput (reaching ~2200 MB/s on modern CPUs).

### Added
- Comprehensive yEnc benchmark suite vs `node-yencode` (`bench_pesto_yenc_vs_node.sh`).

## [0.2.22] — 2026-05-23

### Changed
- **`parmesan` extracted as a versioned crate (`parmesan-par2 v0.1.0`)**: the
  PAR2 sub-crate now has its own `CHANGELOG.md`, `README.md`, and full
  crates.io metadata. Published independently as `parmesan-par2` (the name
  `parmesan` was already taken on crates.io).

## [0.2.21] — 2026-05-23

### Fixed
- Silenced `dead_code` warnings in `par2/encoder.rs` that appeared after the
  workspace restructure.

### Added
- `GEMINI.md`: Gemini-specific agent guide for contributors using the Gemini
  CLI.

## [0.2.20] — 2026-05-22

### Performance
- **Shuffle2x AVX2 path (`flush_avx2_shuffle2x_work`)**: new default AVX2
  dispatch replaces the plain nibble-shuffle kernel; measured improvement on
  i5-10400 and Intel Ice Lake.
- **8-way unroll for AVX2+GFNI / 4-way for AVX-512+GFNI** (Phase 25e):
  reduces loop overhead on wide SIMD paths.
- **Background flush worker** (Phase 25f): PAR2 I/O no longer blocks the
  encoder pipeline.
- **`--par2-only` bypass** (Phase 25g): article pipeline is skipped entirely
  when only PAR2 generation is requested, cutting startup latency.
- Fixed 210 ms fixed delay on startup caused by `sysinfo::System::new_all()`
  — replaced with a scoped, lazy call.

## [0.2.19] — 2026-05-22

### Changed
- **AVX-512+GFNI PAR2 path enabled in production**: `flush_avx512_gfni` is now
  active by default on CPUs that report AVX-512F + AVX-512BW + GFNI (Intel Ice
  Lake and newer). Previously gated behind the `par2-avx2-gfni-unsafe` feature;
  validated via `gfni_recovery_matches_scalar` on Intel Ice Lake Xeon (AWS m6i).

## [0.2.18] — 2026-05-22

### Added
- **`--no-hooks`**: skip all post-upload hooks for a single run (both
  `--post-hook` commands and scripts in `~/.config/pesto/hooks/`).
  Useful when testing or reposting without triggering hook side-effects.

### Fixed
- **Season NZB folder name**: the consolidated season `.nzb` now includes
  `<meta type="name">` set to the season stem (e.g.
  `Show.S01.1080p.WEB-DL`) so that SABnzbd and NZBGet name the download
  folder after the season pack instead of the first episode.

## [0.2.17] — 2026-05-21

### Added
- **Verbose mode & diagnostics (Phase 26)**
  - `-v` / `--verbose` flag (repeat for more detail: `-v` = INFO, `-vv` = DEBUG,
    `-vvv` = TRACE); backed by `tracing` + `tracing-subscriber` with `RUST_LOG` override
  - `--log-file FILE` redirects log output to a file; terminal panel stays active
  - System info logged at startup: OS, architecture, CPU features (AVX2+GFNI, SSSE3, NEON)
  - NNTP network trace at DEBUG/TRACE: every command sent and response received,
    with per-command round-trip time in milliseconds
  - TLS handshake and server greeting logged at DEBUG
  - Worker pool events at INFO: connecting, authenticated, connection invalidated
  - Upload plan at INFO: file count, segment count, PAR2 geometry, connection pool size
  - Reed-Solomon SIMD path selection logged at INFO (`simd=avx2+gfni threads=6`)
  - Retry and failover decisions logged at WARN with attempt/error details
  - Compression command logged at DEBUG with password arguments masked as `[MASKED]`
  - Per-phase timing: each phase emits `elapsed_ms` + `phase` on completion
    (compress, par2_compute, par2_write, post, check)
  - One-line timing summary at upload completion
  - Network performance summary: segments posted, failed, total retries
  - Terminal panel suppressed automatically at `-vv` when logs share stderr
  - Credentials never appear in log output (`AUTHINFO PASS [MASKED]`)
- **README**: SIMD acceleration table added under PAR2 recovery data section,
  with dispatch chain, benchmark numbers and `--features bench-internals` usage

## [0.2.16] — 2026-05-20

### Added
- **High-Performance PAR2 Encoder**:
  - Implemented AVX-512 + GFNI, AVX2, and SSSE3 optimized paths for Reed-Solomon encoding.
  - 2D parallelization (chunks × recovery blocks) with hybrid CPU detection.
  - Hardware-accelerated CRC32 and memory prefetching.
- **Terminal UI Restructure**:
  - New multi-panel layout with dedicated PAR2 encoding progress bars.
  - Grouped status matrix and sparkline throughput history.
  - Detailed final upload summaries (average speed, total elapsed time).

### Fixed
- Corrected recovery data generation in AVX2/GFNI paths.
- Fixed progress counter resets between files.
- Improved ETA stability by clamping high-bound ranges.

## [0.2.5] — 2026-05-19

### Fixed
- `rust-version` corrected from `1.75` to `1.87` (code already used APIs
  stable since 1.87; clippy MSRV check was failing in CI)
- Removed useless `PathBuf::from()` wrapping in `config.rs` history_dir map
  (clippy `useless_conversion` warning)
- Applied `cargo fmt` to `config.rs`, `history.rs`, `main.rs`, `progress.rs`
  (CI format check was failing)

### Docs
- Published to crates.io as `pesto-poster` (binary name remains `pesto`)
- README: rust-version badge updated to 1.87+; `cargo install pesto-poster`
  documented in Installing section

### Changed
- History catalog location decoupled from the `upapasta` directory; configurable
  via `output.history_dir` (default: `~/.config/pesto`; set to
  `~/.config/upapasta` to share with upapasta).

### Docs
- `config.example.toml` now documents all implemented sections and fields
  (`[notify]`, `posting.date`, `posting.no_archive`, etc.).
- README: new Prerequisites section, expanded All Flags table (9 missing flags
  added), Installing section with pre-built binary links.
- ROADMAP: Phase 22 (public release preparation) added.

---

## [0.2.4] — 2025

### Added
- **Phase 21 — Terminal UX overhaul**
  - Smooth sub-character progress bars (`▏▎▍▌▋▊▉█`).
  - Color-coded connection status matrix (green = uploading, yellow =
    authenticating, red = retrying, grey = idle). Suppressed when `NO_COLOR`
    is set or stderr is not a TTY.
  - Sparkline throughput history (10-sample rolling graph).
  - Confidence-based ETA: single value when throughput is stable; range with
    instability marker (`~`) when it fluctuates.
  - Directory tree preview printed before upload starts.
  - `--quiet` / `-q` flag and `output.quiet` config key for single-line
    minimal output (spinner + percentage + ETA).
  - `--bell` flag and `output.bell` config key — writes ASCII BEL on
    completion.
  - Buffer pool visualizer in the panel (shown only under memory pressure).
  - Adaptive panel refresh rate: backs off from 200 ms to 500 ms when
    rendering is slow.

---

## [0.2.3] — 2025

### Fixed
- Password not propagated to the consolidated season NZB when using
  `--season --password`.

---

## [0.2.2] — 2025

### Added
- Pre-built binaries for Linux (glibc and musl) and Windows via GitHub Actions
  release workflow.

### Fixed
- NZB/NFO filename truncating release tag on re-post (versioned suffix
  `.v2.nzb` instead of `.nzb.v2.nzb`).
- Race condition in obfuscated directory tests.

---

## [0.2.1] — 2025

### Fixed
- NZB/NFO filename truncating release tag when the upload name contained dots.

---

## [0.2.0] — 2025

### Added
- **Phase 18 — Post-upload hooks and NFO generation**
  - `--nfo` flag and `output.nfo` config key: generates a `.nfo` text file
    using `mediainfo` (optional) or a directory listing fallback.
  - `--post-hook <CMD>` flag and `output.post_hook` config key: run a shell
    command after each successful upload with `PESTO_*` environment variables.
  - Hooks directory: any executable in `~/.config/pesto/hooks/` runs
    automatically after each upload.
  - Bundled examples: `print-vars.sh` and `curupira.sh`.
- **Phase 16 — Observability**
  - Per-phase progress panel covering compression, PAR2 computation, and
    PAR2 volume writing — not only the posting step.
  - `--output-format json` (`--no-nfo` accepted as no-op for `upapasta`
    compatibility).
  - Upload history log written to `~/.config/pesto/history.jsonl` (same format
    as upapasta's catalog); NZB archived to `~/.config/pesto/nzb/`.
    `--history` / `--no-history` flag and `output.history` config key.
  - Completion notifications via `[notify]` config section: Discord/Slack/
    Telegram webhooks and ntfy.sh. `--notify` / `--no-notify` flags.
- **Phase 15 — NZB metadata**
  - `--nzb-name`, `--nzb-password`, `--nzb-category` flags and corresponding
    `output.*` config keys; written as `<meta>` elements in the `.nzb`.
- **Phase 14 — Posting features**
  - `--date` flag and `posting.date` config key (`now`, `random`, RFC 2822).
  - `--no-archive` flag and `posting.no_archive` — adds `X-No-Archive: yes`.
  - `--message-id-domain` flag and `posting.message_id_domain`.

### Fixed
- `--obfuscate=full` leaking real filenames in NZB and NFO.
- Spurious "rar" note printed even when compression was not in use.
- NZB `<head>` block always emitted (was missing when no metadata was set).

---

## [0.1.0] — 2025 — MVP

### Added
- **Phase 0** — Project scaffold: `main.rs`, `lib.rs`, module skeleton,
  `clap` CLI, TOML config loading, basic CI.
- **Phase 1** — yEnc encoder following the specification (escaping, CRC32,
  `=ybegin` / `=ypart` / `=yend` lines). Tests against known vectors.
- **Phase 2** — NNTP client: TCP + TLS (`rustls`), `AUTHINFO`, `POST` command,
  article assembly with `Message-ID` generation.
- **Phase 3** — Parallel posting: pool of N concurrent TLS connections,
  work queue, retry on failure, progress bar.
- **Phase 4** — `.nzb` generation from posted `Message-ID`s.
- **Phase 5** — MVP polish: actionable error messages, Ctrl-C / clean
  shutdown, integration test with mock NNTP.
- **Phase 6** — Posting obfuscation: `--obfuscate` flag with `none`,
  `subject`, and `full` modes.
- **Phase 7** — PAR2 generation: pure-Rust GF(2^16) Reed-Solomon encoder,
  PAR2 packet format, streaming encoder computing parity in the same pass as
  posting. AVX2 SIMD acceleration with scalar fallback. `--par2 <percent>` and
  `--par2-only` flags.
- **Phase 8** — Configuration UX: XDG config path, random `From` identity by
  default, interactive setup wizard (`pesto --config`), orientation screen.
- **Phase 9** — Directory uploads: recursive walk, structure-preserving PAR2
  and NZB, obfuscation for directories.
- **Phase 10** — `upapasta` integration: stable `lib.rs` API, JSON event
  stream for subprocess integration.
- **Phase 11** — Reliability: multiple NNTP servers with failover
  (`[[servers]]`), upload resume (`.pesto-state` sidecar), post-verification
  via `STAT`, rate limiting.
- **Phase 12** — Performance: double-buffered I/O, buffer pool.
- **Phase 13** — Compression: `--compress` (7z/zip/rar via external tools),
  `--password` (random or explicit); password stored in NZB metadata.
- **Phase 14-pre** — Batch and watch modes: `--each`, `--season`, `--jobs`,
  `--watch`.
- **Phase 19** — Test coverage: unit tests for all modules; mock-NNTP
  integration tests for retry and resume logic.

[Unreleased]: https://github.com/franzopl/pesto/compare/v0.3.33...HEAD
[0.3.33]: https://github.com/franzopl/pesto/compare/v0.3.32...v0.3.33
[0.2.5]: https://github.com/franzopl/pesto/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/franzopl/pesto/compare/v0.2.2...v0.2.4
[0.2.3]: https://github.com/franzopl/pesto/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/franzopl/pesto/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/franzopl/pesto/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/franzopl/pesto/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/franzopl/pesto/releases/tag/v0.1.0
