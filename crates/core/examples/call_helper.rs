//! Asks an installed helper for a greeting. The release check runs it under two names: beside the
//! helper as `iterum-cli.exe`, which must work, and under its own name, which must be refused.
fn main() {
    let helper = std::env::args().nth(1).expect("which helper?");
    match iterum_core::admin::Channel::open(std::path::Path::new(&helper)) {
        Ok(_) => println!("answered"),
        Err(e) => println!("refused: {e}"),
    }
}
