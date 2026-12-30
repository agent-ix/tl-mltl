//! Process-level tests for the `ci_guard` CI entry point (NFR-006).
//!
//! These spawn the actual compiled binary against fixture Makefiles rather
//! than calling `src/ci_guard.rs`'s functions directly — the library-level
//! unit tests in that module already exercise the static-inspection,
//! MAKEFLAGS, and reconciliation logic in isolation (TC-130, TC-131, TC-133,
//! TC-134). This file is the integration layer: TC-132 (real recipes write
//! real records), and TC-135/TC-136, which reproduce the exact measurement
//! from Linear TL-65 / `agent-ix/tl-mltl#14` and its positive control.

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn ci_guard_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ci_guard")
}

/// A fixture Makefile with two `ci` prerequisites, `gate-a` and `gate-b`,
/// each running `cmd` and then calling this binary's `record` subcommand —
/// exactly the pattern the real Makefile now uses for all gates.
fn fixture_makefile(cmd: &str, extra_header: &str) -> String {
    let guard = ci_guard_bin();
    format!(
        "{extra_header}.PHONY: ci gate-a gate-b\n\
         ci: gate-a gate-b\n\
         \n\
         gate-a:\n\
         \t{cmd}\n\
         \t\"{guard}\" record gate-a\n\
         \n\
         gate-b:\n\
         \t{cmd}\n\
         \t\"{guard}\" record gate-b\n"
    )
}

fn run_guard(dir: &Path) -> Output {
    Command::new(ci_guard_bin())
        .args(["ci", "--dir"])
        .arg(dir)
        .env_remove("MAKEFLAGS")
        .output()
        .expect("failed to spawn ci_guard")
}

// An unmodified fixture, clean environment, every gate genuinely passing —
// zero exit, no violation.
#[doc = "Trace: TC-136, NFR-006-AC-7"]
#[test]
fn clean_makefile_passes() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Makefile"), fixture_makefile("true", "")).unwrap();

    let output = run_guard(dir.path());
    assert!(
        output.status.success(),
        "expected success, got {:?}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // Every declared gate has a record from this run.
    let gates_dir = dir.path().join("target/ci-gates");
    assert!(gates_dir.join("gate-a.json").exists());
    assert!(gates_dir.join("gate-b.json").exists());
}

// A `for`/`case` recipe using ordinary shell control-flow semicolons must not
// be over-flagged — the positive control also exercises this directly rather
// than only the library-level unit test.
#[doc = "Trace: TC-136, NFR-006-AC-7"]
#[test]
fn clean_makefile_with_control_flow_semicolons_passes() {
    let dir = tempfile::tempdir().unwrap();
    let guard = ci_guard_bin();
    let makefile = format!(
        ".PHONY: ci gate-a\n\
         ci: gate-a\n\
         \n\
         gate-a:\n\
         \tfor f in a b c; do case $$f in a) true ;; *) true ;; esac; done\n\
         \t\"{guard}\" record gate-a\n"
    );
    fs::write(dir.path().join("Makefile"), makefile).unwrap();

    let output = run_guard(dir.path());
    assert!(
        output.status.success(),
        "expected success, got {:?}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

// First reproduction of the tracked measurement: `.IGNORE:` prepended — the
// entry point refuses before Make ever runs, via static inspection, not via
// reconciliation.
#[doc = "Trace: TC-135, NFR-006-AC-6"]
#[test]
fn ignore_directive_is_refused_before_make_runs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("Makefile"),
        fixture_makefile("false", ".IGNORE:\n"),
    )
    .unwrap();

    let output = run_guard(dir.path());
    assert!(!output.status.success(), "expected refusal, got success");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("ignore-directive"),
        "expected the static scan to name ignore-directive, got: {stderr}"
    );

    // Refused before Make ran at all: no completion records exist.
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// Second reproduction of the tracked measurement: a skeleton where every
// recipe is a failing stub, with no execution-control directive present at
// all. Static inspection finds nothing to object to; Make itself stops at
// the first failing gate exactly as it would unguarded. The entry point
// still refuses — this time via reconciliation, because the failing gate
// never wrote a completion record, proving reconciliation is a distinct,
// independently effective mechanism from the static scan.
#[doc = "Trace: TC-135, NFR-006-AC-6"]
#[test]
fn all_failing_recipes_are_refused_via_reconciliation() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Makefile"), fixture_makefile("false", "")).unwrap();

    let output = run_guard(dir.path());
    assert!(!output.status.success(), "expected refusal, got success");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing completion record: gate-a"),
        "expected a reconciliation violation naming gate-a, got: {stderr}"
    );

    // gate-a's own recipe failed before reaching the record line.
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// A real recipe writes its own completion record only on its own successful
// completion — the failing gate above wrote none; this confirms the positive
// half directly, independent of the reconciliation check that consumes it.
#[doc = "Trace: TC-132, NFR-006-AC-3"]
#[test]
fn successful_recipe_writes_its_own_record_only() {
    let dir = tempfile::tempdir().unwrap();
    // gate-a succeeds, gate-b fails, using two different fixture commands.
    let guard = ci_guard_bin();
    let makefile = format!(
        ".PHONY: ci gate-a gate-b\n\
         ci: gate-a gate-b\n\
         \n\
         gate-a:\n\
         \ttrue\n\
         \t\"{guard}\" record gate-a\n\
         \n\
         gate-b:\n\
         \tfalse\n\
         \t\"{guard}\" record gate-b\n"
    );
    fs::write(dir.path().join("Makefile"), makefile).unwrap();

    let _output = run_guard(dir.path());
    let gates_dir = dir.path().join("target/ci-gates");
    assert!(
        gates_dir.join("gate-a.json").exists(),
        "gate-a succeeded and must have a record"
    );
    assert!(
        !gates_dir.join("gate-b.json").exists(),
        "gate-b failed before its record line ran and must have none"
    );
}

// Third reproduction of the tracked measurement, and the direct focus of
// this plan (NFR-006 Statement): a recipe line joining a failing check and
// the record call with a bare `;` used to defeat the entire mechanism
// (static scan, reconciliation, and the trailing raw-exit-code check
// together), because Make's exit status for the line is `ci_guard
// record`'s (always 0), not the check's. Fixed by extending the static
// scan to flag a bare `;` command separator, built in from the start rather
// than discovered as a later review finding; this test would have observed
// a false success (exit 0) without that fix.
#[doc = "Trace: TC-135, NFR-006-AC-1, NFR-006-AC-6"]
#[test]
fn semicolon_chained_check_and_record_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let guard = ci_guard_bin();
    let makefile = format!(
        ".PHONY: ci gate-a\n\
         ci: gate-a\n\
         \n\
         gate-a:\n\
         \tfalse; \"{guard}\" record gate-a\n"
    );
    fs::write(dir.path().join("Makefile"), makefile).unwrap();

    let output = run_guard(dir.path());
    assert!(
        !output.status.success(),
        "a semicolon-chained check+record line must not report success"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("recipe-chains-commands"),
        "expected the static scan to name recipe-chains-commands, got: {stderr}"
    );

    // Refused before Make ran at all: no completion record exists, so even
    // if the static scan regressed, reconciliation would still have nothing
    // to falsely accept here.
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// A record file present from an unrelated prior run must not count as a
// pass for the current run — the guard resets the gates directory before
// every invocation (NFR-006-AC-5's defense-in-depth alongside the run-id
// check already unit-tested in src/ci_guard.rs).
#[doc = "Trace: TC-134, NFR-006-AC-5"]
#[test]
fn stale_record_from_a_prior_run_does_not_leak_into_a_pass() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Makefile"), fixture_makefile("false", "")).unwrap();

    let gates_dir = dir.path().join("target/ci-gates");
    fs::create_dir_all(&gates_dir).unwrap();
    fs::write(
        gates_dir.join("gate-a.json"),
        br#"{"gate":"gate-a","run_id":"a-run-from-yesterday"}"#,
    )
    .unwrap();

    let output = run_guard(dir.path());
    assert!(
        !output.status.success(),
        "a stale record must not make a failing run report success"
    );
}

// A completion record removed after being written is treated as absent, not
// a pass — the entry point reads records only once, after Make returns, so
// this exercises reconciliation's own absence handling directly rather than
// only via a wrong run id.
#[doc = "Trace: TC-134, NFR-006-AC-5"]
#[test]
fn removed_record_is_treated_as_absent() {
    let dir = tempfile::tempdir().unwrap();
    // gate-a writes a record then the recipe itself deletes it before
    // ci_guard reads back the gates directory, simulating a record removed
    // after being written.
    let guard = ci_guard_bin();
    let makefile = format!(
        ".PHONY: ci gate-a\n\
         ci: gate-a\n\
         \n\
         gate-a:\n\
         \ttrue\n\
         \t\"{guard}\" record gate-a\n\
         \trm -f target/ci-gates/gate-a.json\n"
    );
    fs::write(dir.path().join("Makefile"), makefile).unwrap();

    let output = run_guard(dir.path());
    assert!(
        !output.status.success(),
        "a record removed after being written must not report success"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing completion record: gate-a"),
        "expected a reconciliation violation naming gate-a, got: {stderr}"
    );
}

// An invocation whose calling environment sets MAKEFLAGS to an
// -i/-k-equivalent value, including a bundled form, is refused before Make
// ever runs — demonstrated end-to-end against the real compiled binary,
// independent of the static-text check (NFR-006-AC-2's own control).
#[doc = "Trace: TC-131, NFR-006-AC-2"]
#[test]
fn bundled_makeflags_ignore_errors_is_refused_before_make_runs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Makefile"), fixture_makefile("false", "")).unwrap();

    let output = Command::new(ci_guard_bin())
        .args(["ci", "--dir"])
        .arg(dir.path())
        .env("MAKEFLAGS", "ik")
        .output()
        .expect("failed to spawn ci_guard");

    assert!(
        !output.status.success(),
        "a bundled -ik-equivalent MAKEFLAGS must be refused before Make runs"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("MAKEFLAGS"),
        "expected the environment check to name MAKEFLAGS, got: {stderr}"
    );

    // Refused before Make ran at all: no completion records exist.
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// SR-055/FND-001, reproduced end-to-end against the real compiled binary:
// GNU Make accepts `@`/`-`/`+` recipe prefixes in any order, immediately
// following each other. `@-false` is exactly as error-ignoring as `-false`
// (just also silent), so Make continues past the failing check to the
// `ci_guard record` call and a genuine, correct-run-id completion record
// gets written for a gate whose own check failed — unless the static scan
// recognizes `-` anywhere in the leading prefix run, not only as the
// literal first character.
#[doc = "Trace: TC-135, NFR-006-AC-1, NFR-006-AC-6"]
#[test]
fn at_dash_prefixed_recipe_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let guard = ci_guard_bin();
    let makefile = format!(
        ".PHONY: ci gate-a\n\
         ci: gate-a\n\
         \n\
         gate-a:\n\
         \t@-false\n\
         \t\"{guard}\" record gate-a\n"
    );
    fs::write(dir.path().join("Makefile"), makefile).unwrap();

    let output = run_guard(dir.path());
    assert!(
        !output.status.success(),
        "an @-prefixed error-ignoring recipe line must not report success"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("dash-prefixed-recipe"),
        "expected the static scan to name dash-prefixed-recipe, got: {stderr}"
    );
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// The `+-` ordering (always-run, then ignore-errors) is the same class as
// `@-`, with a different silent/always-run prefix character first.
#[doc = "Trace: TC-135, NFR-006-AC-1, NFR-006-AC-6"]
#[test]
fn plus_dash_prefixed_recipe_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let guard = ci_guard_bin();
    let makefile = format!(
        ".PHONY: ci gate-a\n\
         ci: gate-a\n\
         \n\
         gate-a:\n\
         \t+-false\n\
         \t\"{guard}\" record gate-a\n"
    );
    fs::write(dir.path().join("Makefile"), makefile).unwrap();

    let output = run_guard(dir.path());
    assert!(
        !output.status.success(),
        "a +-prefixed error-ignoring recipe line must not report success"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("dash-prefixed-recipe"),
        "expected the static scan to name dash-prefixed-recipe, got: {stderr}"
    );
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// Follow-up adversarial pass, reproduced end-to-end against the real
// compiled binary: real GNU Make tolerates whitespace between recipe-prefix
// characters and still applies them, so `@ -false` ignores the recipe's
// failure exactly like `@-false` — a gap in the first fix, which stopped
// its scan at the first space.
#[doc = "Trace: TC-135, NFR-006-AC-1, NFR-006-AC-6"]
#[test]
fn at_space_dash_prefixed_recipe_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let guard = ci_guard_bin();
    let makefile = format!(
        ".PHONY: ci gate-a\n\
         ci: gate-a\n\
         \n\
         gate-a:\n\
         \t@ -false\n\
         \t\"{guard}\" record gate-a\n"
    );
    fs::write(dir.path().join("Makefile"), makefile).unwrap();

    let output = run_guard(dir.path());
    assert!(
        !output.status.success(),
        "an '@ -false' error-ignoring recipe line must not report success"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("dash-prefixed-recipe"),
        "expected the static scan to name dash-prefixed-recipe, got: {stderr}"
    );
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// Same class with `+` as the leading prefix character instead of `@`.
#[doc = "Trace: TC-135, NFR-006-AC-1, NFR-006-AC-6"]
#[test]
fn plus_space_dash_prefixed_recipe_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let guard = ci_guard_bin();
    let makefile = format!(
        ".PHONY: ci gate-a\n\
         ci: gate-a\n\
         \n\
         gate-a:\n\
         \t+ -false\n\
         \t\"{guard}\" record gate-a\n"
    );
    fs::write(dir.path().join("Makefile"), makefile).unwrap();

    let output = run_guard(dir.path());
    assert!(
        !output.status.success(),
        "a '+ -false' error-ignoring recipe line must not report success"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("dash-prefixed-recipe"),
        "expected the static scan to name dash-prefixed-recipe, got: {stderr}"
    );
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// SR-055/FND-002, reproduced end-to-end against the real compiled binary:
// `export MAKEFLAGS := -i` as the Makefile's first line genuinely
// suppresses prerequisite-failure propagation for this `make` invocation —
// not only a sub-make — and is invisible to the calling-environment
// MAKEFLAGS check because it is set from inside the Makefile rather than
// inherited. The bare (non-`export`) form was already refused before this
// fix, isolating `export` as the exact gap this test closes.
#[doc = "Trace: TC-135, NFR-006-AC-1, NFR-006-AC-6"]
#[test]
fn exported_makeflags_directive_is_refused_before_make_runs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("Makefile"),
        fixture_makefile("false", "export MAKEFLAGS := -i\n"),
    )
    .unwrap();

    let output = run_guard(dir.path());
    assert!(
        !output.status.success(),
        "an `export MAKEFLAGS := -i` directive must not report success"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("makeflags-assignment"),
        "expected the static scan to name makeflags-assignment, got: {stderr}"
    );

    // Refused before Make ran at all: no completion records exist.
    assert!(!dir.path().join("target/ci-gates/gate-a.json").exists());
}

// README and CLAUDE.md name the guarded entry point, and no hosted workflow
// step runs a bare `make ci`.
#[doc = "Trace: TC-137, NFR-006-AC-8"]
#[test]
fn documented_and_hosted_gate_invocations_name_the_guarded_entry_point() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for doc in ["README.md", "CLAUDE.md"] {
        let text = fs::read_to_string(root.join(doc)).expect("doc is readable");
        assert!(
            text.contains("make guarded-ci"),
            "{doc} must name `make guarded-ci`"
        );
    }
    let mut workflows = 0;
    for entry in fs::read_dir(root.join(".github/workflows")).expect("workflows dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("yml") {
            continue;
        }
        workflows += 1;
        let text = fs::read_to_string(&path).expect("workflow is readable");
        for line in text.lines() {
            let step = line.trim();
            assert!(
                !(step.starts_with("run:") && step.contains("make ci")),
                "{} runs a bare `make ci`: {step}",
                path.display()
            );
        }
    }
    assert!(workflows > 0, "no workflows found");
}
