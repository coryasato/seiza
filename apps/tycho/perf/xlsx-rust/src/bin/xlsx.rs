//! The bench's crate on native: `xlsx <file> [sheet]`, the reader's answer as
//! one line of JSON; `xlsx write <csv> <columns.json> <out> [shared]`, a CSV
//! written as a workbook, its counts printed (`xlsx-write.ts` makes both).
use std::io::{Read as _, Write as _};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "write" {
        return write(&args[1..]);
    }
    let bytes = std::fs::read(&args[0]).expect("read");
    match xlsx_rust::reader::answer(bytes, args.get(1).map(String::as_str)) {
        Ok(answer) => println!("{answer}"),
        Err(error) => println!("{{\"error\":{}}}", xlsx_rust::json(&error)),
    }
}

/// `columns` is a file of the kinds' letters on its first line, then a name
/// a line, a line end in a name written `\n`.
fn write(args: &[String]) {
    let columns = std::fs::read_to_string(&args[1]).expect("the columns");
    let (kinds, names) = columns.split_once('\n').expect("kinds, then names");
    let names: Vec<String> = names
        .split('\n')
        .map(|name| name.replace("\\n", "\n"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let kinds = kinds.bytes().map(xlsx_rust::writer::Kind::read).collect();
    let shared = args.get(3).is_some_and(|arg| arg == "shared");
    let made = xlsx_rust::writer::Writer::new("Sheet1", &names, kinds, shared, false).and_then(
        |mut writer| {
            let mut from = std::fs::File::open(&args[0]).expect("the CSV");
            let mut out =
                std::io::BufWriter::new(std::fs::File::create(&args[2]).expect("the workbook"));
            let mut piece = vec![0; 1 << 20];
            loop {
                let read = from.read(&mut piece).expect("read");
                if read == 0 {
                    break;
                }
                out.write_all(&writer.push(&piece[..read])?).expect("write");
            }
            out.write_all(&writer.finish()?).expect("write");
            Ok((writer.rows(), xlsx_rust::writer::said_json(&writer.said)))
        },
    );
    match made {
        Ok((rows, said)) => println!("{{\"rows\":{rows},\"said\":{said}}}"),
        Err(error) => println!("{{\"error\":{}}}", xlsx_rust::json(&error)),
    }
}
