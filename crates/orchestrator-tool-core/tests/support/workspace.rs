use std::{
    env,
    io::{self, Read},
    path::Path,
    process::{self, Command, Stdio},
};

// An executable name may be checked as a file and then searched on PATH.
// Run just this opt-in test at the old Cargo working directory without
// changing the directory of other tests running in the same process.
pub fn run_ignored_test(name: &str, test: fn()) {
    const PARENT_PIPE: &str = "ORCHESTRATOR_TEST_PARENT_PIPE";
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if env::current_dir().unwrap().canonicalize().unwrap() == root.canonicalize().unwrap() {
        if env::var(PARENT_PIPE).as_deref() == Ok(name) {
            // Only the isolated test has this pipe. EOF means its parent was stopped.
            std::thread::spawn(|| {
                let _ = io::stdin().read_exact(&mut [0]);
                process::exit(1);
            });
        }
        test();
    } else {
        let mut child = Command::new(env::current_exe().unwrap())
            .args(["--ignored", "--exact", name])
            .current_dir(root)
            .env(PARENT_PIPE, name)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        // Child::wait closes stdin unless we keep the write end here.
        let _pipe = child.stdin.take().unwrap();
        let status = child.wait().unwrap();
        assert!(status.success(), "{name} failed in the workspace root");
    }
}
