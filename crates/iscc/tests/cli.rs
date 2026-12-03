//! The messages of `iscc` (D231): the same text as without colors when the
//! error output is not a terminal (a pipe, here) or `NO_COLOR` is set; in
//! colors with `--color always`: the place in bold, `error` in red, the line
//! of the source and a caret under the column; after a build, what was made.

mod common;
use common::*;

fn iscc(args: &[&str], env: &[(&str, &str)]) -> (i32, String) {
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_iscc"));
    c.args(args);
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stderr).to_string())
}

#[test]
fn messages_in_colors_on_demand() {
    let bad = tmp("cli_bad.isc");
    std::fs::write(&bad, "action main(args: string[k]): i32 {\n    const x = 1 + true;\n    return 0;\n}\n").unwrap();
    let b = bad.to_str().unwrap();
    let plain = format!("{}:2:19: error: expected an integer literal and a numeric type (class Num), found `boolean`\n", b);
    // a pipe: the text of before, whatever NO_COLOR
    assert_eq!(iscc(&["check", b], &[]), (1, plain.clone()));
    assert_eq!(iscc(&["check", b, "--color", "auto"], &[("NO_COLOR", "1")]), (1, plain.clone()));
    assert_eq!(iscc(&["--color=never", "check", b], &[]), (1, plain.clone()));
    // in colors
    let strip = |s: &str| {
        let mut out = String::new();
        let mut esc = false;
        for c in s.chars() {
            match (esc, c) {
                (_, '\u{1b}') => esc = true,
                (true, 'm') => esc = false,
                (true, _) => {}
                (false, c) => out.push(c),
            }
        }
        out
    };
    let (code, err) = iscc(&["check", "--color", "always", b], &[]);
    assert_eq!(code, 1);
    assert!(err.contains("\u{1b}[1;31merror\u{1b}[0m"), "{}", err);
    assert!(strip(&err).contains("2 |     const x = 1 + true;"), "{}", err);
    let caret = err.lines().find(|l| l.ends_with("^\u{1b}[0m")).expect("a caret");
    assert_eq!(strip(caret), format!("  | {}^", " ".repeat(18)));
    // a build: what was made
    let good = tmp("cli_good.isc");
    std::fs::write(&good, "action main(args: string[k]): i32 {\n    print(1);\n    return 0;\n}\n").unwrap();
    let out = tmp("cli_good");
    let (code, err) = iscc(&["build", good.to_str().unwrap(), "-o", out.to_str().unwrap(), "--color", "always"], &[]);
    assert_eq!(code, 0, "{}", err);
    assert!(strip(&err).starts_with("compiled "), "{}", err);
    let (code, err) = iscc(&["build", good.to_str().unwrap(), "-o", out.to_str().unwrap()], &[]);
    assert_eq!((code, err.as_str()), (0, ""));
    // a bad choice
    assert_eq!(iscc(&["check", b, "--color", "sometimes"], &[]).0, 2);
}

/// D232: `iscc completions bash|zsh|fish` prints the completion of the
/// shell; in bash, the commands, the options of each, their values and the
/// `.isc` files and directories (not the other files).
#[test]
fn completion_of_the_shell() {
    let out = |shell: &str| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_iscc")).args(["completions", shell]).output().unwrap();
        assert_eq!(o.status.code(), Some(0), "{}", shell);
        String::from_utf8(o.stdout).unwrap()
    };
    assert!(out("bash").contains("complete -F _iscc iscc"));
    assert!(out("zsh").contains("bashcompinit") && out("zsh").contains("complete -F _iscc iscc"));
    assert!(out("fish").contains("complete -c iscc"));
    assert_eq!(std::process::Command::new(env!("CARGO_BIN_EXE_iscc")).args(["completions", "tcsh"]).output().unwrap().status.code(), Some(2));
    if !std::path::Path::new("/bin/bash").exists() {
        return;
    }
    let dir = tmp("completion_dir");
    let _ = std::fs::create_dir_all(dir.join("sub"));
    for f in ["a.isc", "b.isc", "c.txt"] {
        std::fs::write(dir.join(f), "").unwrap();
    }
    let script = tmp("completion.bash");
    std::fs::write(&script, out("bash")).unwrap();
    let cases: &[(&[&str], &str)] = &[
        (&["iscc", "bu"], "build"),
        (&["iscc", "build", "a.isc", "--i"], "--icon --isa"),
        // (`--icon`: the files `.ico` and the folders, D677)
        (&["iscc", "build", "a.isc", "--icon", ""], "sub"),
        (&["iscc", "build", "a.isc", "--isa", "avx"], "avx avx2 avx512"),
        (&["iscc", "--color", "a"], "always auto"),
        (&["iscc", "completions", ""], "bash fish zsh"),
        (&["iscc", "run", "--l"], "--lanes --link"),
        (&["iscc", "check", ""], "a.isc b.isc sub"),
    ];
    for (words, want) in cases {
        let quoted: Vec<String> = words.iter().map(|w| format!("'{}'", w)).collect();
        let cmd = format!(
            "source '{}'; COMP_WORDS=({}); COMP_CWORD={}; _iscc; printf '%s\\n' \"${{COMPREPLY[@]}}\" | sort | tr '\\n' ' '",
            script.display(),
            quoted.join(" "),
            words.len() - 1
        );
        let o = std::process::Command::new("/bin/bash").arg("-c").arg(&cmd).current_dir(&dir).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), *want, "{:?}: {}", words, String::from_utf8_lossy(&o.stderr));
    }
}

/// `iscc --version` (D251): the version of the workspace.
#[test]
fn version_of_the_compiler() {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_iscc")).arg("--version").output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with(&format!("iscc {} (", env!("CARGO_PKG_VERSION"))), "{}", out);
}

/// `ISC_LINK_ARGS` (D772): its words reach the linker of a static program
/// of Linux. With `--shuffle-sections=.text*=N` the functions of the
/// program and of the runtime are in another order (another file), the
/// program the same; a word the linker does not know fails the build.
#[test]
fn link_args_of_the_environment_reach_the_linker() {
    // (a program built with `ISC_ALLOC=glibc` in the environment is linked
    // with glibc by another path, which does not read the variable: the
    // second run of the suite; the static link is the one of Linux only)
    if !cfg!(target_os = "linux") || std::env::var("ISC_ALLOC").map(|v| v == "glibc").unwrap_or(false) || std::env::var("ISC_CC").is_ok() {
        return;
    }
    let src = tmp("cli_link_args.isc");
    std::fs::write(&src, "function f(n: i64): i64 {\n    return n < 2 ? n : f(n - 1) + f(n - 2);\n}\n\naction main(args: string[k]): i32 {\n    print(sum(map(iota(20), f)));\n    print(args.length);\n    return 0;\n}\n").unwrap();
    let s = src.to_str().unwrap();
    let mut files = Vec::new();
    for (name, more) in [("cli_link_args_0", None), ("cli_link_args_3", Some("--shuffle-sections=.text*=3")), ("cli_link_args_4", Some("--shuffle-sections=.text*=4"))] {
        let out = tmp(name);
        let env: Vec<(&str, &str)> = more.iter().map(|m| ("ISC_LINK_ARGS", *m)).collect();
        let (code, err) = iscc(&["build", s, "-o", out.to_str().unwrap()], &env);
        assert_eq!(code, 0, "{:?}: {}", more, err);
        let r = run_bin(&out, &["a", "b"]);
        assert_eq!((r.code, r.stdout.as_str()), (0, "10945\n2\n"), "{:?}: {}", more, r.stderr);
        files.push(std::fs::read(&out).unwrap());
    }
    assert!(files[0] != files[1] && files[1] != files[2], "the same file with and without a shuffle of its sections: the words did not reach the linker");
    let (code, err) = iscc(&["build", s, "-o", tmp("cli_link_args_bad").to_str().unwrap()], &[("ISC_LINK_ARGS", "--no-such-word-of-a-linker")]);
    assert!(code != 0, "an unknown word of the linker accepted: {}", err);
}
