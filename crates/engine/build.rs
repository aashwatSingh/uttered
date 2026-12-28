fn main() {
    println!("cargo:rerun-if-changed=native/guard.cc");
    if std::env::var_os("DOCS_RS").is_some() {
        return;
    }
    // `/EHs`, not the usual `/EHsc`: the compiler must not assume that the
    // library's `extern "C"` functions never throw.
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("native/guard.cc")
        .flag_if_supported("/EHs")
        .compile("uttered_guard");
}
