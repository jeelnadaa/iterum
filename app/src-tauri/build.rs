fn main() {
    // The tests of the engine don't need the interface, but Tauri wants its folder to exist.
    let dist = std::path::Path::new("../dist");
    if !dist.join("index.html").exists() {
        std::fs::create_dir_all(dist).expect("app/dist can be made");
        std::fs::write(dist.join("index.html"), "Run `npm run build -w iterum` first.").expect("app/dist can be written");
    }
    tauri_build::build();
}
