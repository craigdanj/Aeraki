fn main() {
    if let Err(e) = ichos::standalone::run::<aeraki::Aeraki>() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
