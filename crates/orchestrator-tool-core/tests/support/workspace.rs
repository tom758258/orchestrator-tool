use std::{env, path::Path, process::Command};

// An executable name may be checked as a file and then searched on PATH.
// Run just this opt-in test at the old Cargo working directory without
// changing the directory of other tests running in the same process.
pub fn run_ignored_test(name: &str, test: fn()) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if env::current_dir().unwrap().canonicalize().unwrap() == root.canonicalize().unwrap() {
        test();
    } else {
        let status = Command::new(env::current_exe().unwrap())
            .args(["--ignored", "--exact", name])
            .current_dir(root)
            .status()
            .unwrap();
        assert!(status.success(), "{name} failed in the workspace root");
    }
}
