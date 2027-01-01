use super::*;

const SAMPLE: &str = "/assets/gcat-1a2b3c.parquet";

fn fetched(path: &str, mib: f64, worker: bool) -> Fetched {
    Fetched {
        path: path.into(),
        size: mib * 1_048_576.0,
        worker,
    }
}

/// A visit that opened the sample: the files Part B counted, 14, at
/// about their decoded sizes.
fn visit() -> Counts {
    Counts {
        host: "tycho.seiza.io".into(),
        fetched: vec![
            fetched("/", 0.02, false),
            fetched("/assets/tycho_bg-1.wasm", 11.4, false),
            fetched("/assets/frame-1.css", 0.05, false),
            fetched("/assets/index-1.js", 0.2, false),
            fetched("/assets/hydrate-1.js", 0.3, false),
            fetched("/assets/engine-1.js", 0.2, false),
            fetched("/fonts/IBMPlexSans-Regular.ttf", 0.2, false),
            fetched("/assets/IBMPlexSans-Medium-1.woff2", 0.1, false),
            fetched("/assets/IBMPlexSans-SemiBold-1.woff2", 0.1, false),
            fetched("/assets/IBMPlexMono-Regular-1.woff2", 0.1, false),
            fetched("/assets/duckdb-browser-base.worker-1.js", 0.8, true),
            fetched("/assets/duckdb-base-1.wasm", 33.0, true),
            fetched(
                "/duckdb-ext/v2.0.1/wasm_eh/parquet.duckdb_extension.wasm",
                2.4,
                true,
            ),
            fetched(
                "/duckdb-ext/v2.0.1/wasm_eh/json.duckdb_extension.wasm",
                0.8,
                true,
            ),
            fetched(SAMPLE, 1.7, false),
        ],
        blocked: Vec::new(),
        kept: Some(Vec::new()),
        note: false,
        loaded: true,
        duckdb: 0.0,
        duckdb_in: true,
        webkit: false,
        worker_refused: false,
        rule: Some("default-src 'none'; connect-src 'self'; frame-ancestors 'none'".into()),
        // A visit that opened a workbook: what reads one is in.
        xlsx: Support::In,
        xlsx_bytes: 199_270.0,
    }
}

fn strict() -> Context<'static> {
    Context {
        remote: false,
        engine_ready: true,
        sample_path: SAMPLE,
        device: None,
        remote_read: None,
        stored: Stored::default(),
    }
}

fn block(host: &str, directive: &str, count: f64) -> Blocked {
    Blocked {
        host: host.into(),
        directive: directive.into(),
        count,
    }
}

#[test]
fn duckdbs_wasm_is_in_as_the_page_last_said() {
    let mut trust = Trust::default();
    assert!(!trust.duckdb_in());
    for duckdb_in in [true, false] {
        trust.take(Counts {
            duckdb_in,
            ..visit()
        });
        assert_eq!(trust.duckdb_in(), duckdb_in);
    }
}

#[test]
fn the_strict_page_says_the_rule_then_what_was_counted() {
    let view = written(&visit(), strict(), None);
    assert_eq!(view.title, "Connections");
    assert_eq!(view.scope, "This site only");
    assert_eq!(
        view.lead,
        "Your browser refuses this page's requests to any site but tycho.seiza.io. That rule is \
         the browser's, not Tycho's code, and you can read it in the page's response headers \
         (Content-Security-Policy)."
    );
    assert_eq!(view.fetched.label, "Fetched from tycho.seiza.io");
    assert_eq!(view.fetched.value, "15 files · 51 MiB");
    let kinds: Vec<(&str, &str, &str)> = view
        .kinds
        .iter()
        .map(|kind| (kind.label.as_str(), kind.files.as_str(), kind.size.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                "Tycho: the page, its wasm, scripts, and stylesheet",
                "6 files",
                "12 MiB"
            ),
            (
                "DuckDB: its worker, its wasm, the Parquet and JSON extensions",
                "4 files",
                "37 MiB"
            ),
            ("Type faces", "4 files", "under 1 MiB"),
            ("The sample, gcat.parquet", "1 file", "2 MiB"),
        ]
    );
    assert_eq!(view.blocked.value, "None");
    assert_eq!(view.sent.value, "No figure");
    assert_eq!(view.sent.note.as_deref(), Some(SENT));
    assert_eq!(view.kept.len(), 1);
    assert_eq!(
        (view.kept[0].label.as_str(), view.kept[0].value.as_str()),
        ("Kept on this device", "No copy of a file")
    );
    assert_eq!(view.offline, Some(OFFLINE));
    assert_eq!(view.foot, Some(FOOT));
    assert_eq!(view.remote_note, None);
    assert_eq!(view.webkit, None);
    assert_eq!(
        view.rule,
        [
            "default-src 'none';",
            "connect-src 'self';",
            "frame-ancestors 'none'"
        ]
    );
    assert_eq!(view.limits, LIMITS);
}

#[test]
fn a_file_from_the_device_is_read_apart_from_what_was_fetched() {
    let mut counts = visit();
    counts.fetched.pop();
    let view = written(
        &counts,
        Context {
            device: Some(("orders-october.csv", 61 * 1_048_576)),
            ..strict()
        },
        None,
    );
    assert_eq!(view.fetched.value, "14 files · 50 MiB");
    assert_eq!(view.kinds.len(), 3, "no sample's kind without the sample");
    let device = view.device.expect("a device's line");
    assert_eq!(
        (device.label.as_str(), device.value.as_str()),
        ("Read from your device", "61 MiB")
    );
    assert_eq!(
        device.note.as_deref(),
        Some("orders-october.csv, read from the disk: no network")
    );
}

#[test]
fn the_offline_line_waits_for_the_page_and_for_duckdb() {
    let mut counts = visit();
    counts.loaded = false;
    assert_eq!(written(&counts, strict(), None).offline, None);
    assert_eq!(written(&counts, strict(), None).foot, None);
    counts.loaded = true;
    let down = Context {
        engine_ready: false,
        ..strict()
    };
    assert_eq!(
        written(&counts, down, None).offline,
        None,
        "withdrawn while DuckDB is down"
    );
    assert_eq!(written(&counts, strict(), None).offline, Some(OFFLINE));
}

#[test]
fn the_offline_line_is_said_each_time_it_becomes_true() {
    let mut trust = Trust::default();
    let mut counts = visit();
    counts.loaded = false;
    trust.take(counts.clone());
    trust.settle(true);
    assert_eq!(trust.view(strict()).news, None);
    counts.loaded = true;
    trust.take(counts);
    trust.settle(true);
    let said = trust.view(strict()).news.expect("said as it becomes true");
    assert_eq!(said.text, OFFLINE);
    // Said once: the same news while it holds.
    trust.settle(true);
    assert_eq!(trust.view(strict()).news, Some(said.clone()));
    // DuckDB down, then back: said again, under a new number.
    trust.settle(false);
    trust.settle(true);
    let again = trust.view(strict()).news.expect("said again");
    assert_eq!(again.text, OFFLINE);
    assert!(again.id > said.id);
}

#[test]
fn refusals_are_merged_by_site_and_kind_and_capped_at_five_sites() {
    let mut counts = visit();
    counts.blocked = vec![
        block("example.com", "connect-src", 20.0),
        block("cdn.example.net", "img-src", 9.0),
        block("example.com", "connect-src", 6.0),
        block("metrics.example.org", "connect-src", 2.0),
        block("198.51.100.7", "connect-src", 1.0),
        block("fonts.example.com", "font-src", 1.0),
        block("a.example", "connect-src", 1.0),
        block("b.example", "script-src-elem", 1.0),
    ];
    let view = written(&counts, strict(), None);
    assert_eq!(view.blocked.value, "41 connections");
    let rows: Vec<(&str, &str, &str)> = view
        .blocked
        .rows
        .iter()
        .map(|row| (row.host.as_str(), row.kind.as_str(), row.count.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("example.com", "connect", "26×"),
            ("cdn.example.net", "image", "9×"),
            ("metrics.example.org", "connect", "2×"),
            ("198.51.100.7", "connect", "1×"),
            ("fonts.example.com", "font", "1×"),
        ]
    );
    assert_eq!(
        view.blocked.more.as_deref(),
        Some("and 2 more sites, 2 connections")
    );
}

#[test]
fn one_site_refused_two_ways_is_one_site_of_two_rows() {
    let mut counts = visit();
    counts.blocked = vec![
        block("example.com", "connect-src", 1.0),
        block("example.com", "img-src", 3.0),
        block("example.com", "script-src", 1.0),
        block("example.com", "script-src-elem", 1.0),
    ];
    let view = written(&counts, strict(), None);
    assert_eq!(view.blocked.value, "6 connections");
    let rows: Vec<(&str, &str)> = view
        .blocked
        .rows
        .iter()
        .map(|row| (row.kind.as_str(), row.count.as_str()))
        .collect();
    assert_eq!(rows, [("image", "3×"), ("script", "2×"), ("connect", "1×")]);
    assert_eq!(view.blocked.more, None);
}

#[test]
fn a_sites_first_refusal_is_said_once() {
    let mut trust = Trust::default();
    let mut counts = visit();
    counts.loaded = false;
    counts.blocked = vec![block("example.com", "connect-src", 1.0)];
    trust.take(counts.clone());
    let first = trust.view(strict()).news.expect("said");
    assert_eq!(first.text, "Blocked a connection to example.com.");
    // The same site again, any kind: nothing new.
    counts.blocked = vec![
        block("example.com", "connect-src", 5.0),
        block("example.com", "img-src", 1.0),
    ];
    trust.take(counts.clone());
    assert_eq!(trust.view(strict()).news, Some(first));
    // Three new sites at once: one line.
    counts.blocked.extend([
        block("a.example", "connect-src", 1.0),
        block("b.example", "connect-src", 1.0),
        block("b.example", "img-src", 1.0),
        block("c.example", "connect-src", 1.0),
    ]);
    trust.take(counts);
    assert_eq!(
        trust.view(strict()).news.expect("said").text,
        "Blocked connections to a.example and 2 more sites."
    );
}

#[test]
fn a_directive_reads_as_a_kind() {
    assert_eq!(kind_of("connect-src"), "connect");
    assert_eq!(kind_of("img-src"), "image");
    assert_eq!(kind_of("style-src-attr"), "style");
    assert_eq!(kind_of("require-trusted-types-for"), "trusted types");
    assert_eq!(kind_of("prefetch-src"), "prefetch");
}

#[test]
fn an_exports_copy_is_kept_with_its_way_out() {
    let mut counts = visit();
    counts.kept = Some(vec![
        Kept {
            file: "k3j2-2.csv".into(),
            name: Some("gcat-all-rows.csv".into()),
            size: Some(20_606_493.0),
            mine: true,
            busy: false,
        },
        Kept {
            file: "k3j2-3.parquet".into(),
            name: None,
            size: Some(1_000.0),
            mine: true,
            busy: true,
        },
        Kept {
            file: "zz9-1.csv".into(),
            name: None,
            size: Some(4_000_000.0),
            mine: false,
            busy: false,
        },
    ]);
    let view = written(&counts, strict(), None);
    let rows: Vec<(&str, &str, Option<&str>)> = view
        .kept
        .iter()
        .map(|row| {
            (
                row.label.as_str(),
                row.value.as_str(),
                row.remove.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Kept on this device", "", None),
            ("gcat-all-rows.csv", "20 MiB", Some("k3j2-2.csv")),
            ("An export under way", "under 1 MiB", None),
            ("Another tab's export", "4 MiB", Some("zz9-1.csv")),
        ]
    );
    assert_eq!(view.kept[1].note.as_deref(), Some(KEPT_MINE));
    assert_eq!(view.kept[2].note.as_deref(), Some(KEPT_BUSY));
    assert_eq!(view.kept[3].note.as_deref(), Some(KEPT_OTHER));
}

#[test]
fn the_remote_page_never_makes_the_strict_promise() {
    let mut counts = visit();
    counts.note = true;
    counts.kept = None;
    let view = written(
        &counts,
        Context {
            remote: true,
            remote_read: Some(("huggingface.co", "6.2 MB · the file is 412 MB")),
            ..strict()
        },
        None,
    );
    assert_eq!(view.scope, "Any https site");
    assert_eq!(view.lead, LEAD_REMOTE);
    assert!(!view.lead.contains("refuses"));
    let read = view.remote_read.expect("the host's reads");
    assert_eq!(
        (read.label.as_str(), read.value.as_str()),
        ("Read from huggingface.co", "6.2 MB · the file is 412 MB")
    );
    assert_eq!(read.note.as_deref(), Some(REDIRECT));
    assert_eq!(
        view.sent.note.as_deref(),
        Some(
            "Only the requests above: Tycho's own, and the reads from huggingface.co. A page \
             can't measure what it sends, so Tycho draws no figure."
        )
    );
    let kept: Vec<&str> = view.kept.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(
        kept,
        [
            "Kept on this device",
            "Files from the web: on",
            "This tab's note"
        ]
    );
    assert_eq!(
        view.remote_note.as_deref(),
        Some(
            "A file from this device, opened here, is still read by Tycho's engine alone, but \
             your browser no longer holds this page to tycho.seiza.io."
        )
    );
    assert_eq!(view.foot, Some(FOOT_REMOTE));
}

#[test]
fn webkit_says_what_it_cant_count() {
    let mut counts = visit();
    counts.webkit = true;
    assert_eq!(written(&counts, strict(), None).webkit, Some(WEBKIT));
    // A refusal from DuckDB's worker proves this one reports them.
    counts.worker_refused = true;
    assert_eq!(written(&counts, strict(), None).webkit, None);
}

#[test]
fn a_hosts_name_is_cut_and_kept_as_data() {
    let mut counts = visit();
    let long = format!("{}.example", "a".repeat(400));
    counts.blocked = vec![
        block(&long, "connect-src", 1.0),
        block("<b>x</b>", "img-src", 1.0),
    ];
    let view = written(&counts, strict(), None);
    assert_eq!(view.blocked.rows[0].host.chars().count(), 253);
    // Text, as it came: the page draws it as text, never as markup.
    assert_eq!(view.blocked.rows[1].host, "<b>x</b>");
}

#[test]
fn the_counts_are_read_by_their_keys() {
    let json = serde_json::to_string(&visit()).expect("writes");
    let read: Counts = serde_json::from_str(&json).expect("reads");
    assert_eq!(read, visit());
    let renamed = json.replace("\"webkit\"", "\"webKit\"");
    assert!(serde_json::from_str::<Counts>(&renamed).is_err());
}

#[test]
fn a_figure_from_the_page_never_goes_below_zero() {
    let mut counts = visit();
    counts.fetched = vec![Fetched {
        path: "/".into(),
        size: -5.0,
        worker: false,
    }];
    counts.duckdb = f64::NAN;
    assert_eq!(
        written(&counts, strict(), None).fetched.value,
        "1 file · under 1 MiB"
    );
    let mut trust = Trust::default();
    trust.take(counts);
    assert_eq!(trust.duckdb_bytes(), 0);
}

#[test]
fn a_remove_names_only_a_file_listed_with_one() {
    let kept = |file: &str, busy: bool| Kept {
        file: file.into(),
        name: None,
        size: Some(10.0),
        mine: false,
        busy,
    };
    let mut trust = Trust::default();
    assert!(!trust.removable("t1-1.csv"));
    trust.take(Counts {
        kept: Some(vec![kept("t1-1.csv", false), kept("t2-1.csv", true)]),
        ..visit()
    });
    assert!(trust.removable("t1-1.csv"));
    // An export still writes or saves it: no Remove.
    assert!(!trust.removable("t2-1.csv"));
    assert!(!trust.removable("../t1-1.csv"));
    assert!(!trust.removable(""));
}

#[test]
fn two_exports_under_way_are_two_rows_by_their_files() {
    let busy = |file: &str| Kept {
        file: file.into(),
        name: None,
        size: None,
        mine: false,
        busy: true,
    };
    let view = written(
        &Counts {
            kept: Some(vec![busy("t1-1.csv"), busy("t2-1.csv")]),
            ..visit()
        },
        Context::default(),
        None,
    );
    let rows: Vec<(&str, Option<&str>, Option<&str>)> = view
        .kept
        .iter()
        .map(|row| {
            (
                row.label.as_str(),
                row.file.as_deref(),
                row.remove.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Kept on this device", None, None),
            ("An export under way", Some("t1-1.csv"), None),
            ("An export under way", Some("t2-1.csv"), None),
        ]
    );
}

#[test]
fn kept_views_are_rows_of_their_own_with_the_total_and_the_browsers_sentence() {
    let files = [
        KeptViews {
            key: "tycho:views:device:gcat.parquet".into(),
            name: "gcat.parquet".into(),
            views: 5,
            not_open: 1,
            bytes: 1_400,
            opened: "opened 2 days ago".into(),
        },
        KeptViews {
            key: "tycho:views:sample:gcat.parquet".into(),
            name: "gcat.parquet".into(),
            views: 1,
            not_open: 0,
            bytes: 300,
            opened: "opened today".into(),
        },
    ];
    let mut counts = visit();
    counts.kept = Some(Vec::new());
    let view = written(
        &counts,
        Context {
            stored: Stored {
                files: &files,
                settings: Some(40),
                newer: 600,
            },
            ..strict()
        },
        None,
    );
    type Line<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>, bool);
    let rows: Vec<Line<'_>> = view
        .kept
        .iter()
        .map(|row| {
            (
                row.label.as_str(),
                row.value.as_str(),
                row.note.as_deref(),
                row.forget.as_deref(),
                row.forget_all,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Kept on this device", "2.3 KB", Some(LIMIT), None, true),
            (
                "gcat.parquet",
                "5 views, 1 not open · 1.4 KB",
                Some("Opened 2 days ago."),
                Some("tycho:views:device:gcat.parquet"),
                false
            ),
            (
                "gcat.parquet",
                "1 view · 0.3 KB",
                Some("Opened today."),
                Some("tycho:views:sample:gcat.parquet"),
                false
            ),
            ("Settings", "0.1 KB", Some(SETTINGS_NOTE), None, false),
            ("A newer Tycho's", "0.6 KB", Some(NEWER_NOTE), None, false),
        ]
    );
    // The settings alone: kept, with the head's Forget everything.
    let view = written(
        &counts,
        Context {
            stored: Stored {
                settings: Some(12),
                ..Stored::default()
            },
            ..strict()
        },
        None,
    );
    assert_eq!(view.kept.len(), 2);
    assert!(view.kept[0].forget_all);
    // Nothing stored and no copy: the row says so, and forgets nothing.
    let view = written(&counts, strict(), None);
    assert_eq!(view.kept.len(), 1);
    assert_eq!(view.kept[0].value, "No copy of a file");
    assert!(!view.kept[0].forget_all);
}

/// Until XLSX support is in, the offline line is of the other formats, and
/// a line of its own says so with the press that loads it (Excel 21).
#[test]
fn xlsx_support_is_said_until_it_is_in() {
    let mut counts = visit();
    for (support, state, text, button) in [
        (
            Support::None,
            "none",
            "XLSX support isn't loaded yet.",
            Some("Load it (195 KiB)"),
        ),
        (Support::Loading, "loading", "Loading XLSX support…", None),
        (
            Support::Failed,
            "failed",
            "XLSX support couldn't be loaded.",
            Some("Try again"),
        ),
    ] {
        counts.xlsx = support;
        let view = written(&counts, strict(), None);
        assert_eq!(view.offline, Some(OFFLINE_BUT_XLSX), "{support:?}");
        let line = view.xlsx.expect("a line until it is in");
        assert_eq!(
            (line.state, line.text, line.button.as_deref()),
            (state, text, button)
        );
        // The first screen's foot stays as it is.
        assert_eq!(view.foot, Some(FOOT));
    }
    counts.xlsx = Support::In;
    let view = written(&counts, strict(), None);
    assert_eq!((view.offline, view.xlsx), (Some(OFFLINE), None));
    // A size the build didn't say isn't made up; one is said in whole KiB.
    assert_eq!(
        xlsx_line(Support::None, 0.0).unwrap().button.as_deref(),
        Some("Load it")
    );
    assert_eq!(
        xlsx_line(Support::None, 1_299_000.0)
            .unwrap()
            .button
            .as_deref(),
        Some("Load it (1,269 KiB)")
    );
    // Before the page has loaded the offline line waits, the support's
    // doesn't.
    counts.xlsx = Support::None;
    counts.loaded = false;
    let view = written(&counts, strict(), None);
    assert!(view.offline.is_none() && view.xlsx.is_some());
}

/// The offline line is said again as it comes to hold for XLSX files too.
#[test]
fn the_offline_line_is_said_again_once_xlsx_support_is_in() {
    let mut trust = Trust::default();
    let mut counts = visit();
    counts.xlsx = Support::None;
    trust.take(counts.clone());
    trust.settle(true);
    let first = trust.view(strict()).news.expect("said");
    assert_eq!(first.text, OFFLINE_BUT_XLSX);
    counts.xlsx = Support::Loading;
    trust.take(counts.clone());
    trust.settle(true);
    assert_eq!(trust.view(strict()).news, Some(first.clone()));
    counts.xlsx = Support::In;
    trust.take(counts);
    trust.settle(true);
    let whole = trust.view(strict()).news.expect("said again");
    assert_eq!(whole.text, OFFLINE);
    assert!(whole.id > first.id);
}

/// A page's counts written before there was such support read as none.
#[test]
fn counts_say_the_support_in_one_word() {
    let written = serde_json::to_value(visit()).unwrap();
    assert_eq!(written["xlsx"], "in");
    assert_eq!(written["xlsxBytes"], 199_270.0);
    for (word, support) in [
        ("none", Support::None),
        ("loading", Support::Loading),
        ("failed", Support::Failed),
        ("in", Support::In),
    ] {
        let mut value = written.clone();
        value["xlsx"] = word.into();
        let read: Counts = serde_json::from_value(value).unwrap();
        assert_eq!(read.xlsx, support);
    }
}
