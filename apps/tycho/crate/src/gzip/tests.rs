use super::testing::{lines, member, trailer, with_header};
use super::*;

/// `file` read whole, given `piece` bytes at a time: what it unzipped, how
/// it ended, whether zeros followed a member, and the bytes used.
fn read(file: &[u8], piece: usize) -> (Vec<u8>, Ended, bool, usize) {
    read_cut(file, (piece..file.len()).step_by(piece))
}

/// The same, given up to each of `cuts` in turn, then to its end.
fn read_cut(file: &[u8], cuts: impl IntoIterator<Item = usize>) -> (Vec<u8>, Ended, bool, usize) {
    let mut inflater = Inflater::new();
    let (mut out, mut at) = (Vec::new(), 0);
    for end in cuts.into_iter().chain([file.len()]) {
        loop {
            let step = inflater.step(&file[at..end]);
            if step.used == 0 && step.bytes.is_empty() {
                break;
            }
            assert!(step.bytes.len() <= RING);
            out.extend_from_slice(step.bytes);
            at += step.used;
        }
        assert!(at == end || inflater.damage().is_some(), "stuck at {at}");
    }
    (out, inflater.ended(), inflater.zeros(), at)
}

fn whole(file: &[u8]) -> (Vec<u8>, Ended) {
    let (out, ended, ..) = read(file, file.len().max(1));
    (out, ended)
}

/// `gzip -c rows.jsonl`'s own bytes (Apple gzip 479): the file's name in
/// its header, and a checksum this crate didn't compute.
#[test]
fn a_file_gzip_wrote() {
    let file = [
        0x1f, 0x8b, 0x08, 0x08, 0x00, 0xf1, 0x53, 0x65, 0x00, 0x03, 0x72, 0x6f, 0x77, 0x73, 0x2e,
        0x6a, 0x73, 0x6f, 0x6e, 0x6c, 0x00, 0xab, 0x56, 0xca, 0x4c, 0x51, 0xb2, 0x32, 0xac, 0xe5,
        0xaa, 0x06, 0x33, 0x8c, 0x6a, 0xb9, 0x00, 0x06, 0x2c, 0xa5, 0x04, 0x12, 0x00, 0x00, 0x00,
    ];
    assert_eq!(
        whole(&file),
        (b"{\"id\":1}\n{\"id\":2}\n".to_vec(), Ended::Whole)
    );
}

/// The trials' files (`docs/research/tycho-gzip.md`, "What a file can be").
#[test]
fn each_file_the_trials_made() {
    let rows = lines(10_000);
    let one = member(&rows);
    assert_eq!(whole(&one), (rows.clone(), Ended::Whole));

    // Two members; many; one that ends mid-line.
    let half = rows.len() / 2;
    let two = [member(&rows[..half]), member(&rows[half..])].concat();
    assert_ne!(rows[half - 1], b'\n');
    assert_eq!(whole(&two), (rows.clone(), Ended::Whole));
    let many: Vec<u8> = rows.chunks(rows.len() / 23).flat_map(member).collect();
    assert_eq!(whole(&many), (rows.clone(), Ended::Whole));

    // Zeros after the last member: skipped, and told.
    let padded = [&one[..], &[0; 512]].concat();
    assert_eq!(
        read(&padded, padded.len()),
        (rows.clone(), Ended::Whole, true, padded.len())
    );
    assert!(!read(&one, one.len()).2);

    // Other bytes there: every byte before them, none of them used.
    let junk = [&one[..], b"junk"].concat();
    assert_eq!(
        read(&junk, junk.len()),
        (
            rows.clone(),
            Ended::Stopped(Damage::NotGzip),
            false,
            one.len()
        )
    );

    // Nothing inside.
    assert_eq!(whole(&member(b"")), (Vec::new(), Ended::Whole));

    // Cut in its trailer: every byte was there.
    assert_eq!(
        whole(&one[..one.len() - 3]),
        (rows.clone(), Ended::Stopped(Damage::CutShort))
    );
    // Cut short: the bytes before.
    let (out, ended) = whole(&one[..one.len() / 2]);
    assert_eq!(ended, Ended::Stopped(Damage::CutShort));
    assert!(rows.starts_with(&out) && out.len() > rows.len() / 4);

    // A wrong checksum, and a wrong size: every byte.
    for at in [one.len() - 8, one.len() - 1] {
        let mut wrong = one.clone();
        wrong[at] ^= 1;
        assert_eq!(whole(&wrong), (rows.clone(), Ended::WrongChecksum));
    }

    // A byte changed inside is never read as sound.
    for at in (10..one.len() - 8).step_by(one.len() / 97) {
        let mut changed = one.clone();
        changed[at] ^= 0x10;
        assert_ne!(whole(&changed).1, Ended::Whole, "byte {at}");
    }

    // Not zipped at all.
    assert_eq!(
        read(&rows, rows.len()),
        (Vec::new(), Ended::Stopped(Damage::NotGzip), false, 0)
    );
    assert_eq!(whole(b""), (Vec::new(), Ended::Stopped(Damage::CutShort)));
}

/// Where a wrong checksum is decides what it is: at the file's end, padding
/// or not, the file was read whole; with more after it, a stop, whatever
/// the more is.
#[test]
fn a_wrong_checksum_at_the_end_and_partway() {
    let (first, second) = (lines(40), lines(90));
    let mut wrong = member(&first);
    let at = wrong.len() - 6;
    wrong[at] ^= 0x80;
    let after = |more: &[u8]| whole(&[&wrong[..], more].concat());
    assert_eq!(after(b""), (first.clone(), Ended::WrongChecksum));
    assert_eq!(after(&[0; 9]), (first.clone(), Ended::WrongChecksum));
    for more in [&member(&second)[..], b"junk", b"\0\0junk", b"\x1f"] {
        assert_eq!(
            after(more),
            (first.clone(), Ended::Stopped(Damage::Checksum))
        );
    }
    // The last of two.
    assert_eq!(
        whole(&[&member(&second)[..], &wrong].concat()),
        ([second, first].concat(), Ended::WrongChecksum)
    );
}

/// What follows a member: zeros then a member, which Python reads and
/// `gzip` drops; the start of one, cut; and its magic with nothing right
/// after it.
#[test]
fn what_follows_a_member() {
    let (first, second) = (lines(3), lines(5));
    let one = member(&first);
    let after = |more: &[u8]| {
        let (out, ended, zeros, _) = read(&[&one[..], more].concat(), 7);
        (out, ended, zeros)
    };
    let both = [&first[..], &second].concat();
    assert_eq!(
        after(&[&[0; 100][..], &member(&second)].concat()),
        (both, Ended::Whole, true)
    );
    // An empty member at the end, as `bgzip` writes.
    assert_eq!(after(&member(b"")), (first.clone(), Ended::Whole, false));
    for (more, damage) in [
        (&b"\x1f"[..], Damage::CutShort),
        (b"\x1f\x8b\x08", Damage::CutShort),
        (b"\x1f\x8c", Damage::NotGzip),
        (b"\0\0x", Damage::NotGzip),
        // A method gzip doesn't have, and a flag it doesn't.
        (b"\x1f\x8b\x07", Damage::Broken),
        (b"\x1f\x8b\x08\x20", Damage::Broken),
    ] {
        let (out, ended, _) = after(more);
        assert_eq!((out, ended), (first.clone(), Ended::Stopped(damage)));
    }
}

/// Each optional field, alone and all together, the header's own checksum
/// right and wrong.
#[test]
fn each_field_of_a_header() {
    let rows = lines(20);
    let header = |flags: u8, fields: &[u8]| {
        [&[0x1F, 0x8B, 8, flags, 1, 2, 3, 4, 2, 255][..], fields].concat()
    };
    // `bgzip`'s: 6 bytes, "BC", its length, and the block's.
    let extra = b"\x06\x00BC\x02\x00\x1b\x00";
    let long = [&[0xFF, 0xFF][..], &[7; 0xFFFF]].concat();
    for (flags, fields) in [
        (0, vec![]),
        (1, vec![]), // "probably text", which changes nothing
        (HAS_EXTRA, extra.to_vec()),
        (HAS_EXTRA, b"\0\0".to_vec()),
        (HAS_EXTRA, long),
        (HAS_NAME, b"rows.jsonl\0".to_vec()),
        (HAS_NAME, b"\0".to_vec()),
        (HAS_COMMENT, b"written by hand\0".to_vec()),
        (HAS_NAME | HAS_COMMENT, b"a\0b\0".to_vec()),
        (
            HAS_EXTRA | HAS_NAME | HAS_COMMENT,
            [&extra[..], b"a\0b\0"].concat(),
        ),
    ] {
        let plain = header(flags, &fields);
        assert_eq!(
            whole(&with_header(&plain, &rows)),
            (rows.clone(), Ended::Whole),
            "flags {flags}"
        );
        let mut summed = header(flags | HAS_CHECKSUM, &fields);
        let sum = crc32fast::hash(&summed) as u16;
        summed.extend(sum.to_le_bytes());
        let file = with_header(&summed, &rows);
        assert_eq!(whole(&file), (rows.clone(), Ended::Whole));
        // A wrong one is a wrong checksum: its rows are kept, and said.
        *summed.last_mut().unwrap() ^= 1;
        let file = with_header(&summed, &rows);
        assert_eq!(whole(&file), (rows.clone(), Ended::WrongChecksum));
    }
}

/// One file with everything in it, cut in two at every byte, then given in
/// pieces of every small size: the same bytes out.
#[test]
fn a_file_reads_the_same_wherever_its_reads_are_cut() {
    let (first, second, third) = (lines(60), lines(200), lines(1));
    let named = [
        &[0x1F, 0x8B, 8, HAS_EXTRA | HAS_NAME, 0, 0, 0, 0, 0, 3][..],
        b"\x02\x00xyrows\0",
    ]
    .concat();
    // Stored blocks, whose bytes are the file's own.
    let stored = [
        &[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3][..],
        &miniz_oxide::deflate::compress_to_vec(&third, 0),
        &trailer(&third),
    ]
    .concat();
    let file = [
        with_header(&named, &first),
        member(b""),
        member(&second),
        vec![0; 5],
        stored,
    ]
    .concat();
    let all = (
        [first, second, third].concat(),
        Ended::Whole,
        true,
        file.len(),
    );
    assert_eq!(read(&file, file.len()), all);
    for cut in 0..=file.len() {
        assert_eq!(read_cut(&file, [cut]), all, "cut at {cut}");
    }
    for piece in 1..40 {
        assert_eq!(read(&file, piece), all, "{piece} at a time");
    }
}

/// A file cut short at every byte: never a byte that isn't the file's, and
/// said, but where a member ended.
#[test]
fn a_file_cut_short_at_every_place() {
    let (first, second) = (lines(30), lines(50));
    let one = member(&first);
    let file = [&one[..], &member(&second)].concat();
    let rows = [first, second].concat();
    for length in 0..file.len() {
        let (out, ended) = whole(&file[..length]);
        assert!(rows.starts_with(&out), "cut at {length}");
        let expected = if length == one.len() {
            Ended::Whole
        } else {
            Ended::Stopped(Damage::CutShort)
        };
        assert_eq!(ended, expected, "cut at {length}");
        // The first member's bytes are all there once it is.
        assert!(length < one.len() || out.len() >= lines(30).len());
    }
}

/// Text past the ring many times over, so deflate looks back across its
/// end, and a run that unzips to a thousand times its bytes: no step gives
/// more than the ring, whatever its input holds.
#[test]
fn a_long_file_goes_around_the_ring() {
    let rows = lines(60_000);
    assert!(rows.len() > 6 * RING);
    let file = member(&rows);
    for piece in [file.len(), 1 << 16, 4_099] {
        let (out, ended, ..) = read(&file, piece);
        assert!(out == rows && ended == Ended::Whole, "{piece} at a time");
    }
    let zeros = vec![0; 10 * RING + 17];
    let (out, ended) = whole(&member(&zeros));
    assert!(out == zeros && ended == Ended::Whole);
}

/// A size past 4 GiB is held modulo 4 GiB, as its trailer has it: the count
/// set as if that much had been read.
#[test]
fn a_size_wraps_at_4_gib() {
    let rows = lines(10);
    let mut file = member(&rows);
    let at = file.len() - 4;
    let size = (rows.len() as u32).wrapping_sub(100);
    file[at..].copy_from_slice(&size.to_le_bytes());
    let mut inflater = Inflater::new();
    // The header, then the count as 4 GiB less 100 before the first byte.
    assert_eq!(inflater.step(&file[..10]).used, 10);
    inflater.size = 100_u32.wrapping_neg();
    let mut used = 10;
    loop {
        let step = inflater.step(&file[used..]);
        if step.used == 0 && step.bytes.is_empty() {
            break;
        }
        used += step.used;
    }
    assert_eq!(inflater.ended(), Ended::Whole);
}
