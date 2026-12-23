use std::path::{Path, PathBuf};

// Cargo runs each test in its package directory. Keep caller-supplied test
// paths relative to the workspace root, as they were before the split.
pub fn from_env(name: &str) -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace member under crates/");
    std::env::var_os(name).map(|path| root.join(path))
}
