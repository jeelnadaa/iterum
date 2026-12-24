//! Does the few things that need an administrator, for as long as Iterum needs them. It takes no
//! commands from the command line, only from the pipe of the Iterum that started it.
#![windows_subsystem = "windows"]

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r = match a.as_slice() {
        [c, name] if c == "--channel" => iterum_core::admin::serve(name),
        _ => std::process::exit(2),
    };
    if r.is_err() {
        std::process::exit(1);
    }
}
