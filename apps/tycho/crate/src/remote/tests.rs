use crate::sources::Refusal as Host;

use super::*;

fn address(text: &str) -> Address {
    Address::parse(text).unwrap_or_else(|why| panic!("{text}: {why:?}"))
}

const HF: &str =
    "https://huggingface.co/datasets/northwind/support/resolve/main/support-replies.parquet";

#[test]
fn an_address_is_read_into_one_form() {
    let file = address(HF);
    assert_eq!(file.href(), HF);
    assert_eq!(file.shown(), HF);
    assert_eq!(file.host(), "huggingface.co");
    assert_eq!(file.origin(), "https://huggingface.co");
    assert_eq!(file.name(), "support-replies.parquet");
    // The scheme and the host in lower case, the scheme's own port dropped.
    assert_eq!(
        address("HTTPS://Example.COM:443/A.parquet").href(),
        "https://example.com/A.parquet"
    );
    assert_eq!(
        address("https://example.com:8443/a.parquet").host(),
        "example.com:8443"
    );
    assert_eq!(
        address("https://example.com").shown(),
        "https://example.com/"
    );
}

#[test]
fn tidied_first() {
    for text in [
        "  https://example.com/a.parquet \n",
        "\"https://example.com/a.parquet\"",
        "'https://example.com/a.parquet'",
        "<https://example.com/a.parquet>",
        "`https://example.com/a.parquet`",
        "\u{201C}https://example.com/a.parquet\u{201D}",
        "[a.parquet](https://example.com/a.parquet)",
        "[the file](https://example.com/a.parquet \"a title\")",
        "[a](<https://example.com/a.parquet>)",
        // A byte-order mark and a zero-width space at the ends.
        "\u{FEFF}https://example.com/a.parquet",
        "\u{200B} https://example.com/a.parquet\u{200B}",
        "\u{FEFF}<https://example.com/a.parquet>",
    ] {
        assert_eq!(
            address(text).href(),
            "https://example.com/a.parquet",
            "{text}"
        );
    }
    // One pair only, and the same pair at both ends.
    assert!(Address::parse("\"\"https://example.com/a\"\"").is_err());
    assert!(Address::parse("\"https://example.com/a'").is_err());
}

#[test]
fn https_and_loopback_http_alone() {
    use NotTaken::*;
    assert_eq!(
        Address::parse("http://example.com/a.parquet"),
        Err(Insecure)
    );
    // The two forms the page's policy in its remote state names.
    for host in ["localhost", "127.0.0.1", "127.0.0.1."] {
        let file = address(&format!("http://{host}:4191/a.parquet"));
        assert!(file.href().starts_with("http://"), "{host}");
    }
    assert_eq!(address("https://[0::1]/a").host(), "[::1]");
    // The rest of 127.0.0.0/8 and [::1] are loopback too, but a policy
    // can't write a range or an IPv6 literal: refused here, in words that
    // name the two forms taken, not by the browser in its own.
    for host in [
        "127.0.0.2",
        "127.8.9.10",
        "127.255.255.255",
        "[::1]",
        "[0:0:0:0:0:0:0:1]",
    ] {
        assert_eq!(
            Address::parse(&format!("http://{host}:4191/a.parquet")),
            Err(Loopback),
            "{host}"
        );
        // Over https it's an address like any other.
        assert!(
            Address::parse(&format!("https://{host}/a.parquet")).is_ok(),
            "{host}"
        );
    }
    for file_open in [false, true] {
        assert!(Loopback.words(file_open).contains("localhost or 127.0.0.1"));
    }
    // `localhost.` isn't kept from DNS by every browser.
    assert_eq!(Address::parse("http://localhost.:4191/a"), Err(Insecure));
    // A name that only looks like the machine's own isn't it.
    assert_eq!(
        Address::parse("http://localhost.example.com/a"),
        Err(Insecure)
    );
    assert_eq!(Address::parse("http://128.0.0.1/a"), Err(Insecure));
    // A name whose first label is 127 is a name, not the machine.
    assert_eq!(
        Address::parse("http://127.evil.example.com/a.parquet"),
        Err(Insecure)
    );
    assert_eq!(Address::parse("http://127.0.0.example/a"), Err(Insecure));
    for text in [
        "s3://bucket/a.parquet",
        "hf://datasets/a/b.parquet",
        "gs://bucket/a.parquet",
        "ftp://example.com/a.parquet",
        "file:///Users/a.parquet",
        "javascript://alert(1)",
        "example.com/a.parquet",
        "https:example.com/a.parquet",
        "https:/example.com/a.parquet",
        "https://",
        "https:///a.parquet",
        "https://:443/a",
    ] {
        assert_eq!(Address::parse(text), Err(NotAnAddress), "{text}");
    }
}

#[test]
fn no_user_and_no_password() {
    for text in [
        "https://user:secret@example.com/a.parquet",
        "https://user@example.com/a.parquet",
        "https://@example.com/a.parquet",
        // Read by a browser as the host after the `@`.
        "https://google.com@evil.example/a.parquet",
        "https://google.com%40@evil.example/a",
    ] {
        assert_eq!(Address::parse(text), Err(NotTaken::Credentials), "{text}");
    }
    // An `@` after the host is the path's or the query's.
    assert_eq!(
        address("https://example.com/@me/a.parquet").host(),
        "example.com"
    );
    assert_eq!(
        address("https://example.com/a?by=@me").host(),
        "example.com"
    );
}

#[test]
fn a_query_kept_and_never_shown_a_fragment_dropped() {
    let signed =
        address("https://bucket.example/a.parquet?X-Amz-Signature=abc&X-Amz-Expires=60#rows");
    assert_eq!(
        signed.href(),
        "https://bucket.example/a.parquet?X-Amz-Signature=abc&X-Amz-Expires=60"
    );
    assert_eq!(signed.shown(), "https://bucket.example/a.parquet");
    assert!(signed.has_query());
    assert_eq!(signed.name(), "a.parquet");
    let fragment = address("https://example.com/a.parquet#?x=1");
    assert_eq!(fragment.href(), "https://example.com/a.parquet");
    assert!(!fragment.has_query());
    // A host before a `#` or a `?` is the host, whatever follows.
    assert_eq!(
        address("https://evil.example#@google.com/a").host(),
        "evil.example"
    );
    assert_eq!(
        address("https://evil.example?@google.com/a").host(),
        "evil.example"
    );
    assert_eq!(
        address("https://example.com/a b.parquet?q=a b'\"").href(),
        "https://example.com/a%20b.parquet?q=a%20b%27%22"
    );
}

#[test]
fn what_a_browser_reads_otherwise_is_refused() {
    for text in [
        // A backslash is a slash to a browser.
        "https://evil.example\\@google.com/a",
        "https://google.com\\.evil.example/a",
        // A control character, a tab or a line break among them.
        "https://example.com/a\u{0}.parquet",
        "https://exam\tple.com/a",
        "https://example.com/a\n.parquet",
        // A percent sign or a space in the host.
        "https://exa%6Dple.com/a",
        // Full-width and small forms a browser maps to other letters.
        "https://\u{FF45}\u{FF58}\u{FF41}mple.com/a",
        "https://example\u{FE52}com/a",
        // Past DNS's lengths: a label of 64, a host of 254.
        "https://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.com/a",
        "https://exa mple.com/a",
        // A host a browser reads as an IPv4 address in another form.
        "https://2130706433/a",
        "https://0x7f.1/a",
        "https://0177.0.0.1/a",
        "https://127.1/a",
        "https://256.0.0.1/a",
        "https://example.0x10/a",
        // Empty labels, a bad port, a bad IPv6 address.
        "https://example..com/a",
        "https://.example.com/a",
        "https://example.com:http/a",
        "https://example.com:70000/a",
        "https://[::1/a",
        "https://[fe80::1%25en0]/a",
    ] {
        assert_eq!(
            Address::parse(text),
            Err(NotTaken::NotAnAddress),
            "{text:?}"
        );
    }
    // The dotted four, and a trailing dot, are taken.
    assert_eq!(address("https://192.168.1.20/a").host(), "192.168.1.20");
    assert_eq!(address("https://example.com./a").host(), "example.com.");
    assert_eq!(
        address("https://data_files.example/a").host(),
        "data_files.example"
    );
}

#[test]
fn dot_segments_resolved_as_a_browser_does() {
    for (text, path) in [
        ("https://example.com/a/b/../c.parquet", "/a/c.parquet"),
        ("https://example.com/a/./c.parquet", "/a/c.parquet"),
        ("https://example.com/a/%2e%2E/c.parquet", "/c.parquet"),
        ("https://example.com/a/.%2e/c.parquet", "/c.parquet"),
        ("https://example.com/../../c.parquet", "/c.parquet"),
        ("https://example.com/a/..", "/"),
        ("https://example.com/a/b/", "/a/b/"),
        ("https://example.com/a/b/.", "/a/b/"),
        ("https://example.com?x", "/"),
    ] {
        assert_eq!(
            address(text).shown(),
            format!("https://example.com{path}"),
            "{text}"
        );
    }
}

#[test]
fn an_international_host_in_its_ascii_form() {
    // Cyrillic "а" for Latin "a": shown and fetched as what it is.
    let lookalike = address("https://\u{0430}pple.com/a.parquet");
    assert_eq!(lookalike.host(), "xn--pple-43d.com");
    assert_eq!(lookalike.href(), "https://xn--pple-43d.com/a.parquet");
    assert_eq!(
        address("https://München.example/a").host(),
        "xn--mnchen-3ya.example"
    );
    assert_eq!(
        address("https://bücher.example/a").host(),
        "xn--bcher-kva.example"
    );
    assert_eq!(address("https://日本語。jp/a").host(), "xn--wgv71a119e.jp");
    // A slash's lookalike makes the label foreign, not a second path.
    let slash = address("https://google.com\u{2215}evil.example/a");
    assert!(slash.host().starts_with("google.xn--"), "{}", slash.host());
    assert!(slash.host().ends_with(".example"));
    // A sign that lowercases to a letter is that letter (the Kelvin sign).
    assert_eq!(address("https://\u{212A}.example/a").host(), "k.example");
    // An ASCII form typed is kept as typed.
    assert_eq!(
        address("https://XN--PPLE-43D.com/a").host(),
        "xn--pple-43d.com"
    );
    // A hidden character in a host is refused, not encoded.
    assert!(Address::parse("https://goo\u{200B}gle.com/a").is_err());
    assert!(Address::parse("https://exa\u{202E}lpmax.com/a").is_err());
}

#[test]
fn non_ascii_in_the_path_encoded() {
    let file = address("https://example.com/données/été 2026.parquet");
    // Upper-case hex, as a browser writes it (spelled in lower case here).
    assert_eq!(
        file.href().to_ascii_lowercase(),
        "https://example.com/donn%c3%a9es/%c3%a9t%c3%a9%202026.parquet"
    );
    assert!(!file.href().contains("%c3"));
    assert_eq!(file.name(), "été 2026.parquet");
    // What a browser encodes in a path (read against Node's WHATWG parser).
    assert_eq!(
        address("https://example.com/x^y{z}`w.parquet").href(),
        "https://example.com/x%5Ey%7Bz%7D%60w.parquet"
    );
    // An encoding already there is left as it is.
    assert_eq!(
        address("https://example.com/a%20b.parquet").href(),
        "https://example.com/a%20b.parquet"
    );
}

#[test]
fn the_name_is_hostile_text() {
    // Decoded, its hidden and control characters out, its spaces one.
    let name = |path: &str| address(&format!("https://example.com/{path}")).name();
    assert_eq!(name("report%e2%80%aetxt.parquet"), "reporttxt.parquet");
    assert_eq!(name("a%0Ab%00c.parquet"), "abc.parquet");
    assert_eq!(name("a%20%20%09b.parquet"), "a b.parquet");
    assert_eq!(name("%3Cscript%3E.parquet"), "<script>.parquet");
    assert_eq!(name("bad%FFutf8.parquet"), "bad\u{FFFD}utf8.parquet");
    // The last segment that isn't empty; the host where there's none.
    assert_eq!(name("dir/"), "dir");
    // Never the host, which a view's state would then name.
    assert_eq!(address("https://example.com/").name(), UNNAMED);
    assert_eq!(address("https://example.com/?sig=x").name(), UNNAMED);
    assert_eq!(name("%e2%80%8b"), UNNAMED);
    // A slash or a backslash stays encoded: one segment never reads as a
    // host and a path.
    assert_eq!(
        name("huggingface.co%2Fdatasets%2fopenai%5Cdata.parquet"),
        "huggingface.co%2Fdatasets%2fopenai%5Cdata.parquet"
    );
    // Default-ignorable characters: tags, variation selectors, fillers.
    assert_eq!(
        name("report%f3%a0%80%a0%f3%a0%80%a0.parquet"),
        "report.parquet"
    );
    assert_eq!(name("a%ef%b8%8f%e3%85%a4%cd%8fb.parquet"), "ab.parquet");
    // A long one keeps its start and its end.
    let long = format!("{}.parquet", "x".repeat(300));
    let cut = name(&long);
    assert_eq!(cut.chars().count(), NAME_CHARS);
    assert!(cut.ends_with("x.parquet") && cut.contains('…'));
}

#[test]
fn the_fragment_round_trips() {
    for text in [
        HF,
        "https://bucket.example/a b.parquet?sig=a%2Bb&x=1",
        "http://localhost:4191/data/gcat.parquet",
        "https://\u{0430}pple.com/été.parquet",
        "https://h.example/x?sig=a`b",
    ] {
        let file = address(text);
        let fragment = file.fragment();
        assert!(fragment.starts_with("#http"));
        assert_eq!(
            Address::from_fragment(&fragment),
            Some(file.clone()),
            "{text}"
        );
        assert_eq!(Address::from_fragment(&fragment[1..]), Some(file));
    }
    assert_eq!(Address::from_fragment("#rows"), None);
    assert_eq!(Address::from_fragment(""), None);
    assert_eq!(Address::from_fragment("#http://example.com/a"), None);
    // A link's fragment isn't tidied: what a page writes, it reads.
    assert_eq!(Address::from_fragment("#<https://example.com/a>"), None);
}

#[test]
fn the_first_box_answers() {
    let file = address(HF);
    // An address: asked about on the strict page, opened on the remote one,
    // whether a file is open or not.
    for open in [false, true] {
        assert_eq!(answer(HF, open, false), Answer::Ask(file.clone()));
        assert_eq!(answer(HF, open, true), Answer::Open(file.clone()));
        assert_eq!(
            answer(&format!("[x]({HF})"), open, true),
            Answer::Open(file.clone())
        );
    }
    // Anything else, with no file open, is the one line: a command, a
    // sentence, an action, a name, `open`, and text that tidies to
    // nothing. It's an answer, not an address refused.
    let first = Answer::Refused {
        words: FIRST_BOX,
        address: None,
    };
    for text in [
        "filter mag > 3",
        "show me the biggest ones",
        r#"{"steps":[{"sort":"mag"}]}"#,
        "gcat.parquet",
        "open",
        "huggingface.co/datasets/a/b.parquet",
        "\"\"",
        "<>",
        "[x]()",
        "\u{FEFF}",
        // Shaped as an address only after a label: the grammar's, refused.
        "URL: https://example.com/a.parquet",
    ] {
        assert_eq!(answer(text, false, false), first, "{text}");
        assert_eq!(answer(text, false, true), first, "{text}");
    }
    // With a file open, it's the grammar's, and blank is always.
    assert_eq!(answer("filter mag > 3", true, false), Answer::Grammar);
    assert_eq!(answer("find https://x", true, false), Answer::Grammar);
    assert_eq!(answer("\"\"", true, false), Answer::Grammar);
    assert_eq!(answer("   ", false, false), Answer::Grammar);
    // An address refused says why, in either box, and names its fault.
    let refused = |not: NotTaken, open| Answer::Refused {
        words: not.words(open),
        address: Some(not),
    };
    assert_eq!(
        answer("http://example.com/a.parquet", true, true),
        refused(NotTaken::Insecure, true)
    );
    assert_eq!(
        answer("https://me:pw@example.com/a", false, true),
        refused(NotTaken::Credentials, false)
    );
    // `s3://` with no file open reads the first box's line, as a fault.
    assert_eq!(
        answer("s3://bucket/a.parquet", false, false),
        refused(NotTaken::NotAnAddress, false)
    );
    assert_eq!(NotTaken::NotAnAddress.words(false), FIRST_BOX);
    assert_eq!(
        NotTaken::NotAnAddress.words(true),
        "Tycho opens a Parquet file's address that starts https://."
    );
}

#[test]
fn a_remote_file_is_told_by_its_ends() {
    let par = b"PAR1\x15\x00\x15\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    assert_eq!(
        told("a.parquet", 1_000, par, b"\x10\x00\x00\x00PAR1"),
        Ok(16)
    );
    // The name decides nothing for a Parquet file.
    assert_eq!(
        told("download", 1_000, par, b"\x10\x00\x00\x00PAR1"),
        Ok(16)
    );
    assert_eq!(
        told("a.parquet", 1_000, b"PARE", b"\x10\x00\x00\x00PARE"),
        Err(Refused::Encrypted)
    );
    assert_eq!(
        told("a.csv", 1_000, b"id,name\n1,a\n", b"\n2,b\n3,c"),
        Err(Refused::Csv)
    );
    assert_eq!(
        told("a.csv.gz", 1_000, b"\x1f\x8b\x08\x00", b"xxxxxxxx"),
        Err(Refused::Csv)
    );
    assert_eq!(
        told("a.xlsx", 1_000, b"PK\x03\x04", b"xxxxxxxx"),
        Err(Refused::Spreadsheet)
    );
    // JSON Lines, and JSON in either shape, by the name: a URL is Parquet
    // only.
    for (name, head) in [
        ("evals.jsonl", &b"{\"a\""[..]),
        ("evals.ndjson.gz", b"\x1f\x8b\x08\x00"),
        ("evals.json.gz", b"\x1f\x8b\x08\x00"),
        ("export.json", b"[{\"a"),
        ("rows.json", b"{\"a\""),
    ] {
        assert_eq!(
            told(name, 1_000, head, b"}\n\n\n"),
            Err(Refused::Json),
            "{name}"
        );
    }
    assert_eq!(told("a.parquet", 0, b"", b""), Err(Refused::Empty));
    // A compressed file whose name says no CSV and no JSON.
    for (name, head) in [
        ("export.gz", &b"\x1f\x8b\x08\x00"[..]),
        ("a.parquet.gz", b"\x1f\x8b\x08\x00"),
        ("a.xlsx.gz", b"\x1f\x8b\x08\x00"),
        ("evals.jsonl.zst", b"\x28\xb5\x2f\xfd"),
    ] {
        assert_eq!(
            told(name, 1_000, head, b"xxxxxxxx"),
            Err(Refused::NotParquet),
            "{name}"
        );
    }
    // A compressed body's ends, and a page's.
    assert_eq!(
        told(
            "a.parquet",
            1_000,
            b"\x1f\x8b\x08\x00",
            b"\x00\x00\x01\x02\x03\x04\x05\x06"
        ),
        Err(Refused::NotParquet)
    );
    assert_eq!(
        told("a.parquet", 1_000, b"<!doctype html>\n", b"</html>\n"),
        Err(Refused::NotParquet)
    );
}

/// The footer's length is the host's word: read from the probe's last 8
/// bytes before anything of it is fetched, refused where it can't fit in
/// the file or is past the ceiling, whatever the file's two `PAR1`s say.
#[test]
fn a_footer_is_measured_before_it_is_read() {
    let par = b"PAR1\x15\x00";
    let tail = |length: u32| {
        let mut tail = length.to_le_bytes().to_vec();
        tail.extend_from_slice(b"PAR1");
        tail
    };
    // It fits: the file's leading PAR1, the footer, its length and PAR1.
    assert_eq!(told("a.parquet", 1_000, par, &tail(988)), Ok(988));
    assert_eq!(footer_length(1_000, &tail(988)), Some(988));
    // A longer tail is read at its end.
    let mut longer = b"xxxxxxxx".to_vec();
    longer.extend(tail(40));
    assert_eq!(told("a.parquet", 1_000, par, &longer), Ok(40));
    // One byte too long, nothing at all, and the largest a host can claim.
    for claimed in [989, 0, u32::MAX] {
        assert_eq!(
            told("a.parquet", 1_000, par, &tail(claimed)),
            Err(Refused::BadFooter),
            "{claimed}"
        );
    }
    // A tail too short to hold a length.
    assert_eq!(footer_length(1_000, b"PAR1"), None);
    // Past the ceiling, in a file large enough to hold it.
    let past = u32::try_from(FOOTER_CEILING + 1).unwrap();
    assert_eq!(
        told("a.parquet", 5_000_000_000, par, &tail(past)),
        Err(Refused::FooterTooLarge(FOOTER_CEILING + 1))
    );
    let at = u32::try_from(FOOTER_CEILING).unwrap();
    assert_eq!(
        told("a.parquet", 5_000_000_000, par, &tail(at)),
        Ok(FOOTER_CEILING)
    );
    // The test files' own: the 44.9 MB footer asks, the 181.9 MB one is
    // refused (`data/drop_files.ts`, "Large footers").
    let file = |size: u64, footer: u32| told("f.parquet", size, par, &tail(footer));
    assert_eq!(file(103_076_469, 44_876_457), Ok(44_876_457));
    assert_eq!(
        file(414_654_578, 181_854_566),
        Err(Refused::FooterTooLarge(181_854_566))
    );
    assert_eq!(
        refusal(Refused::FooterTooLarge(181_854_566), "example.com", "f.parquet", false),
        Line {
            title: "f.parquet's footer is too large to read here".into(),
            detail: "Its footer alone is 182 MB, more than a browser tab can hold once it's read. Open it with a tool on your computer.".into(),
        }
    );
    assert_eq!(
        refusal(Refused::BadFooter, "example.com", "a.parquet", false).title,
        "a.parquet isn't a Parquet file Tycho can read"
    );
}

/// URL 20's words, its figure the footer's fetch.
#[test]
fn a_large_footer_asks_in_its_words() {
    let ask = footer_ask("support-replies.parquet", 41_200_000, "huggingface.co");
    assert_eq!(ask.title, "This file's footer is large");
    assert_eq!(
        ask.detail,
        "Opening support-replies.parquet reads its footer first: about 41 MB from huggingface.co. It says where each column of each row group lies; Tycho reads nothing else of the file until you scroll or take a step."
    );
    assert_eq!(ask.allow, "Read about 41 MB");
    assert_eq!(
        ask.foot,
        "Nothing more is read from huggingface.co until you allow it"
    );
}

/// The visitor's own machine, which the browser refuses or asks about: its
/// two failures say so, with a port or none, and no other host's do.
#[test]
fn this_computer_refused_says_what_the_browser_does() {
    use crate::sources::Refusal as Host;
    for host in ["localhost:4296", "localhost", "127.0.0.1:8000", "127.0.0.1"] {
        let refused = refusal(Refused::Host(Host::Network), host, "a.parquet", false);
        assert_eq!(refused.title, format!("Tycho couldn't read from {host}"));
        assert_eq!(
            refused.detail,
            "Safari doesn't let this page read an http:// address on this computer, and Chrome and Firefox ask you first. If yours allowed it, no server answered there, or it doesn't let other sites read its files. You can drop the file here instead."
        );
        let late = refusal(Refused::Host(Host::TimedOut), host, "a.parquet", false);
        assert_eq!(late.title, format!("{host} didn't answer in 20 s"));
        assert_eq!(
            late.detail,
            "Your browser may be asking whether this page can reach this computer: allow it, then try again. Or drop the file here."
        );
        // The host is all it's told, and one over `https://` reads alike:
        // Safari's rule is said of an `http://` address alone.
        assert!(
            refused
                .detail
                .contains("an http:// address on this computer")
        );
        for why in [Host::Network, Host::TimedOut] {
            let phone = refusal(Refused::Host(why), host, "a.parquet", true).detail;
            assert!(phone.contains("choose the file here"), "{phone}");
        }
        // The host answered: its own words, as any host's.
        assert_eq!(
            refusal(Refused::Host(Host::Status(404)), host, "a.parquet", false).title,
            format!("{host} has no file at that address")
        );
    }
    for host in [
        "localhost.example.com",
        "example.com:4296",
        "127.0.0.1.example.com",
    ] {
        for why in [Host::Network, Host::TimedOut] {
            let detail = refusal(Refused::Host(why), host, "a.parquet", false).detail;
            assert!(!detail.contains("this computer"), "{host}: {detail}");
        }
    }
}

#[test]
fn each_refusal_in_its_words() {
    let host = "github.com";
    let line = |why| refusal(why, host, "support-replies.parquet", false);
    // URL 12 and 15, as the boards have them.
    assert_eq!(
        line(Refused::Host(Host::Network)),
        Line {
            title: "Tycho couldn't read from github.com".into(),
            detail: "The site didn't answer, or it doesn't let other sites read its files; a browser can't tell which. If the address opens in a tab, download the file, then drop it here.".into(),
        }
    );
    assert_eq!(
        refusal(Refused::Host(Host::Network), host, "a", true).detail,
        "The site didn't answer, or it doesn't let other sites read its files. Download the file, then choose it here."
    );
    assert_eq!(
        line(Refused::Host(Host::Page(200))),
        Line {
            title: "That address is a web page, not a Parquet file".into(),
            detail: "Look for its download or raw link, and paste that.".into(),
        }
    );
    assert_eq!(
        line(Refused::Host(Host::Status(404))).title,
        "github.com has no file at that address"
    );
    assert!(
        line(Refused::Host(Host::Status(403)))
            .detail
            .starts_with("It answered 403: the file may need a sign-in")
    );
    assert!(
        line(Refused::Host(Host::Status(403)))
            .detail
            .ends_with("download it, then drop it here.")
    );
    assert_eq!(
        line(Refused::Host(Host::Status(200))).title,
        "github.com sends the file only whole"
    );
    assert_eq!(
        line(Refused::Host(Host::Status(503))).title,
        "github.com answered 503"
    );
    assert_eq!(
        line(Refused::Host(Host::Status(416))).title,
        "github.com answered 416"
    );
    assert_eq!(
        line(Refused::Host(Host::Status(429))),
        Line {
            title: "github.com asks Tycho to slow down".into(),
            detail: "It answered 429: too many requests from this browser for now. Try again in a minute, or download it, then drop it here.".into(),
        }
    );
    assert_eq!(
        line(Refused::Host(Host::TimedOut)).title,
        "github.com didn't answer in 20 s"
    );
    // Held here whole: the browser checks' own host is this computer,
    // whose words are its own.
    assert_eq!(
        line(Refused::Host(Host::TimedOut)).detail,
        "It may be slow or down. Try again, or download it, then drop it here."
    );
    assert_eq!(
        refusal(Refused::Host(Host::TimedOut), host, "a", true).detail,
        "It may be slow or down. Try again, or download it, then choose it here."
    );
    assert_eq!(
        line(Refused::Host(Host::Unsized)).title,
        "github.com doesn't say how large the file is"
    );
    assert_eq!(line(Refused::Csv).title, "support-replies.parquet is a CSV");
    assert_eq!(
        line(Refused::Json),
        Line {
            title: "support-replies.parquet is a JSON file".into(),
            detail: "JSON has no index, so Tycho can't read only the parts in view from a URL. Download it, then drop it here.".into(),
        }
    );
    assert_eq!(line(Refused::Encrypted).detail, "Tycho can't read those.");
    assert_eq!(
        line(Refused::Spreadsheet),
        Line {
            title: "support-replies.parquet is a spreadsheet's file".into(),
            detail: "Tycho opens Parquet files from a URL. Download it, then drop it here.".into(),
        }
    );
    // The way on at a phone chooses the file; nowhere else does it drop one.
    for why in [
        Refused::Host(Host::Network),
        Refused::Host(Host::Status(403)),
        Refused::Host(Host::Status(200)),
        Refused::Host(Host::Status(503)),
        Refused::Host(Host::Status(416)),
        Refused::Host(Host::Status(429)),
        Refused::Host(Host::Unsized),
        Refused::Host(Host::TimedOut),
        Refused::Csv,
        Refused::Json,
        Refused::NotParquet,
        Refused::Spreadsheet,
    ] {
        let wide = refusal(why, host, "a", false).detail;
        let phone = refusal(why, host, "a", true).detail;
        assert!(
            wide.contains("then drop") && wide.ends_with(" here."),
            "{wide}"
        );
        assert!(
            phone.contains("then choose") && phone.ends_with(" here.") && !phone.contains("drop"),
            "{phone}"
        );
    }
    // No line names the address, only its host.
    for why in [
        Refused::Host(Host::Status(404)),
        Refused::Host(Host::Page(200)),
    ] {
        let words = line(why);
        assert!(!words.title.contains("https") && !words.detail.contains("https"));
    }
    assert_eq!(waiting("huggingface.co"), "Waiting for huggingface.co…");
}

#[test]
fn the_ask_in_its_words() {
    let host = "huggingface.co";
    assert_eq!(
        ask_detail(Ask::Typed, host),
        "Tycho connects to nothing but itself until you allow it. Opening this file means reading from huggingface.co, and the page reloads to allow that. Until you turn it off, the page can read from any site you open a file from. huggingface.co will see your network address and which parts of the file are read."
    );
    assert_eq!(
        ask_detail(Ask::OverFile("gcat.parquet"), host),
        "The page reloads to allow it. Until you turn it off, the page can read from any site you open a file from. huggingface.co will see your network address and which parts of the file are read. gcat.parquet and its views close with the reload: open it again after."
    );
    assert!(
        ask_detail(Ask::OverOpening("the sample"), host)
            .ends_with(" the sample stops opening with the reload: open it again after.")
    );
    assert!(ask_detail(Ask::Link, host).starts_with(
        "Tycho connects to nothing but itself until you allow it, and the page reloads when you do."
    ));
    assert_eq!(
        ask_foot(host),
        "Nothing is asked of huggingface.co until you allow it"
    );
    assert_eq!(
        learns(host),
        "huggingface.co sees your network address and which parts of the file are read. It doesn't see what you type, filter, or select, or any other file."
    );
}

#[test]
fn a_step_says_its_cost() {
    let host = "huggingface.co";
    assert!(!asks_first(ASK_ABOVE));
    assert!(asks_first(ASK_ABOVE + 1));
    // URL 8.
    assert_eq!(
        cost(Step::Filter, &["response"], 318_000_000, host),
        "This filter reads response whole: about 318 MB from huggingface.co."
    );
    assert_eq!(cost_button(Step::Filter, 318_000_000), "Read about 318 MB");
    assert_eq!(cost_button(Step::Sort, 113_000_000), "Read 113 MB");
    assert_eq!(
        cost(Step::Grouping, &["orbit", "mag"], 117_400_000, host),
        "This grouping reads orbit and mag whole: about 117 MB from huggingface.co."
    );
    assert_eq!(
        cost(Step::Totals, &["a", "b", "c"], 40_000_000, host),
        "These totals read a, b, and c whole: about 40 MB from huggingface.co."
    );
    assert_eq!(
        cost(Step::Export, &["a", "b", "c", "d"], 1_400_000_000, host),
        "This export reads 4 columns whole: about 1.4 GB from huggingface.co."
    );
    assert_eq!(
        cost(Step::Sort, &["mag"], 113_000_000, host),
        "This sort reads the whole file: 113 MB from huggingface.co."
    );
    // URL 9, and the status bar's and the menu's count (URL 2 and 10).
    assert_eq!(
        fetched(Step::Filter, 38_200_000, 318_000_000, host),
        "38 of about 318 MB from huggingface.co"
    );
    assert_eq!(
        fetched(Step::Sort, 38_200_000, 113_000_000, host),
        "38 of 113 MB from huggingface.co"
    );
    // Past its figure, which the read-ahead passes: the bytes alone.
    assert_eq!(
        fetched(Step::Filter, 341_000_000, 318_000_000, host),
        "341 MB from huggingface.co"
    );
    assert_eq!(
        read_from(host, 6_200_000, 412_000_000),
        "Read from huggingface.co · 6.2 MB · the file is 412 MB"
    );
    assert_eq!(
        read_so_far(host, 6_200_000, 412_000_000),
        "Read from huggingface.co · 6.2 MB so far · the file is 412 MB"
    );
    assert_eq!(
        read_from(host, 0, 1_017_000_000),
        "Read from huggingface.co · 0 B · the file is 1 GB"
    );
    // Past the file's size: a range read twice counts twice.
    assert_eq!(
        read_from(host, 2_140_000_000, 2_100_000_000),
        "Read from huggingface.co · 2.1 GB · the file is 2.1 GB"
    );
    // A small file, never "0 MB".
    assert_eq!(
        read_from(host, 4_231, 4_231),
        "Read from huggingface.co · 4.2 kB · the file is 4.2 kB"
    );
    assert_eq!(
        read_so_far(host, 1_850, 45_000),
        "Read from huggingface.co · 1.9 kB so far · the file is 45 kB"
    );
    // URL 11: find, by the file's size.
    assert_eq!(
        find_refusal(412_000_000, host).as_deref(),
        Some(
            "Find reads every column of every row, 412 MB from huggingface.co, and can't be stopped once it starts. Download the file and drop it here to search it."
        )
    );
    assert_eq!(find_refusal(ASK_ABOVE, host), None);
    // URL 13.
    assert_eq!(
        stopped_answering(host, 20),
        "huggingface.co stopped answering. The rows already read stay; Tycho tries again in 20 s."
    );
}

/// A URL's open that ended in DuckDB's read: a refused one is what the host
/// answered, or that it stopped answering; a file misread, any other
/// failure, and a file from the device are DuckDB's own to say.
#[test]
fn an_open_that_ends_in_duckdbs_read() {
    use crate::dataset::{Unopened, unread};
    use crate::frame::RefusedView;
    use crate::sources::Refusal;
    use seiza_duckdb::EngineError;
    const CUT: &str = "Error: Range request for https://data.example.org/big.parquet failed with error: TimeoutError";
    const UNSIZED: &str = "IO Error: No files found that match the pattern \"tycho/url-1.parquet\"";
    let engine = |words: &str| EngineError::Engine(words.into());
    // As the open's machine holds it, answered by `Workbench::failure`.
    let of = |error: Unopened| {
        let why = match error {
            Unopened::Host(refusal) => Refused::Host(refusal),
            Unopened::Told(why) => why,
            _ => return None,
        };
        RefusedView::of(&crate::opening::Unopened {
            name: "big.parquet".into(),
            why: crate::opening::Why::Refused {
                host: "data.example.org".into(),
                why,
            },
        })
    };
    for words in [CUT, UNSIZED] {
        let said = of(unread(engine(words), true, None)).expect("the host's words");
        assert_eq!(
            said.title,
            "data.example.org stopped answering while Tycho read the file's footer"
        );
        assert!(!said.restart);
        assert!(matches!(
            unread(engine(words), true, Some(403)),
            Unopened::Host(Refusal::Status(403))
        ));
        assert!(matches!(
            unread(engine(words), false, Some(403)),
            Unopened::Engine(_)
        ));
    }
    let misread = "Invalid Error: don't know what type: ";
    for words in [misread, "Binder Error: no column"] {
        assert!(of(unread(engine(words), true, Some(403))).is_none());
    }
    assert!(of(Unopened::Told(Refused::Stalled)).is_some_and(|said| said.restart));
}

/// Each notice "Try now" stands in, while a try is out: no wait is named.
#[test]
fn a_try_that_is_out() {
    use crate::sources::Refusal;
    let host = "huggingface.co";
    assert_eq!(
        trying_now(&stopped_answering(host, 5)),
        "huggingface.co stopped answering. The rows already read stay; Tycho is trying again now."
    );
    assert_eq!(
        trying_now(&stopped_trying(host)),
        "huggingface.co still isn't answering. The rows already read stay; Tycho is trying again now."
    );
    assert_eq!(
        trying_now(&tried_again(Some(&Refusal::Status(429)), host, 5)),
        "huggingface.co asks Tycho to slow down (429). The rows already read stay; Tycho is trying again now."
    );
    assert_eq!(trying_now("Another notice."), "Another notice.");
}

#[test]
fn a_read_that_fails_later() {
    use crate::sources::Refusal;
    let host = "huggingface.co";
    // Said and never tried again: a sign-in or an expired link, a file gone.
    assert_eq!(
        gone(&Refusal::Status(403), host).as_deref(),
        Some(
            "huggingface.co now answers 403: the link may have expired, or the file needs a sign-in, which Tycho never sends. The rows already read stay; paste a fresh link to read the rest."
        )
    );
    assert!(gone(&Refusal::Status(401), host).is_some());
    assert_eq!(
        gone(&Refusal::Status(404), host).as_deref(),
        Some(
            "huggingface.co now answers 404: the file is no longer at that address. The rows already read stay; paste its new address to read the rest."
        )
    );
    assert!(gone(&Refusal::Status(410), host).is_some());
    // A 429: tried again, in words of its own; the rest, "stopped answering".
    assert_eq!(
        tried_again(Some(&Refusal::Status(429)), host, 10),
        "huggingface.co asks Tycho to slow down (429). The rows already read stay; Tycho tries again in 10 s."
    );
    assert_eq!(gone(&Refusal::Status(429), host), None);
    for other in [None, Some(&Refusal::Network), Some(&Refusal::Status(503))] {
        assert_eq!(tried_again(other, host, 10), stopped_answering(host, 10));
    }
    // Tried again: a host down or slow, a server's error, anything else.
    for again in [
        Refusal::Network,
        Refusal::TimedOut,
        Refusal::Status(500),
        Refusal::Status(503),
        Refusal::Status(416),
        Refusal::Page(200),
        Refusal::Unsized,
    ] {
        assert_eq!(gone(&again, host), None, "{again:?}");
    }
    // The size and the date against the open's.
    let date = Some("Wed, 10 Dec 2026 08:00:00 GMT");
    let later = Some("Thu, 11 Dec 2026 08:00:00 GMT");
    assert_eq!(since((100, date), (100, date)), Since::Same);
    assert_eq!(since((100, date), (101, date)), Since::Changed);
    assert_eq!(since((100, date), (100, later)), Since::Changed);
    // Another size tells, with or without a date.
    assert_eq!(since((100, None), (101, None)), Since::Changed);
    // No date at the open, or none now: read again, and said.
    assert_eq!(since((100, None), (100, None)), Since::Unchecked);
    assert_eq!(since((100, date), (100, None)), Since::Unchecked);
    assert_eq!(since((100, None), (100, date)), Since::Unchecked);
    assert_eq!(
        unchecked(host, "train.parquet"),
        "huggingface.co gives no date for train.parquet, so Tycho couldn't check that it hasn't changed, and read it again as it is."
    );
}

#[test]
fn sizes() {
    for (bytes, text) in [
        (0, "0 B"),
        (989, "989 B"),
        (4_231, "4.2 kB"),
        (12_000, "12 kB"),
        (999_400, "999 kB"),
        (999_600, "1 MB"),
        (1_780_000, "1.8 MB"),
        (9_960_000, "10 MB"),
        (32_000_000, "32 MB"),
        (999_400_000, "999 MB"),
        (999_600_000, "1 GB"),
        (1_017_000_000, "1 GB"),
        (10_000_000_000, "10 GB"),
    ] {
        assert_eq!(mb(bytes), text, "{bytes}");
    }
}

#[test]
fn punycode_as_rfc_3492_writes_it() {
    // RFC 3492, 7.1: (A) Arabic, (L) Japanese, and an all-basic label.
    assert_eq!(
        punycode("\u{644}\u{64A}\u{647}\u{645}\u{627}\u{628}\u{62A}\u{643}\u{644}\u{645}\u{648}\u{634}\u{639}\u{631}\u{628}\u{64A}\u{61F}").as_deref(),
        Some("egbpdaj6bu4bxfgehfvwxn")
    );
    assert_eq!(
        punycode("3\u{5E74}b\u{7D44}\u{91D1}\u{516B}\u{5148}\u{751F}").as_deref(),
        Some("3b-ww4c5e180e575a65lsy2b")
    );
    assert_eq!(punycode("abc").as_deref(), Some("abc-"));
}

#[test]
fn a_browsers_other_address_forms_are_addresses() {
    // `https:/host` and `https:host` read as an address, refused as one:
    // never the grammar's, so never logged.
    for text in [
        "https:/example.com/a.parquet",
        "HTTPS:example.com/a",
        "http:x",
    ] {
        assert_eq!(
            answer(text, true, false),
            Answer::Refused {
                words: NotTaken::NotAnAddress.words(true),
                address: Some(NotTaken::NotAnAddress),
            },
            "{text}"
        );
    }
    // A byte-order mark before an address is tidied off: still an address.
    assert!(matches!(
        answer("\u{FEFF}https://example.com/a.parquet", true, false),
        Answer::Ask(_)
    ));
}

#[test]
fn a_host_past_dns_lengths_is_refused_before_its_encoding() {
    // A long paste of one label is refused at once, its encoding never run.
    let long: String = (0..200_000u32)
        .map(|n| char::from_u32(0x4E00 + n % 20_000).unwrap())
        .collect();
    assert_eq!(
        Address::parse(&format!("https://{long}.com/a")),
        Err(NotTaken::NotAnAddress)
    );
    let host = format!("{}.com", vec!["a".repeat(60); 5].join("."));
    assert!(host.len() > 253);
    assert_eq!(
        Address::parse(&format!("https://{host}/a")),
        Err(NotTaken::NotAnAddress)
    );
}

#[test]
fn debug_writes_no_query() {
    let signed = address("https://bucket.example/a.parquet?X-Amz-Signature=secret");
    let written = format!("{signed:?} {:?}", Answer::Ask(signed.clone()));
    assert!(!written.contains("secret"), "{written}");
    assert!(written.contains("https://bucket.example/a.parquet"));
}

#[test]
fn a_step_asks_by_what_its_queries_fetch_or_the_files_size() {
    use crate::fetch::{ChunkRow, Layout};
    // One row group, its chunks side by side in this order.
    let mut at = 4;
    let chunks: Vec<ChunkRow> = [
        ("response", 318_000_000),
        ("size", 20_000_000),
        ("tags, list, element", 15_000_000),
        ("name", 2_000_000),
    ]
    .into_iter()
    .map(|(path, bytes)| {
        let chunk = ChunkRow {
            group: 0,
            rows: 1_000,
            path: path.into(),
            at,
            bytes,
        };
        at += bytes;
        chunk
    })
    .collect();
    let layout = Layout::from_chunks(&chunks, &["response", "size", "tags", "name"], 412_000_000);
    let size = 412_000_000;
    // Past the line: what its query fetches, its line, and its press.
    let filter = ask(
        Step::Filter,
        Some(&[&["response"]]),
        Some(&layout),
        size,
        "huggingface.co",
    )
    .unwrap();
    assert_eq!(filter.bytes, layout.columns(&["response"]));
    assert!(filter.bytes > 318_000_000);
    assert_eq!(
        filter.line,
        format!(
            "This filter reads response whole: about {} from huggingface.co.",
            mb(filter.bytes)
        )
    );
    assert_eq!(filter.button, format!("Read about {}", mb(filter.bytes)));
    // A nested column is its leaves; a column named twice counts once;
    // two side by side are one read.
    let grouping = ask(
        Step::Grouping,
        Some(&[&["size", "tags", "size"]]),
        Some(&layout),
        size,
        "example.com",
    )
    .unwrap();
    assert_eq!(grouping.bytes, layout.columns(&["size", "tags"]));
    assert_eq!(
        grouping.line,
        format!(
            "This grouping reads size and tags whole: about {} from example.com.",
            mb(grouping.bytes)
        )
    );
    // Each query's read is added: a pivot's values, then its build. Its
    // words name each column once.
    let pivot = ask(
        Step::Pivot,
        Some(&[&["size"], &["size", "tags"]]),
        Some(&layout),
        size,
        "example.com",
    )
    .unwrap();
    assert_eq!(
        pivot.bytes,
        layout.columns(&["size"]) + layout.columns(&["size", "tags"])
    );
    assert!(
        pivot
            .line
            .starts_with("This pivot reads size and tags whole: ")
    );
    // At the line or under it, it runs as on a dropped file.
    assert_eq!(
        ask(Step::Totals, Some(&[&["name"]]), Some(&layout), size, "h"),
        None
    );
    assert_eq!(
        ask(Step::Grouping, Some(&[&[]]), Some(&layout), size, "h"),
        None
    );
    // A sort reads the whole file.
    let sort = ask(Step::Sort, None, Some(&layout), size, "example.com").unwrap();
    assert_eq!(sort.bytes, size);
    assert_eq!(
        sort.line,
        "This sort reads the whole file: 412 MB from example.com."
    );
    assert_eq!(ask(Step::Sort, None, None, ASK_ABOVE, "h"), None);
    // With no footer read, a step's figure is the file's size.
    let unread = ask(Step::Filter, Some(&[&["name"]]), None, size, "h").unwrap();
    assert_eq!(unread.bytes, size);
}

#[test]
fn an_emoji_in_a_views_name_stays_joined() {
    // A joiner and a color's selector stay where they make an emoji.
    let family = "\u{1f469}\u{200d}\u{1f680} crew \u{2764}\u{fe0f}\u{200d}\u{1f525}";
    assert_eq!(shown_words(family), family);
    assert_eq!(
        shown_text("\u{1f469}\u{200d}\u{1f680}"),
        "\u{1f469}\u{1f680}"
    );
    // Anywhere else they go, as every other hidden character does.
    assert_eq!(shown_words("a\u{200d}b\u{fe0f}c\u{202e}d"), "abcd");
    assert_eq!(shown_words("\u{1f469}\u{200d}"), "\u{1f469}");
    assert_eq!(shown_words("\u{200d}\u{1f469}\u{200d}x"), "\u{1f469}x");
    assert_eq!(
        shown_words("\u{1f469}\u{200d}\u{200d}\u{1f680}"),
        "\u{1f469}\u{1f680}"
    );
}

#[test]
fn a_links_one_press_and_what_a_screen_reader_hears() {
    let address = Address::parse("https://example.com/data/a.parquet?token=x").unwrap();
    // On the page in its remote state a link's file waits for one press,
    // with no heading, and its foot says so.
    let ask = crate::frame::AskView::of(&crate::opening::Asked {
        asks: crate::opening::Asks::OpenLink,
        address: address.clone(),
        from: crate::log::Origin::Link,
        command: 0,
        over: None,
    });
    assert_eq!(
        (ask.kind, ask.title.as_str(), ask.allow),
        ("open", "", OPEN_FILE)
    );
    assert_eq!(ask.lead, Some(LINK_LEAD));
    assert_eq!(ask.detail, open_detail("example.com"));
    assert_eq!(
        ask.foot,
        "Nothing is asked of example.com until you open it"
    );
    assert_eq!(ask.shown, "https://example.com/data/a.parquet");
    // The page's own address keeps the query.
    assert_eq!(ask.fragment, "#https://example.com/data/a.parquet?token=x");
    // Typed on the strict page, the bar's line as it's typed.
    assert_eq!(
        enter_asks(&address),
        "Enter asks before this page reads a.parquet from example.com."
    );
    assert_eq!(
        opening(&address.name(), &address.host()),
        "Opening a.parquet from example.com"
    );
    assert_eq!(
        opened("a.parquet", "Parquet · 3 rows"),
        "a.parquet is open. Parquet · 3 rows"
    );
    let view = crate::frame::RemoteView::of(&address, 2_000_000, 412_000_000);
    assert_eq!(
        (view.status.as_str(), view.so_far.as_str()),
        (
            "Read from example.com · 2 MB · the file is 412 MB",
            "Read from example.com · 2 MB so far · the file is 412 MB"
        )
    );
    assert_eq!(view.fragment, address.fragment());
}

#[test]
fn the_ask_in_the_tables_place_says_the_screen_and_the_rest() {
    use crate::table::ask::Asked;
    let first = Asked {
        id: crate::consent::AskId(1),
        again: false,
        screen: 73_000_000,
        rest: 964_000_000,
        rest_rows: 3_726,
        first_row: 0,
        placed: true,
        filtered: true,
    };
    let said = rows_ask(&first, 3_726, "huggingface.co");
    assert_eq!(
        said.line,
        "These rows are far apart in the file. This screen reads about 73 MB; all 3,726 rows about 964 MB from huggingface.co."
    );
    assert_eq!(said.screen.as_deref(), Some("This screen (about 73 MB)"));
    assert_eq!(said.view, "Scroll freely (up to about 964 MB)");
    // Asked again: the rows not yet allowed, not the view's.
    let again = Asked {
        id: crate::consent::AskId(2),
        again: true,
        screen: 38_000_000,
        rest: 311_000_000,
        rest_rows: 2_140,
        first_row: 512,
        placed: true,
        filtered: true,
    };
    assert_eq!(
        rows_ask(&again, 3_726, "huggingface.co").line,
        "The rows below are past what you allowed. The next screen reads about 38 MB; the rest of the 2,140 rows about 311 MB from huggingface.co."
    );
}

#[test]
fn an_unfiltered_views_ask_says_its_row_groups_are_large() {
    use crate::table::ask::Asked;
    let asked = Asked {
        id: crate::consent::AskId(1),
        again: false,
        screen: 47_000_000,
        rest: 412_000_000,
        rest_rows: 1_204_566,
        first_row: 0,
        placed: true,
        filtered: false,
    };
    let said = rows_ask(&asked, 1_204_566, "huggingface.co");
    assert_eq!(
        said.line,
        "This file's row groups are large. The next screen reads about 47 MB; all 1,204,566 rows about 412 MB from huggingface.co."
    );
    assert_eq!(said.screen.as_deref(), Some("This screen (about 47 MB)"));
    assert_eq!(said.view, "Scroll freely (up to about 412 MB)");
}

#[test]
fn a_view_whose_rows_cant_be_placed_asks_with_one_press() {
    use crate::table::ask::Asked;
    let asked = Asked {
        id: crate::consent::AskId(1),
        again: false,
        screen: 412_000_000,
        rest: 412_000_000,
        rest_rows: 3_726,
        first_row: 0,
        placed: false,
        filtered: true,
    };
    let said = rows_ask(&asked, 3_726, "huggingface.co");
    assert_eq!(
        said.line,
        "Tycho couldn't work out where these 3,726 rows lie in the file, so it can't tell what a screen reads. Reading them may read the whole file: up to 412 MB from huggingface.co."
    );
    assert_eq!(said.screen, None);
    assert_eq!(said.view, "Scroll freely (up to 412 MB)");
}

/// The open's deadline runs from the probe's answer, with the footer's
/// time, its clock stopped while the footer's ask waits on the visitor.
#[test]
fn an_open_has_one_deadline_and_the_ask_stops_its_clock() {
    let wait = f64::from(WAIT_MS);
    // A small footer: the probe answered at 15 s, however slow it was.
    let mut deadline = Deadline::reading(15_000.0, 1_000);
    assert_eq!(deadline.left(15_000.0), Some(wait + 5.0));
    // The footer's ask waits a minute.
    deadline.pause(16_000.0);
    assert_eq!(deadline.left(30_000.0), None);
    deadline.pause(40_000.0);
    deadline.resume(76_000.0);
    // 1 s before the ask, none during it.
    assert_eq!(deadline.left(76_000.0), Some(wait + 5.0 - 1_000.0));
    // A host that stalls on the footer's read is past it 19 s later.
    assert_eq!(deadline.left(95_005.0), Some(0.0));
    assert!(deadline.left(100_000.0).is_some_and(|left| left < 0.0));
    // An answer with no ask waiting changes nothing.
    deadline.resume(105_000.0);
    assert!(deadline.left(105_000.0).is_some_and(|left| left < 0.0));
}

/// The footer's length gives the read its time, at a slow link's rate:
/// the 44.9 MB test footer's 46 s open fits, and a small footer adds
/// little.
#[test]
fn a_footer_adds_its_time_to_the_deadline() {
    assert_eq!(
        Deadline::reading(0.0, 44_900_000).left(0.0),
        Some(20_000.0 + 224_500.0)
    );
    assert_eq!(Deadline::reading(0.0, 2_200_000).left(0.0), Some(31_000.0));
}

/// Past the deadline in DuckDB's read, the way on is Restart.
#[test]
fn a_stalled_footer_says_restart() {
    let said = refusal(Refused::Stalled, "data.example.org", "big.parquet", false);
    assert_eq!(
        said.title,
        "data.example.org stopped answering while Tycho read the file's footer"
    );
    assert_eq!(
        said.detail,
        "DuckDB is still waiting on it: Restart DuckDB to open another file."
    );
    assert!(Refused::Stalled.restarts());
    // The worker let go: the host is as it was, and nothing to restart.
    let let_go = refusal(Refused::LetGo, "data.example.org", "big.parquet", false);
    assert_eq!(let_go.title, said.title);
    assert_eq!(
        let_go.detail,
        "It may be slow or down. Try again, or download it, then drop it here."
    );
    assert!(!Refused::LetGo.restarts());
    // On this computer too: the browser let the page reach it already.
    let here = refusal(Refused::LetGo, "127.0.0.1:4296", "big.parquet", false);
    assert_eq!(here.detail, let_go.detail);
    assert!(!Refused::Host(crate::sources::Refusal::TimedOut).restarts());
}

/// The strict page's ask, by where the address came from and what it would
/// replace: one switch, its kind and its words the case's.
#[test]
fn the_strict_pages_ask_by_what_it_is_over() {
    use crate::opening::{Asked, Asks, Replaced};
    let over = |views| {
        Some(Replaced {
            name: "gcat.parquet".into(),
            views,
        })
    };
    let file = "gcat.parquet";
    for (asks, over, kind, lead, ask) in [
        (Asks::Allow, None, "typed", None, Ask::Typed),
        (
            Asks::Allow,
            over(Some(2)),
            "over",
            None,
            Ask::OverFile(file),
        ),
        (
            Asks::Allow,
            over(None),
            "over",
            None,
            Ask::OverOpening(file),
        ),
        (
            Asks::AllowLink,
            over(Some(2)),
            "link",
            Some(LINK_LEAD),
            Ask::Link,
        ),
    ] {
        let view = crate::frame::AskView::of(&Asked {
            asks,
            address: Address::parse("https://example.com/data/a.parquet").unwrap(),
            from: crate::log::Origin::Typed,
            command: 0,
            over,
        });
        assert_eq!((view.kind, view.lead), (kind, lead));
        assert_eq!((view.title.as_str(), view.allow), (ASK_TITLE, ALLOW));
        assert_eq!(view.detail, ask_detail(ask, "example.com"));
        assert_eq!(view.foot, ask_foot("example.com"));
        assert_eq!(view.not_now, NOT_NOW);
    }
}

/// An address typed over a file still shown, on the page in its remote
/// state (Context 7): the ask names what closes, "Open the file" its yes
/// and "Keep gcat.parquet" its no; the probe's line and a refusal's keep
/// the file named.
#[test]
fn the_ask_over_a_file_and_its_probe() {
    let address = Address::parse("https://example.com/data/a.parquet?token=x").unwrap();
    let ask = crate::frame::AskView::of(&crate::opening::Asked {
        asks: crate::opening::Asks::Replace,
        address: address.clone(),
        from: crate::log::Origin::Pasted,
        command: 0,
        over: Some(crate::opening::Replaced {
            name: "gcat.parquet".into(),
            views: Some(5),
        }),
    });
    assert_eq!(ask.kind, "replace");
    assert_eq!(ask.title, "Open this file in place of gcat.parquet?");
    assert_eq!(
        ask.detail,
        "gcat.parquet, its 5 views, and its log close when it opens. example.com will see your network address and which parts of the file are read."
    );
    assert_eq!(
        (ask.allow, ask.not_now.as_str()),
        (OPEN_FILE, "Keep gcat.parquet")
    );
    // No lead, no lock line: the address is under the heading, and the
    // foot holds the keys alone.
    assert_eq!((ask.lead, ask.foot.as_str()), (None, ""));
    assert_eq!(ask.shown, "https://example.com/data/a.parquet");
    // One view, and a file still opening.
    assert!(
        replace_ask("gcat.parquet", Some(1), "h")
            .detail
            .starts_with("gcat.parquet, its view, and its log close when it opens.")
    );
    assert!(
        replace_ask("the sample", None, "h")
            .detail
            .starts_with("the sample stops opening when this one opens.")
    );
    // A long name is cut in its button, never in the heading.
    let long = "x".repeat(70);
    let words = replace_ask(&long, Some(1), "h");
    assert_eq!(words.keep, format!("Keep {}…", "x".repeat(39)));
    assert!(words.title.contains(&long));
    // The bar's line as it's typed over a file.
    assert_eq!(
        enter_asks_over(&address, "gcat.parquet"),
        "Enter asks before a.parquet from example.com opens in place of gcat.parquet."
    );
    // While its host is asked, and where it reads nothing.
    assert_eq!(
        probing("a.parquet", "example.com", "gcat.parquet"),
        "Asking example.com for a.parquet: gcat.parquet stays open until it answers."
    );
    let refused = refusal(
        Refused::Host(crate::sources::Refusal::Status(404)),
        "example.com",
        "a.parquet",
        false,
    );
    assert_eq!(
        kept_open(&refused.title, &refused.detail, "gcat.parquet"),
        "example.com has no file at that address. gcat.parquet is still open. It answered 404. Check the address, then paste it again."
    );
    assert_eq!(
        kept_open("a.parquet is too large.", "", "gcat.parquet"),
        "a.parquet is too large. gcat.parquet is still open."
    );
    // Turned down at its ask: what the kept answer says became of it.
    assert_eq!(
        kept_over("a.parquet", "gcat.parquet", false),
        "a.parquet wasn't opened. gcat.parquet is still open."
    );
    assert_eq!(
        kept_over("a.parquet", "gcat.parquet", true),
        "a.parquet wasn't opened. gcat.parquet is still opening."
    );
}

#[test]
fn an_export_after_another_counts_its_rows_twice() {
    let rows = || vec!["a".to_owned(), "b".to_owned()];
    let first = || Some(vec!["a".to_owned(), "b".to_owned(), "e".to_owned()]);
    let held = crate::peak::READ_AHEAD;
    let queries = |first, earlier, fetched| export_queries(rows(), first, earlier, fetched);
    // The first of an open: its rows, and what measures them.
    assert_eq!(queries(None, false, held + 1), [rows()]);
    assert_eq!(
        queries(first(), false, held + 1),
        [rows(), first().unwrap()]
    );
    // One after it: its rows twice, what measures them once.
    assert_eq!(queries(None, true, held + 1), [rows(), rows()]);
    assert_eq!(
        queries(first(), true, held + 1),
        [rows(), rows(), first().unwrap()]
    );
    // One read the read-ahead keeps is served from it.
    assert_eq!(queries(None, true, held), [rows()]);
}

#[test]
fn an_export_with_no_footer_read_counts_the_file_once_a_query() {
    let size = 1_000_000_000;
    let of = |step, queries: &[&[&str]]| figure(step, Some(queries), None, size);
    assert_eq!(of(Step::Export, &[&["a"]]), size);
    assert_eq!(of(Step::Export, &[&["a"], &["a"]]), 2 * size);
    // Another step's queries read some of it each.
    assert_eq!(of(Step::Pivot, &[&["a"], &["a", "b"]]), size);
    assert_eq!(figure(Step::Sort, None, None, size), size);
}
