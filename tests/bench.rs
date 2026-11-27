//! The sandbox's headless bench prints the timings it is read for.

use std::process::Command;

#[test]
fn bench_prints_life_and_things_times() {
    // `cargo test` builds the examples beside the test binaries:
    // target/<profile>/deps/<this test> and target/<profile>/examples/.
    let mut exe = std::env::current_exe().expect("path of this test");
    exe.pop();
    exe.pop();
    exe.push("examples");
    exe.push(format!("sandbox{}", std::env::consts::EXE_SUFFIX));
    if !exe.exists() {
        // Only when this test is run on its own, before any full build.
        eprintln!("skipped: {} has not been built", exe.display());
        return;
    }
    let out = Command::new(&exe).args(["--bench", "200"]).output().expect("run the sandbox bench");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.trim_start().starts_with("per tick:")).expect("a per tick line");
    for name in ["life", "things"] {
        // "..., life 0.012 ms, ..." -> 0.012
        let value: f64 = line
            .split(", ")
            .find_map(|part| part.strip_prefix(name)?.trim().strip_suffix(" ms")?.parse().ok())
            .unwrap_or_else(|| panic!("no {name} figure in: {line}"));
        assert!(value > 0.0, "{name} time is zero in: {line}");
    }
    let alive: u32 = text
        .split(" creatures)")
        .next()
        .and_then(|t| t.rsplit(' ').next())
        .and_then(|n| n.parse().ok())
        .expect("a creature count");
    assert!(alive > 0, "the bench should have villagers");
}
