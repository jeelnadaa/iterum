//! Prints the BLAKE3 hash of a file. The release build uses it to tie Iterum to its helper.
fn main() {
    let f = std::env::args().nth(1).expect("which file?");
    println!("{}", iterum_core::format::crypto::hex(&iterum_core::files::hash_file(std::path::Path::new(&f)).expect("it can be read").0));
}
