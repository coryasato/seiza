//! The address's cases: a view to a fragment and back, alone and after a
//! remote file's address; what still reads as it did; a link cut at every
//! length; the cap on what a link inflates to; and the link's limit.

use super::*;
use crate::filter::{Direction, Filter, Op, Value, Values};
use crate::view::Controller;
use crate::written::tests::{file, source};

const PAGE: &str = "https://tycho.seiza.io/";

fn view() -> Controller {
    let mut view = Controller::of_file(source(), &file());
    for (column, op, value) in [
        ("mass", Op::Ge, Value::Number(90.into())),
        ("orbit", Op::Eq, Value::Text("LEO".into())),
        ("name", Op::Contains, Value::Text("star ✦ link".into())),
    ] {
        view.add_filter(Filter {
            column: column.into(),
            period: None,
            op,
            value: Values::One(value),
        })
        .unwrap();
    }
    view.set_sort(Some((0, Direction::Desc)));
    view
}

fn written() -> Written {
    Written::linked(&view(), None)
}

fn address() -> Address {
    Address::parse("https://data.example.org/sets/gcat.parquet?token=a%23b&view=1").unwrap()
}

#[test]
fn base64url_reads_back_and_one_run_of_bytes_has_one_text() {
    for len in 0..70usize {
        let bytes: Vec<u8> = (0..len).map(|at| (at * 37 + len * 11) as u8).collect();
        let text = base64url(&bytes);
        assert_eq!(text.len(), (len * 4).div_ceil(3));
        assert!(
            text.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert_eq!(from_base64url(&text), Some(bytes));
    }
    assert_eq!(base64url(&[0xFB, 0xFF]), "-_8");
    assert_eq!(from_base64url("-_8"), Some(vec![0xFB, 0xFF]));
    // Padding, the other alphabet, a space, a length no text has, and
    // bits left over.
    for text in ["-_8=", "+/8", "-_ 8", "A", "AAAAA", "-_9", "AB", "é"] {
        assert_eq!(from_base64url(text), None, "{text}");
    }
    assert_eq!(from_base64url("AA"), Some(vec![0]));
}

#[test]
fn a_view_rides_alone_or_after_a_remote_files_address() {
    let written = written();
    // A file from the device: the mark and the view.
    let alone = link(PAGE, None, &written).unwrap();
    assert!(
        alone.starts_with("https://tycho.seiza.io/#view=a"),
        "{alone}"
    );
    let hash = &alone[PAGE.len()..];
    assert!(
        hash[7..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "{hash}"
    );
    assert_eq!(
        carried(hash),
        Some(Carried::View {
            address: None,
            view: Ok(Box::new(written.clone()))
        })
    );
    // With or without the `#`, as the page hands it over.
    assert_eq!(carried(&hash[1..]), carried(hash));

    // A remote file: its address as it's written today, its query with
    // it, then a second `#`.
    let address = address();
    let remote = fragment(Some(&address), &written);
    assert_eq!(
        remote,
        format!("{}{}", address.fragment(), hash),
        "the address's own fragment, then the view's"
    );
    assert_eq!(
        carried(&remote),
        Some(Carried::View {
            address: Some(address.clone()),
            view: Ok(Box::new(written.clone()))
        })
    );
    // A build that reads no view reads the file's address alone from it.
    assert_eq!(Address::from_fragment(&remote), Some(address.clone()));

    // An address alone reads as it does today, whatever its query says.
    assert_eq!(
        carried(&address.fragment()),
        Some(Carried::Address(address.clone()))
    );
    assert_eq!(
        carried("#https://example.org/view=a/x.parquet?view=aAAAA"),
        Some(Carried::Address(
            Address::parse("https://example.org/view=a/x.parquet?view=aAAAA").unwrap()
        ))
    );
    // Nothing after the `#` is nothing; text that is neither is neither.
    assert_eq!(carried(""), None);
    assert_eq!(carried("#"), None);
    for text in [
        "#top",
        "#vie",
        "#view",
        "#VIEW=aAAAA",
        "#s3://bucket/x.parquet#view=aAAAA",
    ] {
        assert_eq!(carried(text), Some(Carried::Neither), "{text}");
    }
}

#[test]
fn no_views_text_reads_as_an_address() {
    let written = written();
    let alone = fragment(None, &written);
    assert_eq!(Address::from_fragment(&alone), None);
    assert!(Address::parse(&alone[1..]).is_err());
    // Nor does any text base64url can spell: it holds no `:`.
    assert!(!ALPHABET.contains(&b':') && !ALPHABET.contains(&b'/'));
    assert!(Address::parse("view=ahttps").is_err());
}

#[test]
fn a_link_cut_at_any_length_is_unreadable_never_part_of_a_view() {
    let written = written();
    let alone = fragment(None, &written);
    for cut in 0..alone.len() {
        match carried(&alone[..cut]) {
            None => assert!(cut <= 1, "{cut}"),
            Some(Carried::Neither) => assert!(cut < "#view=".len(), "{cut}"),
            Some(Carried::View {
                address: None,
                view: Err(Unread::Unreadable(_)),
            }) => assert!(cut >= "#view=".len(), "{cut}"),
            other => panic!("cut at {cut}: {other:?}"),
        }
    }
    let address = address();
    let whole = address.fragment();
    let remote = fragment(Some(&address), &written);
    for cut in whole.len() + 1..remote.len() {
        assert!(
            matches!(
                carried(&remote[..cut]),
                Some(Carried::View {
                    address: Some(ref read),
                    view: Err(Unread::Unreadable(_)),
                }) if *read == address
            ),
            "cut at {cut}: {:?}",
            carried(&remote[..cut])
        );
    }
    // Cut inside its address it's an address or nothing Tycho opens:
    // never a view.
    for cut in 0..=whole.len() {
        assert!(
            !matches!(carried(&remote[..cut]), Some(Carried::View { .. })),
            "cut at {cut}"
        );
    }
    // A character changed anywhere in the view is caught by the stream's
    // checksum (raw deflate has none, and read one change in about two
    // hundred as a view with other text): never another view.
    for at in "#view=a".len()..alone.len() {
        for other in *b"AB_0" {
            let mut bytes = alone.clone().into_bytes();
            if bytes[at] == other {
                continue;
            }
            bytes[at] = other;
            let text = String::from_utf8(bytes).unwrap();
            assert!(
                matches!(
                    carried(&text),
                    Some(Carried::View {
                        view: Err(Unread::Unreadable(_)),
                        ..
                    })
                ),
                "{} changed at {at}: {:?}",
                other as char,
                carried(&text)
            );
        }
    }
}

#[test]
fn the_letter_says_how_the_view_is_packed() {
    let alone = fragment(None, &written());
    let packed = &alone["#view=a".len()..];
    assert_eq!(
        carried(&format!("#view=b{packed}")),
        Some(Carried::View {
            address: None,
            view: Err(Unread::Newer)
        })
    );
    for letter in ["A", "1", "-", "é"] {
        assert_eq!(
            carried(&format!("#view={letter}{packed}")),
            Some(Carried::View {
                address: None,
                view: Err(Unread::Unreadable(Why::Address))
            }),
            "{letter}"
        );
    }
    // Packed right and not a view: the form's own refusals come through.
    let pack = |text: &str| {
        format!(
            "#view=a{}",
            base64url(&miniz_oxide::deflate::compress_to_vec_zlib(
                text.as_bytes(),
                9
            ))
        )
    };
    let view = |text: &str| match carried(&pack(text)) {
        Some(Carried::View {
            address: None,
            view,
        }) => view,
        other => panic!("{other:?}"),
    };
    assert_eq!(view(r#"{"v":2,"new":true}"#), Err(Unread::Newer));
    assert!(matches!(
        view(r#"{"v":1,"source":{"kind":"parquet","name":"x"},"export":"csv"}"#),
        Err(Unread::Unreadable(Why::Form(_)))
    ));
    // What only a kept view has is never a link's.
    assert_eq!(
        view(r#"{"v":1,"id":"k1","at":5,"source":{"kind":"parquet","name":"x"}}"#),
        Err(Unread::Unreadable(Why::Stamp))
    );
    // Bytes that aren't text.
    let not_text = format!(
        "#view=a{}",
        base64url(&miniz_oxide::deflate::compress_to_vec_zlib(
            &[0xFF, 0xFE, 0x00],
            9
        ))
    );
    assert!(matches!(
        carried(&not_text),
        Some(Carried::View {
            view: Err(Unread::Unreadable(Why::Address)),
            ..
        })
    ));
}

#[test]
fn a_short_link_that_inflates_past_the_cap_is_refused_unread() {
    // A megabyte of one character is about a thousand bytes deflated: a
    // link well under the limit that holds sixteen views' worth.
    let bomb = format!(
        r#"{{"v":1,"source":{{"kind":"parquet","name":"x"}},"name":"{}"}}"#,
        "n".repeat(1 << 20)
    );
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(bomb.as_bytes(), 9);
    let text = format!("#view=a{}", base64url(&packed));
    assert!(text.len() < LINK_MOST, "{}", text.len());
    assert_eq!(
        carried(&text),
        Some(Carried::View {
            address: None,
            view: Err(Unread::TooLarge)
        })
    );
    // At the cap it's read; a byte past, refused.
    let padded = |len: usize| {
        let text = written().text();
        let pad = " ".repeat(len - text.len());
        format!(
            "#view=a{}",
            base64url(&miniz_oxide::deflate::compress_to_vec_zlib(
                format!("{text}{pad}").as_bytes(),
                9
            ))
        )
    };
    assert!(matches!(
        carried(&padded(VIEW_MOST)),
        Some(Carried::View { view: Ok(_), .. })
    ));
    assert!(matches!(
        carried(&padded(VIEW_MOST + 1)),
        Some(Carried::View {
            view: Err(Unread::TooLarge),
            ..
        })
    ));
}

#[test]
fn a_link_past_the_limit_is_refused_before_it_is_made() {
    assert_eq!(LINK_MOST, 2_000);
    // The limit is the whole link's: the page's address and a remote
    // file's count.
    let written = written();
    let alone = link(PAGE, None, &written).unwrap();
    assert!(alone.len() < 400, "{}", alone.len());
    let remote = link(PAGE, Some(&address()), &written).unwrap();
    assert_eq!(remote.len(), alone.len() + address().fragment().len());

    // Filters each unlike the others until one doesn't fit.
    let mut view = view();
    let mut last = alone.len();
    let too_long = loop {
        let n = view.filters().len();
        view.add_filter(Filter {
            column: "name".into(),
            period: None,
            op: Op::Ne,
            value: Values::One(Value::Text(format!("{:x}", n * 2_654_435_761))),
        })
        .unwrap();
        match link(PAGE, None, &Written::linked(&view, None)) {
            Ok(link) => {
                assert!(link.len() <= LINK_MOST);
                last = link.len();
            }
            Err(NoLink::TooLong { chars }) => break chars,
            Err(why) => panic!("{why}"),
        }
    };
    assert!(last > LINK_MOST - 60, "{last}");
    assert!(too_long > LINK_MOST && too_long < LINK_MOST + 60);
    assert!(view.filters().len() > 50, "{}", view.filters().len());
    assert_eq!(
        NoLink::TooLong { chars: 12_345 }.to_string(),
        "This view is too large for a link: 12,345 characters, and a link holds 2,000."
    );
    assert_eq!(
        NoLink::TooLong { chars: 123_456 }.to_string(),
        "This view is too large for a link: 123,456 characters, and a link holds 2,000."
    );
    // At the limit exactly it's a link; a character past, none.
    let page = |len: usize| format!("{PAGE}{}", "p".repeat(len - alone.len()));
    let whole = link(&page(LINK_MOST), None, &written).unwrap();
    assert_eq!(whole.len(), LINK_MOST);
    assert_eq!(
        link(&page(LINK_MOST + 1), None, &written),
        Err(NoLink::TooLong {
            chars: LINK_MOST + 1
        })
    );
    // A long address leaves a view less room.
    let long = Address::parse(&format!(
        "https://data.example.org/{}.parquet",
        "a".repeat(1_900)
    ))
    .unwrap();
    assert!(link(PAGE, Some(&long), &written).is_err());
    // Read back, a link at the limit holds its view whole.
    view.remove_filters({
        let mut left = view.filters().len() - 1;
        move |_| {
            let keep = left > 0;
            left = left.saturating_sub(1);
            keep
        }
    });
    let most = Written::linked(&view, None);
    let at_limit = link(PAGE, None, &most).unwrap();
    assert_eq!(
        carried(&at_limit[PAGE.len()..]),
        Some(Carried::View {
            address: None,
            view: Ok(Box::new(most))
        })
    );
}
