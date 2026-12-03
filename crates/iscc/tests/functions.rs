//! Functions as values beyond D114 (the v1 of SPEC section 11): functions
//! returned by functions (D152), and the other holes of the guide's "Not
//! implemented yet". The interpreter and the compiled program print the
//! same text, with 1 and 4 threads, and the compiled program frees
//! everything (Valgrind, when installed).

mod common;
use common::*;

fn valgrind_clean(src: &str, name: &str, args: &[&str]) {
    checked_clean(src, name, args);
    let Some(vg) = valgrind_path() else {
        eprintln!("valgrind not run (not installed, or ISC_TEST_NO_VALGRIND): {} skipped", name);
        return;
    };
    let opts = isc_codegen::Options { isa: isc_codegen::Isa::Avx2, ..isc_codegen::Options::default() };
    let bin = compile_glibc(src, &format!("{}_vg", name), opts);
    let out = std::process::Command::new(vg)
        .args(["--error-exitcode=9", "--leak-check=full", "--errors-for-leak-kinds=definite,indirect", "-q"])
        .arg(&bin)
        .args(args)
        .env("ISC_ALLOC", "glibc")
        .env("ISC_THREADS", "2")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{} under valgrind:\n{}", name, err);
}

fn agree(src: &str, name: &str, args: &[&str], expected: &str) {
    assert_eq!(interp_ok(src, args), expected, "interpreter");
    let bin = compile(src, name);
    for t in [1, 4] {
        let r = run_bin_threads(&bin, args, Some(t));
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert_eq!(r.stdout, expected, "compiled, {} threads", t);
    }
    valgrind_clean(src, name, args);
}

fn error(src: &str) -> String {
    match iscc::frontend("test.isc", src) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e,
    }
}

const RETURNED: &str = r#"function adder(k: f64): (x: f64) => f64 {
    return (x) => x + k;
}

function compose(f: (x: f64) => f64, g: (x: f64) => f64): (x: f64) => f64 {
    return (x) => g(f(x));
}

function clamper(xs: f64[n]): (x: f64) => f64 {
    const m = sum(xs) / f64(n);
    const [lo, hi] = [m - 1.0, m + 1.0] as const;
    return (x) => x < lo ? lo : x > hi ? hi : x;
}

function pick(up: boolean): (x: f64) => f64 {
    if (up) return adder(1.0);
    return (x) => x * 10.0;
}

function repeat(k: size): (v: f64) => f64[k] {
    return (v) => fill(k, v);
}

action main(args: string[k]): i32 {
    const add3 = adder(3.0);
    print(add3(1.5));
    print(map(iota(4), (i) => adder(f64(i))(0.5)));
    const h = compose(adder(1.0), (x) => x * 2.0);
    print(map([1.0, 2.0, 3.0], h));
    print(map([0.0, 5.0, 10.0], clamper([4.0, 6.0])));
    print(map([1.0, 2.0], pick(args.length > 0)));
    print(map([1.0, 2.0], pick(args.length > 5)));
    print(iota(3).map((i) => f64(i)).map(adder(sum([1.0, 2.0]))));
    print(repeat(3)(0.5));
    return 0;
}
"#;

/// A function returned by a function (D152): the callee is inlined, the
/// values the returned function reads computed once.
#[test]
fn functions_returned_by_functions() {
    agree(RETURNED, "fn_returned", &["a"], "4.5\n[0.5, 1.5, 2.5, 3.5]\n[4, 6, 8]\n[4, 5, 6]\n[2, 3]\n[10, 20]\n[3, 4, 5]\n[0.5, 0.5, 0.5]\n");
    // the value read is computed once, outside the loop of `map`
    let src = "function adder(k: f64): (x: f64) => f64 {\n    return (x) => x + k;\n}\n\naction main(args: string[k]): i32 {\n    const x = readF64(args[0]);\n    print(sum(map(x, adder(sum(x)))));\n    return 0;\n}\n";
    let p = iscc::frontend("t.isc", src).unwrap();
    let ir = isc_ir::print::program(&p);
    let k = ir.find("let k%").expect("the value read is bound");
    let m = ir.find("map/1").unwrap();
    assert!(k < m, "{}", ir);
    // a recursive function cannot return a function: it is not inlined
    let e = error("function f(n: i64): (x: i64) => i64 {\n    if (n == 0) return (x) => x;\n    return f(n - 1);\n}\n\naction main(args: string[k]): i32 {\n    print(f(3)(1));\n    return 0;\n}\n");
    assert!(e.contains("a function returned by a recursive function"), "{}", e);
}

const DEEP: &str = r#"type Scale = By(f64) | Not;

type Op = Scaled([f64, Scale]) | Shift(Scale, f64) | Keep;

type List = Nil | Cons(f64, List);

action main(args: string[k]): i32 {
    const ops = [Scaled([1.0, By(3.0)] as const), Shift(By(2.0), 0.5), Shift(Not, 7.0), Keep];
    for_each(ops);
    const l = Cons(2.0, Cons(5.0, Nil));
    const f = match (l) {
        Cons(a, Cons(b, _)) => (v) => v * a + b,
        _ => (v) => v,
    };
    print(map([1.0, 2.0], f));
    return 0;
}

action for_each(ops: Op[n]): void {
    print(map(iota(n), (i) => {
        const f = match (ops[i]) {
            Scaled([w, By(c)]) => (v) => v * w * c,
            Shift(By(c), d) => (v) => v + c + d,
            Shift(Not, d) => (v) => v - d,
            _ => (v) => v,
        };
        return f(10.0);
    }));
}
"#;

const SHORT: &str = r#"type List = Nil | Cons(f64, List);

function build(n: i64): List {
    if (n == 0) return Nil;
    return Cons(f64(n), build(n - 1));
}

action main(args: string[k]): i32 {
    const l = build(parseI64(args[0]));
    const f = match (l) {
        Cons(a, Cons(b, _)) => (v) => v * a + b,
        _ => (v) => v,
    };
    print(map([1.0, 2.0], f));
    return 0;
}
"#;

/// A function chosen by `match` reads variables bound at any depth of its
/// pattern (D152); a part read through a node of a recursive type below the
/// first level is read only when the arm matches.
#[test]
fn functions_chosen_by_deep_patterns() {
    agree(DEEP, "fn_deep", &[], "[30, 12.5, 3, 10]\n[7, 9]\n");
    for (n, want) in [("0", "[1, 2]\n"), ("1", "[1, 2]\n"), ("2", "[3, 5]\n"), ("3", "[5, 8]\n")] {
        agree(SHORT, &format!("fn_short_{}", n), &[n], want);
    }
}

const REC_SIZES: &str = r#"function iterate(f: (x: f64) => f64, x: f64, k: i64): f64 {
    if (k == 0) return x;
    return iterate(f, f(x), k - 1);
}

function depth(f: (x: i64) => i64, x: i64): i64 {
    if (x <= 1) return 0;
    return 1 + depth(f, f(x));
}

function normalized(xs: f64[n]): f64 {
    return iterate((v) => v / f64(n), 1000.0, 3);
}

function spread(xs: f64[n], k: size): f64 {
    return iterate((v) => sum(fill(k, v)) + f64(n), 1.0, 2);
}

action main(args: string[k]): i32 {
    print(normalized([1.0, 2.0, 3.0, 4.0]));
    print(spread([1.0, 2.0], 3));
    const m = args.length;
    print(depth((x) => x / (m + 1), 1000));
    return 0;
}
"#;

/// A recursive function given a lambda that reads sizes of its context
/// (D152): the sizes, like the values it captures (D131), are parameters
/// of the specialization.
#[test]
fn recursive_functions_given_lambdas_that_read_sizes() {
    agree(REC_SIZES, "fn_rec_sizes", &["a", "b"], "15.625\n17\n6\n");
}

const IN_SUMS: &str = r#"type Option<T> = None | Some(T);

type Op = Apply((x: f64) => f64) | Const(f64);

type Pipe = End | Step((x: f64) => f64, Pipe);

function double(v: f64): f64 {
    return v * 2.0;
}

function mk(f: (x: f64) => f64): Op {
    return Apply(f);
}

function run(op: Op, x: f64): f64 {
    return match (op) {
        Apply(f) => f(x),
        Const(c) => c,
    };
}

function through(p: Pipe, x: f64): f64 {
    return match (p) {
        End => x,
        Step(f, rest) => through(rest, f(x)),
    };
}

function orElse(o: Option<(x: f64) => f64>, x: f64): f64 {
    return match (o) {
        Some(f) => f(x),
        None => -1.0,
    };
}

action main(args: string[k]): i32 {
    const up = args.length > 0;
    const ops = [Apply((v) => v + 1.0), Const(7.0), mk(Math.sqrt), Apply(up ? double : (v) => v * v), mk(double)];
    print(map(ops, (o) => run(o, 16.0)));
    const p = Step(double, Step((v) => v - 1.0, Step(Math.sqrt, End)));
    print(through(p, 12.5));
    print(orElse(Some((v) => v * 10.0), 2.0));
    print(orElse(None, 2.0));
    const g = match (ops[0]) {
        Apply(f) => f,
        Const(c) => (x) => c,
    };
    print(g(1.0));
    return 0;
}
"#;

/// Functions in sum types (D153): a value holds the code of its function
/// among those the program stores in that field; a call is a branch on
/// the code. A generic type, a recursive type walked by a recursive
/// function, a function chosen at run time, a function given to a helper.
#[test]
fn functions_in_sum_types() {
    agree(IN_SUMS, "fn_in_sums", &["a"], "[17, 7, 4, 32, 32]\n4.898979485566356\n20\n-1\n2\n");
    agree(IN_SUMS, "fn_in_sums_b", &[], "[17, 7, 4, 256, 32]\n4.898979485566356\n20\n-1\n2\n");
    let e = error("type Op = Apply((x: f64) => f64) | Const(f64);\n\naction main(args: string[k]): i32 {\n    const k = 3.0;\n    const o = Apply((v) => v * k);\n    return 0;\n}\n");
    assert!(e.contains("test.isc:5:21: error: a function stored in a value of a sum type cannot read a variable or a size of its context"), "{}", e);
    let e = error("type Op = Apply((x: f64) => f64) | Const(f64);\n\naction main(args: string[k]): i32 {\n    print(Apply((v) => v));\n    return 0;\n}\n");
    assert!(e.contains("a function cannot be printed"), "{}", e);
    let e = error("type Op = Apply((x: f64) => f64) | Const(f64);\n\naction main(args: string[k]): i32 {\n    print(Apply((v) => v) == Const(1.0));\n    return 0;\n}\n");
    assert!(e.contains("class Eq"), "{}", e);
}

/// D202: the base case of a recursive function (`if (c) base else ...`,
/// `c` and `base` without call, allocation or panic, `base` a scalar or a
/// constructor without payload) is computed by its callers, the call made
/// only for the other branch. A number, a tree, a list, mutual recursion;
/// left as calls: a base case that divides (it may panic, at its own line),
/// one that makes an array, a condition that calls. The interpreter's
/// results and panic.
#[test]
fn base_cases_computed_by_the_callers() {
    let src = "type Tree = Leaf | Node(Tree, i64, Tree);
type List = Nil | Cons(i64, List);
function fib(n: i64): i64 {
    if (n < 2) return n;
    return fib(n - 1) + fib(n - 2);
}
function make(d: i64, k: i64): Tree {
    if (d == 0) return Leaf;
    return Node(make(d - 1, 2 * k), k, make(d - 1, 2 * k + 1));
}
function weigh(t: Tree): i64 {
    return match (t) {
        Leaf => 0,
        Node(l, v, r) => v + weigh(l) - weigh(r),
    };
}
function upTo(k: i64): List {
    if (k == 0) return Nil;
    return Cons(k, upTo(k - 1));
}
function len(l: List): i64 {
    return match (l) {
        Nil => 0,
        Cons(x, rest) => 1 + len(rest),
    };
}
function isEven(n: i64): boolean {
    if (n == 0) return true;
    return isOdd(n - 1);
}
function isOdd(n: i64): boolean {
    if (n == 0) return false;
    return isEven(n - 1);
}
function share(n: i64, d: i64): i64 {
    if (n == 0) return 100 / d;
    return share(n - 1, d) + 1;
}
function ramp(n: i64): i64[2] {
    if (n == 0) return [7, 8];
    return map(ramp(n - 1), (x) => x + 1);
}
function deep(n: i64): i64 {
    if (fib(n) < 3) return 1;
    return deep(n - 1) + deep(n - 2);
}
action main(args: string[k]): i32 {
    print(fib(25));
    print(weigh(make(12, 1)));
    print(len(upTo(5000)));
    print([isEven(10), isOdd(7), isEven(3)]);
    print(share(5, 4));
    print(ramp(6));
    print(deep(15));
    print(share(3, args.length - 1));
    return 0;
}
";
    let bin = compile(src, "base_cases");
    let want = interp_panic(src, &["x"]);
    let r = run_bin(&bin, &["x"]);
    assert_eq!(r.code, 101, "{}", r.stderr);
    assert!(r.stderr.contains(&want), "{} / {}", r.stderr, want);
    let want_out = "75025\n";
    assert!(r.stdout.starts_with(want_out), "{}", r.stdout);
    let full = interp_ok(&src.replace("    print(share(3, args.length - 1));\n", ""), &[]);
    let bin2 = compile(&src.replace("    print(share(3, args.length - 1));\n", ""), "base_cases_ok");
    let r2 = run_bin(&bin2, &[]);
    assert_eq!((r2.code, r2.stdout.as_str()), (0, full.as_str()), "{}", r2.stderr);
    assert_eq!(r.stdout, full, "the output before the panic");
}

/// D203: `x.length` is the length whatever the program declares: a
/// function `len` of its own (which `len(x)` calls) does not change it.
#[test]
fn length_is_not_a_function_of_the_program() {
    let src = "function len(x: i64): i64 {
    return x + 1;
}
action main(args: string[k]): i32 {
    const xs = [4, 5, 6];
    print([xs.length, len(41), args.length, \"abc\".length]);
    return 0;
}
";
    agree(src, "own_len", &["a", "b"], "[3, 42, 2, 3]\n");
}

/// D204: the lengths fixed by the types (`f64[3]`) are constants of the
/// generated code, and every test of a size still reads the real one: an
/// array of a size known at run time given to a function or to a recursive
/// function (tested on entry) that expects `f64[3]` panics as before; an
/// index out of a fixed array too. A record of fixed arrays through a tail
/// loop, an array of arrays. The interpreter's outputs and panics.
#[test]
fn fixed_lengths_keep_every_test_of_a_size() {
    let src = "type Pair = { a: f64[3], b: f64[3] };
function norm3(x: f64[3]): f64 {
    return Math.sqrt(sum(x * x));
}
function spin(p: Pair, k: i64): Pair {
    if (k == 0) return p;
    return spin({ a: p.b, b: p.a + p.b * 0.5 }, k - 1);
}
function last(x: f64[3], k: i64): f64 {
    if (k == 0) return x[2];
    return last(x, k - 1);
}
action main(args: string[k]): i32 {
    const n = parseI64(args[0]);
    const dyn = fill(n, 1.5);
    const p = spin({ a: [1.0, 2.0, 3.0], b: [0.5, 0.25, 0.125] }, 20);
    print(p.a);
    print(norm3(p.b));
    const m = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]];
    print(map(m, (r) => sum(r)));
    print(m[1][2]);
    const i = parseI64(args[1]);
    print([1, 2, 3, 4, 5][i]);
    print(parseI64(args[2]) == 0 ? norm3(dyn) : last(dyn, 3));
    return 0;
}
";
    let bin = compile(src, "fixed_lengths");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains(", i64 3, 1"), "no length fixed in the generated code");
    let want = interp_ok(src, &["3", "1", "0"]);
    let r = run_bin(&bin, &["3", "1", "0"]);
    assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{}", r.stderr);
    let want = interp_ok(src, &["3", "1", "1"]);
    let r = run_bin(&bin, &["3", "1", "1"]);
    assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{}", r.stderr);
    for args in [["4", "1", "0"], ["4", "1", "1"], ["2", "1", "1"], ["3", "5", "0"]] {
        let m = interp_panic(src, &args);
        let r = run_bin(&bin, &args);
        assert_eq!(r.code, 101, "{:?}: {}", args, r.stderr);
        assert!(r.stderr.contains(&m), "{:?}: {} / {}", args, r.stderr, m);
    }
}

/// D205: a loop of a constant count of at most 16 (a `fold` over `iota(10)`,
/// a `map` over a fixed array) is unrolled whole (`llvm.loop.unroll.full`),
/// beside a `fold` of 17 steps. The interpreter's outputs.
#[test]
fn short_loops_unrolled_whole() {
    let src = "function pairs(x: f64[5]): f64 {
    const pi = [0, 0, 0, 0, 1, 1, 1, 2, 2, 3];
    const pj = [1, 2, 3, 4, 2, 3, 4, 3, 4, 4];
    return fold(iota(10), 0.0, (acc, k) => acc + Math.sqrt(1.0 + (x[pi[k]] - x[pj[k]]) * (x[pi[k]] - x[pj[k]])));
}
action main(args: string[k]): i32 {
    const x = [1.0, 2.5, -3.0, 4.25, 0.5];
    print(pairs(x));
    print(fold(iota(17), 1, (a, k) => a * 3 % 1000003 + k));
    print(map(x, (v) => v * 2.0 + 1.0));
    return 0;
}
";
    let bin = compile(src, "short_loops");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains("!{!\"llvm.loop.unroll.full\"}"), "no loop unrolled whole");
    let want = interp_ok(src, &[]);
    let r = run_bin(&bin, &[]);
    assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{}", r.stderr);
}

/// D208: the allocations are declared `noalias` (a new block shares no
/// byte with another), so that LLVM keeps the arrays of a loop that does
/// not allocate in registers; the interpreter's outputs.
#[test]
fn allocations_are_new_memory() {
    let src = "type S = { a: f64[4], b: f64[4] };
function run(s: S, n: i64): S {
    if (n == 0) return s;
    return run({ a: s.a + s.b * 0.5, b: s.b * 0.75 + 0.125 }, n - 1);
}
action main(args: string[k]): i32 {
    const r = run({ a: [1.0, 2.0, 3.0, 4.0], b: [0.5, 0.25, 0.125, 1.0] }, 1000);
    print(r.a);
    print(r.b);
    return 0;
}
";
    let bin = compile(src, "noalias_allocs");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains("declare noalias ptr @isc_alloc(i64)"), "isc_alloc is not declared noalias");
    let want = interp_ok(src, &[]);
    let r = run_bin(&bin, &[]);
    assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{}", r.stderr);
}

/// D228: the length of an array known before running (the bytes of a
/// constant string, a literal array, `iota` and `fill` of a constant length,
/// a `map` of one) is a constant in the IR: `i % alu.length` a remainder by
/// a constant. The interpreter's results; no `len` of them left in the IR.
#[test]
fn lengths_known_before_running() {
    // (`n` read by `parseInt`: `parseI64`, `parseF64` and `Number` (since
    // D626) are functions of the prelude, inlined, and read the
    // length of their text)
    let src = "const ALU = \"GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGG\";
action main(args: string[k]): i32 {
    const n = i64(parseInt(args[0]));
    const alu = bytes(ALU);
    const lit = [3, 1, 4, 1, 5];
    const ids = iota(7);
    const twice = map(fill(5, 2), (x) => x * 2);
    printBytes(map(iota(n), (i) => alu[i % alu.length]));
    print(\"\");
    print(sum(map(iota(n), (i) => lit[i % lit.length] + ids[i % ids.length] + twice[i % twice.length])));
    print([alu.length, lit.length, ids.length, twice.length] as const);
    return 0;
}
";
    let bin = compile(src, "constant_lengths");
    for n in ["0", "1", "71", "100000"] {
        let want = interp_ok(src, &[n]);
        for t in [1, 4] {
            let r = run_bin_threads(&bin, &[n], Some(t));
            assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "n {} {} threads: {}", n, t, r.stderr);
        }
    }
    let p = iscc::frontend("constant_lengths.isc", src).unwrap();
    let ir = isc_ir::print::program(&p);
    assert!(!ir.lines().any(|l| l.trim() == "len"), "{}", ir);
}

/// D230: a function of an element of a small table, costly and unable to
/// panic whatever the element, computed once per element of the table when
/// the `map` has at least twice as many elements: each element of the `map`
/// reads the new table. The interpreter's results (the floats printed
/// whole: the same bits), below and above that size, 1 and 4 threads; not
/// done for a mere read; an index of the table past its end still panics.
#[test]
fn functions_of_table_elements_computed_once() {
    let src = "const P = [0.27, 0.12, 0.12, 0.27, 0.22];
const CODES = \"acgtN\";
action main(args: string[k]): i32 {
    const n = parseI64(args[0]);
    const shift = parseI64(args[1]);
    const values = map(iota(1000), (i) => (i * 7919) % 1000);
    const cp = map(iota(5), (i) => fold(iota(i + 1), 0.0, (c, j) => c + P[j]));
    const codes = bytes(CODES);
    printBytes(map(iota(n), (t) => {
        const r = f64(values[(t + shift) % 1000]) / 1000.0;
        return codes[Math.min(count(cp, (c) => c <= r), 4)];
    }));
    print(\"\");
    print(sum(map(iota(n), (t) => Math.sqrt(f64(values[t % 1000])) / 3.0)));
    print(sum(map(iota(n), (t) => values[(t * 3) % 1000] + 1)));
    print(sum(map(iota(n), (t) => f64(codes[values[t % 1000] % 7]) / 2.0)));
    return 0;
}
";
    let bin = compile(src, "table_functions");
    for args in [["0", "0"], ["10", "3"], ["1999", "0"], ["2000", "7"], ["50000", "11"], ["3000", "-2001"]] {
        let want = interp(src, &args);
        for t in [1, 4] {
            let r = run_bin_threads(&bin, &args, Some(t));
            match &want {
                Outcome::Exit(code, out) => assert_eq!((r.code, r.stdout.as_str()), (*code, out.as_str()), "{:?} {} threads: {}", args, t, r.stderr),
                Outcome::Panic(m, _) => {
                    assert_eq!(r.code, 101, "{:?}: {}", args, r.stderr);
                    // several elements fail: on several threads which one is
                    // reported is not specified (SPEC section 5), its site is
                    let site = if t == 1 { m.as_str() } else { m.split(": the index is").next().unwrap() };
                    assert!(r.stderr.contains(site), "{:?} {} threads: {} / {}", args, t, r.stderr, m);
                }
            }
        }
    }
    let p = iscc::frontend("table_functions.isc", src).unwrap();
    let ir = isc_ir::print::program(&p);
    // tables: the code of the bytes, the root, the half of an element of
    // `codes` (read at a remainder of 7, past its 5 bytes: the new table of
    // 5 panics where `codes` did); not the read alone (`+ 1`)
    assert_eq!(ir.lines().filter(|l| l.contains(" table%") && l.trim_start().starts_with("let")).count(), 3, "{}", ir);
}

/// D710: the IR of a program is the same at each compilation. The
/// variables of a function of the elements of a table (D230) were made
/// again in the order of a hash set, its order not the same at each run (a
/// program of isocron-ui compiled twice: other numbers of variables, so
/// other texts of LLVM IR, and the cache of objects missed). Each new hash
/// set has a seed of its own: five compilations in this process.
#[test]
fn the_ir_is_the_same_at_each_compilation() {
    let src = "const P = [0.27, 0.12, 0.12, 0.27, 0.22];
const CODES = \"acgtN\";
action main(args: string[k]): i32 {
    const n = parseI64(args[0]);
    const shift = parseI64(args[1]);
    const values = map(iota(1000), (i) => (i * 7919) % 1000);
    const cp = map(iota(5), (i) => fold(iota(i + 1), 0.0, (c, j) => c + P[j]));
    const codes = bytes(CODES);
    printBytes(map(iota(n), (t) => {
        const r = f64(values[(t + shift) % 1000]) / 1000.0;
        return codes[Math.min(count(cp, (c) => c <= r), 4)];
    }));
    return 0;
}
";
    let first = isc_ir::print::program(&iscc::frontend("same_ir.isc", src).unwrap());
    assert!(first.contains(" table%"), "no table: {}", first);
    for _ in 0..4 {
        assert_eq!(isc_ir::print::program(&iscc::frontend("same_ir.isc", src).unwrap()), first);
    }
}

/// A lambda that reads a function of its context which reads values of its
/// own (D563), given to a recursive function: those values parameters of
/// its specialization too, through several functions (`h` reads `g`, which
/// reads `k`), in a `map`. The interpreter and the code compiled on 1 and 4
/// threads: the same output; every block freed once (the checked
/// allocator).
#[test]
fn functions_read_that_read_values_of_their_own() {
    let src = include_str!("data/functions_read_capturing.isc");
    let want = interp_ok(src, &["a", "b"]);
    let bin = compile(src, "functions_read_capturing");
    for t in [1, 4] {
        let r = run_bin_threads(&bin, &["a", "b"], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{} threads: {}", t, r.stderr);
    }
    checked_clean(src, "functions_read_capturing", &["a", "b"]);
}

/// D581: a function of an element of a table computed once per element
/// (D230) only when it cannot panic whatever the element: an operation of
/// strings that panics for some values (`readWord` out of its bytes,
/// `repeat` of a negative count, `toFixed` of 500 digits) at an element the
/// `map` never reads is not computed. The program reads elements 0 and 2
/// only: no panic, interpreted and compiled, 1 and 4 threads.
#[test]
fn table_elements_never_read_never_computed() {
    let src = "action main(args: string[k]): i32 {
    const b = bytes(\"0123456789abcdef\");
    const t = [0, 100, 4];
    const idx = [0, 2, 0, 2, 0, 2, 0, 2];
    print(map(idx, (i) => Math.sqrt(f64(readWord(b, t[i], 4)))));
    const c = [1, -1, 2];
    print(map(idx, (i) => Math.sqrt(f64(len(\"ab\".repeat(c[i]))))));
    const u = [1.5, 2.25, 4.0];
    const d = [2, 500, 1];
    print(map(idx, (i) => len(Math.sqrt(u[i]).toFixed(d[i]))));
    return 0;
}
";
    let w = |a: &str, b: &str| format!("[{}]", [a, b, a, b, a, b, a, b].join(", "));
    let want = format!(
        "{}\n{}\n{}\n",
        w(&(858927408f64).sqrt().to_string(), &(926299444f64).sqrt().to_string()),
        w("1.4142135623730951", "2"),
        w("4", "3")
    );
    match interp(src, &[]) {
        Outcome::Exit(code, out) => assert_eq!((code, out.as_str()), (0, want.as_str()), "interpreted"),
        Outcome::Panic(m, _) => panic!("interpreted: {}", m),
    }
    let bin = compile(src, "table_never_read");
    for t in [1, 4] {
        let r = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{} threads: {}", t, r.stderr);
    }
}

/// D584: `@cold`, a function rarely called: compiled once and called, never
/// inlined (D336 counts it out of its callers), its calls unlikely. The
/// same results interpreted and compiled, 1 and 4 threads; the report names
/// its calls; one that takes a function is refused at compilation.
#[test]
fn cold_functions_called_not_inlined() {
    let src = "@cold
function describe(x: i64): string {
    return `odd value ${x} of ${x * 3}`;
}

function step(x: i64): i64 {
    return x % 1000 == 999 ? len(describe(x)) : x % 7;
}

action main(args: string[k]): i32 {
    const n = parseI64(args[0]);
    print(sum(map(iota(n), step)));
    print(describe(n));
    return 0;
}
";
    let bin = compile(src, "cold_functions");
    for args in [["10"], ["5000"]] {
        let want = interp_ok(src, &args);
        let n: i64 = args[0].parse().unwrap();
        let sum: i64 = (0..n).map(|x| if x % 1000 == 999 { format!("odd value {} of {}", x, x * 3).len() as i64 } else { x % 7 }).sum();
        assert_eq!(want, format!("{}\nodd value {} of {}\n", sum, n, n * 3));
        for t in [1, 4] {
            let r = run_bin_threads(&bin, &args, Some(t));
            assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{:?} {} threads: {}", args, t, r.stderr);
        }
    }
    let p = iscc::frontend("cold.isc", src).unwrap();
    let calls = isc_ir::report::entries(&p).into_iter().filter(|e| e.kind == "stack" && e.what.contains("describe")).count();
    assert!(calls >= 2, "the calls of `describe` in the report: {}", calls);
    // (one that returns a function: refused, each call would specialize it;
    // one that takes a function: compiled once for each function given, D648)
    let bad = "@cold
function maker(k: i64): (i64) => i64 {
    return (v) => v + k;
}

action main(args: string[k]): i32 {
    print(maker(1)(2));
    return 0;
}
";
    let e = iscc::frontend("cold_bad.isc", bad).err().expect("refused");
    assert!(e.to_string().contains("`@cold` function `maker` returns a function"), "{}", e);
}

/// `@noInline` (D626): compiled once and called, never inlined, its
/// calls not taken as unlikely (`noinline` without `cold`). The same
/// results interpreted and compiled. One that takes a function is compiled
/// once for each function given (D648: a function of the program by its
/// identity, given at three places, and a lambda: two functions compiled,
/// where each call made a copy before, the library of graphical interfaces
/// copying its model's `update` into each step of its loop); one that
/// returns a function is refused at compilation.
#[test]
fn no_inline_functions_called_not_inlined() {
    let src = "@noInline
function weight(x: i64): i64 {
    return x % 3 == 0 ? x * 5 : x + 1;
}

action main(args: string[k]): i32 {
    const n = parseI64(args[0]);
    print(sum(map(iota(n), weight)));
    print(weight(n));
    return 0;
}
";
    let bin = compile(src, "no_inline_functions");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    let defined: Vec<&str> = ll.lines().filter(|l| l.starts_with("define internal ") && l.contains("@isc_fn_")).collect();
    assert!(defined.iter().any(|l| l.contains(" noinline") && !l.contains(" cold")), "{:?}", defined);
    for args in [["10"], ["5000"]] {
        let want = interp_ok(src, &args);
        let n: i64 = args[0].parse().unwrap();
        let weight = |x: i64| if x % 3 == 0 { x * 5 } else { x + 1 };
        assert_eq!(want, format!("{}\n{}\n", (0..n).map(weight).sum::<i64>(), weight(n)));
        let r = run_bin(&bin, &args);
        assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{:?}: {}", args, r.stderr);
    }
    let given = "@noInline
function apply(f: (i64) => i64, x: i64): i64 {
    return f(x) * 2 + x % 7;
}

function inc(v: i64): i64 {
    return v + 1;
}

action main(args: string[k]): i32 {
    const n = parseI64(args[0]);
    print([apply(inc, n), apply(inc, n + 1), apply(inc, n * 3), apply((v) => v * n, 5)] as const);
    return 0;
}
";
    let bin = compile(given, "no_inline_given");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    let apply = ll.lines().filter(|l| l.starts_with("define internal ") && l.contains("@isc_fn_") && l.contains(" noinline") && !l.contains(" cold")).count();
    assert_eq!(apply, 2, "the functions compiled for `apply`");
    for a in ["4", "100"] {
        let want = interp_ok(given, &[a]);
        let r = run_bin(&bin, &[a]);
        assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{}: {}", a, r.stderr);
    }
    assert_eq!(interp_ok(given, &["4"]), "(14, 17, 31, 45)\n");
    let bad = "@noInline
function maker(k: i64): (i64) => i64 {
    return (v) => v + k;
}

action main(args: string[k]): i32 {
    print(maker(1)(2));
    return 0;
}
";
    let e = iscc::frontend("no_inline_bad.isc", bad).err().expect("refused");
    assert!(e.to_string().contains("`@noInline` function `maker` returns a function"), "{}", e);
}

/// Large values given to and by recursive functions stay in memory (D679):
/// the result written where the caller keeps it (`%out`), a large borrowed
/// parameter given by its address and read where it is read. A walk of a
/// tree carrying a state of 13 words and giving back a hit that holds a
/// text (its counts and frees); a loop (a tail call to itself) with a large
/// state in its slot; a dispatch by tail calls to other functions, whose
/// addresses are those of its caller (`%out` handed on); a cycle of tail
/// calls between two functions, which keeps its values (a million steps in
/// constant stack). The same results compiled, checked by the allocator, on
/// 4 threads, and interpreted.
#[test]
fn large_values_of_recursive_functions_stay_in_memory() {
    let src = "type State = { a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64, h: u64, i: u64, j: u64, k: u64, l: u64, m: u64 };

type Hit = { t: f64, u: f64, v: f64, w: f64, x: f64, y: f64, z: f64, id: i64, name: string };

type Tree = Leaf(f64, f64, i64) | Node(Tree, Tree, f64, f64);

function seeded(q: u64): State {
    const a = q * 0x9E3779B97F4A7C15u64 + 1u64;
    return { a: a, b: a, c: a, d: a, e: a, f: a, g: a, h: a, i: a, j: a, k: a, l: a, m: 0u64 };
}

function draw(s: State): [f64, State] {
    const x1 = s.a ^ (s.a >> 12u64);
    const x2 = x1 ^ (x1 << 25u64);
    const x3 = x2 ^ (x2 >> 27u64);
    const r = x3 * 0x2545F4914F6CDD1Du64;
    return [f64(r >> 11u64) * (1.0 / 9007199254740992.0), { ...s, a: x3, l: s.l + r, m: s.m + 1u64 }] as const;
}

// the walk: a state in, a state and a hit out
function walk(t: Tree, x: f64, tmax: f64, s: State): [Option<Hit>, State] {
    return match (t) {
        Leaf(lo, hi, id) => leafHit(lo, hi, id, x, tmax, s),
        Node(left, right, lo, hi) => {
            if (x < lo || x > hi) {
                return [None, s] as const;
            }
            const [h1, s1] = walk(left, x, tmax, s);
            const t1 = match (h1) {
                Some(h) => h.t,
                None => tmax,
            };
            const [h2, s2] = walk(right, x, t1, s1);
            return match (h2) {
                Some(h) => [h2, s2] as const,
                None => [h1, s2] as const,
            };
        },
    };
}

// (a tail call from `walk`: its result where `walk` writes its own)
@noInline
function leafHit(lo: f64, hi: f64, id: i64, x: f64, tmax: f64, s: State): [Option<Hit>, State] {
    if (x < lo || x > hi) {
        return [None, s] as const;
    }
    const [r, s1] = draw(s);
    const tt = (x - lo) * (1.0 + r);
    if (tt >= tmax) {
        return [None, s1] as const;
    }
    return [Some({ t: tt, u: r, v: lo, w: hi, x: x, y: 1.0 - r, z: 0.5, id: id, name: `leaf ${id}` }), s1] as const;
}

function built(from: i64, to: i64): Tree {
    if (to - from == 1) {
        return Leaf(f64(from) / 64.0, f64(from) / 64.0 + 0.05, from);
    }
    const mid = (from + to) / 2;
    return Node(built(from, mid), built(mid, to), f64(from) / 64.0, f64(to - 1) / 64.0 + 0.05);
}

// a loop with a large state in its slot
function steps(s: State, n: i64): State {
    if (n == 0) return s;
    const [r, s1] = draw(s);
    return steps(r < 0.5 ? s1 : { ...s1, b: s1.b + 1u64 }, n - 1);
}

// a cycle of tail calls between two functions, with a large state
function even(s: State, n: i64): State {
    if (n == 0) return s;
    return odd({ ...s, c: s.c + u64(n) }, n - 1);
}

function odd(s: State, n: i64): State {
    if (n == 0) return s;
    return even({ ...s, d: s.d ^ u64(n) }, n - 1);
}

function query(t: Tree, q: i64): string {
    const [x, s0] = draw(seeded(u64(q)));
    const [h, s1] = walk(t, x, 1.0e9, s0);
    return match (h) {
        Some(hit) => `${hit.name}:${i64(hit.t * 1.0e6)}:${s1.m}`,
        None => `none:${s1.m}`,
    };
}

action main(args: string[k]): i32 {
    const t = built(0, 64);
    print(join(map(iota(2000), (q) => query(t, q)), \" \").length);
    print(query(t, 7));
    print(query(t, 1234));
    const s = steps(seeded(5u64), 1000);
    print([s.a, s.b, s.m] as const);
    const e = even(seeded(9u64), 1000000);
    print([e.c, e.d] as const);
    return 0;
}
";
    let want = interp_ok(src, &[]);
    let ll = tmp("mem_values.ll");
    let p = iscc::frontend("a.isc", src).unwrap();
    let bin = tmp("mem_values_bin");
    iscc::build(&p, &iscc::BuildOptions { output: bin.clone(), emit_llvm: Some(ll.clone()), ..Default::default() }).unwrap();
    let text = std::fs::read_to_string(&ll).unwrap();
    let header = |name: &str| -> String {
        // (the function defined with that parameter, by its body's place)
        text.lines().filter(|l| l.starts_with("define ") && l.contains(name)).collect::<Vec<_>>().join("\n")
    };
    // `walk`, `leafHit` and `steps` write their results at `%out` and their
    // states over the ones they are given (D680); `even` and `odd`, a cycle,
    // keep their values
    let outs = header("%out");
    assert!(outs.matches("define ").count() >= 3, "{}", text);
    assert!(outs.contains("ptr noalias nocapture %a"), "{}", outs);
    assert!(text.contains("tail call tailcc void @isc_fn_"), "the tail call of `walk` handing `%out` on: {}", outs);
    for _ in 0..3 {
        assert_eq!(run_bin_threads(&bin, &[], Some(4)).stdout, want);
    }
    checked_clean(src, "mem_values", &[]);
}

/// D689: a function writing its large result at its place (`%out`, D680)
/// whose body is an `if`: one branch moves the texts of a part of the state
/// into a new array (`concat` at its last read: the part then bound to its
/// empty block, D647), the other keeps that part in its result. That
/// binding was not undone before the other branch, which read the part
/// from a block it never reached: invalid IR, the program refused (found by
/// the editor of isocron-ui, `readIn`). The same output as interpreted,
/// checked by the allocator.
#[test]
fn a_branch_moving_a_part_leaves_the_other_alone() {
    let src = "type Big = { n: i64, log: string[], name: string, a: f64, b: f64, c: f64, d: f64, e: f64 };

function step(m: Big, s: string, ok: boolean, k: i64): Big {
    if (!ok) {
        const log = concat(m.log, [s]);
        return { ...m, log: log.length > 3 ? map(iota(3), (i) => log[log.length - 3 + i]) : log };
    }
    if (k > 0) {
        return step({ ...m, n: m.n + 1 }, `${s}+`, k % 3 != 0, k - 1);
    }
    return { ...m, n: m.n + 100, name: s };
}

action main(args: string[k]): i32 {
    const log: string[] = [\"a\", \"b\"];
    const m0: Big = { n: 0, log: log, name: \"\", a: 1.0, b: 2.0, c: 3.0, d: 4.0, e: 5.0 };
    const m = step(step(m0, \"x\", true, 7), \"y\", false, 0);
    print(m.log);
    print(`${m.n} ${m.name}`);
    const k = step(m0, \"z\", true, 2);
    print(k.log);
    print(`${k.n} ${k.name}`);
    return 0;
}
";
    let want = interp_ok(src, &[]);
    assert_eq!(want, "[b, x++, y]\n2 \n[a, b]\n102 z++\n");
    let bin = compile(src, "branch_moving_part");
    let run = run_bin(&bin, &[]);
    assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "{}", run.stderr);
    checked_clean(src, "branch_moving_part", &[]);
}

/// A state written over the one given (D680): a recursive function whose
/// result holds a value of the type of a parameter given by its address
/// (holding no counted memory) writes that part over the parameter; its
/// caller gives the memory of a variable read there for the last time (the
/// state handed down a recursion, no copy), or a copy. A result is written
/// at its place (`%out`, the state given): a part already there is left, a
/// call writes there. Found by rtiow: a call in tail position that borrows a
/// value freed after it (no tail call: `color` calling `shade` with the hit
/// it found), its result, its state written over another place, copied part
/// by part to the place of the caller, the state read from the block of the
/// result where the callee never wrote it (the images differed). The same
/// results compiled on 4 threads, checked by the allocator and interpreted;
/// the state given by its own address.
#[test]
fn states_written_over_the_ones_given() {
    let src = "type State = { a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64, h: u64, i: u64, j: u64, k: u64, l: u64, m: u64 };

type Named = { t: f64, u: f64, v: f64, w: f64, x: f64, y: f64, z: f64, name: string };

function seeded(q: u64): State {
    return { a: q, b: q + 1u64, c: q + 2u64, d: q, e: q, f: q, g: q, h: q, i: q, j: q, k: q, l: q, m: 0u64 };
}

// a hit holding a text, and the state after it
function probe(n: i64, x: f64, s: State): [Option<Named>, State] {
    if (n == 0) {
        return s.a % 3u64 == 0u64 ? [None, { ...s, c: s.c + 1u64 }] as const : [Some({ t: x, u: 1.0, v: 2.0, w: 3.0, x: 4.0, y: 5.0, z: 6.0, name: `n${s.a % 10u64}` }), { ...s, a: s.a * 5u64 + 3u64 }] as const;
    }
    return probe(n - 1, x * 0.5, { ...s, a: s.a + 1u64 });
}

// the color of a point: the hit found, then a call that borrows it (its
// text freed after the call: no tail call), in the place of this result
function color(n: i64, x: f64, s: State): [f64, State] {
    const [h, s1] = probe(n, x, s);
    return match (h) {
        None => [0.0, s1] as const,
        Some(rec) => shade(n, x, rec, s1),
    };
}

function shade(n: i64, x: f64, rec: Named, s: State): [f64, State] {
    if (n == 0) {
        return [rec.t + f64(rec.name.length), { ...s, m: s.m + 1u64 }] as const;
    }
    const [c, s1] = color(n - 1, x * 0.75 + rec.u, { ...s, b: s.b + 1u64 });
    return [c * 0.5 + rec.t, { ...s1, l: s1.l ^ s1.a }] as const;
}


// a state handed down a recursion: read for the last time at each call,
// written over by the callee, no copy
function count(n: i64, s: State): [i64, State] {
    if (n == 0) {
        return [i64(s.a % 7u64), { ...s, a: s.a * 3u64 + 1u64, m: s.m + 1u64 }] as const;
    }
    const [a, s1] = count(n - 1, s);
    const [b, s2] = count(n - 1, s1);
    return [a + b, s2] as const;
}

action main(args: string[k]): i32 {
    print(map(iota(8), (q) => {
        const [c, s] = color(4, 1.0 + f64(q), seeded(u64(q) * 7u64));
        return [i64(c * 1000.0), i64(s.m), i64(s.l % 1000u64), i64(s.b % 1000u64)] as const;
    }));
    const [total, st] = count(12, seeded(3u64));
    print([total, i64(st.m), i64(st.a % 100000u64)] as const);
    return 0;
}
";
    let want = interp_ok(src, &[]);
    let ll = tmp("over_given.ll");
    let p = iscc::frontend("a.isc", src).unwrap();
    let bin = tmp("over_given_bin");
    iscc::build(&p, &iscc::BuildOptions { output: bin.clone(), emit_llvm: Some(ll.clone()), ..Default::default() }).unwrap();
    let text = std::fs::read_to_string(&ll).unwrap();
    // (a call of `count` from itself giving its own parameter, `%a1`)
    assert!(text.lines().any(|l| l.contains("call tailcc void @isc_fn_") && l.trim_end().ends_with("ptr %a1)")), "{}", text);
    for _ in 0..3 {
        assert_eq!(run_bin_threads(&bin, &[], Some(4)).stdout, want);
    }
    checked_clean(src, "over_given", &[]);
}

#[test]
fn states_of_loops_stay_where_given() {
    let src = r#"type State = { a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64, h: u64, i: u64, j: u64, k: u64, l: u64, m: u64 };

type Tree = Leaf(i64) | Wrap(Tree) | Pair(Tree, Tree) | Scaled(Tree, f64);

function seeded(q: u64): State {
    return { a: q, b: q + 1u64, c: q + 2u64, d: q, e: q, f: q, g: q, h: q, i: q, j: q, k: q, l: q, m: 0u64 };
}

// a tree walked with a state: a node wrapping another passes the state on
// in a tail call (a loop), its other kinds return or recurse
function walk(t: Tree, x: f64, s: State): [i64, State] {
    return match (t) {
        Leaf(v) => [v + i64(s.a % 5u64), { ...s, a: s.a * 3u64 + 1u64, m: s.m + 1u64 }] as const,
        Wrap(inner) => walk(inner, x, s),
        Scaled(inner, k) => {
            // (computed from the parameters only: never before the match)
            const w = Math.sin(x * k) * Math.cos(x + k);
            return w > 0.0 ? walk(inner, x, s) : [i64(w * 1000.0), s] as const;
        },
        Pair(l, r) => {
            const [a, s1] = walk(l, x, s);
            const [b, s2] = walk(r, x, s1);
            return [a + b, s2] as const;
        },
    };
}

function built(d: i64): Tree {
    if (d == 0) {
        return Leaf(d + 7);
    }
    return d % 3 == 0 ? Wrap(built(d - 1)) : (d % 3 == 1 ? Pair(built(d - 1), Scaled(built(d - 1), f64(d) * 0.3)) : Pair(Wrap(built(d - 1)), Leaf(d)));
}

action main(args: string[k]): i32 {
    const t = built(10);
    print(map(iota(6), (q) => {
        const [v, s] = walk(t, 0.25 + f64(q), seeded(u64(q) * 11u64));
        return [v, i64(s.m), i64(s.a % 1000u64)] as const;
    }));
    return 0;
}
"#;
    let want = interp_ok(src, &[]);
    let ll = tmp("loop_given.ll");
    let p = iscc::frontend("a.isc", src).unwrap();
    let bin = tmp("loop_given_bin");
    iscc::build(&p, &iscc::BuildOptions { output: bin.clone(), emit_llvm: Some(ll.clone()), ..Default::default() }).unwrap();
    let text = std::fs::read_to_string(&ll).unwrap();
    // (the state of the loop of `walk` at the address its caller gave, D681:
    // never read whole into a slot of the loop)
    let state = "{ i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64 }";
    assert!(!text.lines().any(|l| l.contains(&format!("load {}, ptr %a", state))), "{}", text);
    // (and nothing of its arms moved before the loop: `llvm.licm.disable` on
    // its jump back)
    let marked = text.lines().filter(|l| l.trim_start().starts_with("br label %") && l.contains("!llvm.loop !")).any(|jump| {
        let id = jump.rsplit('!').next().unwrap().trim();
        let Some(def) = text.lines().find(|l| l.starts_with(&format!("!{} = distinct", id))) else { return false };
        let kind = def.rsplit('!').next().unwrap().trim_end_matches('}').trim();
        text.lines().any(|l| l.starts_with(&format!("!{} = !{{!\"llvm.licm.disable\"}}", kind)))
    });
    assert!(marked, "{}", text);
    for _ in 0..3 {
        assert_eq!(run_bin_threads(&bin, &[], Some(4)).stdout, want);
    }
    checked_clean(src, "loop_given", &[]);
}

/// D764: a lambda that returns a function, as a `function` does (D152):
/// `const add = (a) => (b) => a + b;` then `add(1)`, `add(i)(100)`; a
/// lambda given a function that returns one; a lambda that returns one of
/// two. The lambda is developed where it is called, its arguments
/// computed once. Before: `a function computed by an expression is not
/// supported in the POC`, where the same written as a `function` was
/// compiled (a program of the author's worked around it).
#[test]
fn functions_returned_by_lambdas() {
    let src = "action main(args: string[k]): i32 {
    const add = (a: i64) => (b: i64) => a + b;
    const inc = add(1);
    print(map(iota(4), (i) => inc(i)));
    print(map(iota(4), (i) => add(i)(100)));
    const twice = (f: (i64) => i64) => (x: i64) => f(f(x));
    const g = twice((x) => x * 3);
    print(map(iota(4), (i) => g(i)));
    const pick = (c: boolean) => c ? ((x: i64) => x + 1) : ((x: i64) => x - 1);
    print(map(iota(4), (i) => pick(i % 2 == 0)(i)));
    return 0;
}
";
    agree(src, "fn_returned_by_lambdas", &[], "[1, 2, 3, 4]\n[100, 101, 102, 103]\n[0, 9, 18, 27]\n[1, 0, 3, 2]\n");
}

/// D765: a function compiled for its size holds no more than the limit of
/// D336 while a function it inlines can be called instead. `whole` (called
/// twice: a function of its own) calls 8 functions of 700 nodes once each:
/// each under the limit and copied once, they were all inlined in it (5600
/// nodes for a limit of 4000). A program of the author whose `brain`, of 20
/// nodes, inlined 22795 so was never compiled: LLVM worked on a function
/// of 36000 lines for more than half an hour (`GVN`, then `InstCombine`
/// with lighter passes). Now the largest function inlined in it is called
/// instead, one a turn, until it fits: no function of the program is
/// longer than what the limit gives, and the results are those of the
/// interpreter.
#[test]
fn functions_compiled_for_their_size_stay_under_the_limit() {
    let mut src = String::new();
    for k in 0..8 {
        let terms: Vec<String> = (0..100).map(|t| format!("(x * {} + {}) % {}", t + 2, k * 7 + t, 1000 + k + t)).collect();
        src += &format!("function part{}(x: i64): i64 {{\n    return {};\n}}\n\n", k, terms.join(" + "));
    }
    let parts: Vec<String> = (0..8).map(|k| format!("part{}(x + {})", k, k)).collect();
    src += &format!("function whole(x: i64): i64 {{\n    return {};\n}}\n\n", parts.join(" + "));
    src += "action main(args: string[k]): i32 {\n    print(whole(parseI64(args[0])));\n    print(whole(parseI64(args[0]) + 1000));\n    return 0;\n}\n";
    let want = interp_ok(&src, &["12345"]);
    let bin = compile(&src, "fn_under_the_limit");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    // (11233 lines for `whole` before, 5641 for the longest function now)
    let (mut longest, mut lines) = (0, 0);
    for l in ll.lines() {
        lines = if l.starts_with("define") { 0 } else { lines + 1 };
        longest = longest.max(lines);
    }
    assert!(longest < 8000, "a function of {} lines: `whole` holds the parts it could call", longest);
    let r = run_bin_threads(&bin, &["12345"], Some(1));
    assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{}", r.stderr);
}

/// D771: the closure given to `bench` is compiled as a function of its own,
/// so it is counted on its own by the limit of D336 and D765, not in the
/// function it is written in. 16 measures written in one `main`, each of a
/// function of 350 nodes: 5600 nodes together, none of the units above the
/// limit; counted together, the largest functions were called instead of
/// inlined, in the loops measured (25 measures of the module `sys` were
/// the 4000 nodes of the limit: one node more and `path.dirname` took 11.7
/// ns instead of 6.9). Every function is found inlined: its numbers are in
/// no function of its own.
#[test]
fn closures_given_to_bench_are_counted_on_their_own() {
    let mut src = String::new();
    for k in 0..16 {
        let terms: Vec<String> = (0..50).map(|t| format!("(x * {} + {}) % {}", t + 2, k * 7 + t, 7000000 + k * 100 + t)).collect();
        src += &format!("function part{}(x: i64): i64 {{\n    return {};\n}}\n\n", k, terms.join(" + "));
    }
    src += "action main(args: string[k]): i32 {\n    const r = parseI64(args[0]);\n";
    for k in 0..16 {
        src += &format!("    const [a{k}, t{k}] = bench(1, () => sum(map(iota(64), (i) => part{k}(i + r))));\n", k = k);
    }
    let sums: Vec<String> = (0..16).map(|k| format!("a{}", k)).collect();
    src += &format!("    print({});\n    return 0;\n}}\n", sums.join(" + "));
    let want = interp_ok(&src, &["12345"]);
    let bin = compile(&src, "fn_bench_units");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    let mut current = String::new();
    for l in ll.lines() {
        if l.starts_with("define") {
            current = l.split('@').nth(1).unwrap_or("").split('(').next().unwrap_or("").to_string();
        }
        let own = l.split(|c: char| !c.is_ascii_digit()).any(|w| w.len() == 7 && w.starts_with("700"));
        assert!(!(own && current.starts_with("isc_fn_")), "a function measured is called, not inlined: its numbers are in `{}`", current);
    }
    let r = run_bin_threads(&bin, &["12345"], Some(1));
    assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "{}", r.stderr);
}
