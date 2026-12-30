//! `xlsx <file> [sheet]`: the bench's answer on native, as one line of JSON.
fn main() {
    let mut args = std::env::args().skip(1);
    let bytes = std::fs::read(args.next().expect("a file")).expect("read");
    match xlsx_rust::answer(bytes, args.next().as_deref()) {
        Ok(answer) => println!("{answer}"),
        Err(error) => println!("{{\"error\":{}}}", xlsx_rust::json(&error)),
    }
}
