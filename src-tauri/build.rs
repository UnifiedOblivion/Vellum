fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_SANDBOX");
    if std::env::var_os("CARGO_FEATURE_SANDBOX").is_some() {
        // A sandbox build (see src/sandbox.rs) gets its own identifier, so its single-instance
        // lock and WebView2 profile are separate from the installed app's. Tauri merges this
        // JSON over tauri.conf.json twice: in tauri-build below, and in `generate_context!`
        // while the crate compiles, which is what the second line is for.
        let over = r#"{"identifier":"app.vellum.sandbox"}"#;
        std::env::set_var("TAURI_CONFIG", over);
        println!("cargo:rustc-env=TAURI_CONFIG={over}");
    }
    tauri_build::build()
}
