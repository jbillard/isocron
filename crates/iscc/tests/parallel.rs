//! Block parallelism (stage 2, phase 6): results do not depend on the number
//! of threads (SPEC section 10).

mod common;
use common::*;

const THREADS: [usize; 5] = [1, 2, 3, 4, 8];

/// The mode of the parallel loop called at `line` of the emitted code `ll`,
/// when it is one: the last argument of `isc_parallel_for_site`, or, for a
/// loop that may be proved short (D763: a `select` between its mode and 4
/// more), the mode it has when it is not.
fn site_mode(ll: &str, line: &str) -> Option<String> {
    if !line.contains("call void @isc_parallel_for_site(") {
        return None;
    }
    let last = line.trim_end_matches(')').rsplit("i32 ").next()?.to_string();
    if !last.starts_with('%') {
        return Some(last);
    }
    let def = format!("{} = select i1 ", last);
    ll.lines().find(|l| l.trim_start().starts_with(&def)).and_then(|l| l.rsplit("i32 ").next()).map(|m| m.to_string())
}

#[test]
fn poc_programs_do_not_depend_on_threads() {
    let n = 300_007;
    let a = random_f64s(41, n);
    let b = random_f64s(42, n);
    let pa = write_f64s("p_a.f64", &a);
    let pb = write_f64s("p_b.f64", &b);
    let mut r = Rng(43);
    let bytes: Vec<u8> = (0..n).map(|_| (r.next() % 256) as u8).collect();
    let pu = tmp("p_u.u8");
    std::fs::write(&pu, &bytes).unwrap();
    let pu = pu.to_string_lossy().to_string();
    for (name, src, inputs) in [
        ("sum", SUM, vec![pa.clone()]),
        ("dot", DOT, vec![pa.clone(), pb.clone()]),
        ("std_dev", STD, vec![pa.clone()]),
        ("histogram", HIST, vec![pu.clone()]),
    ] {
        let bin = compile(src, &format!("p_{}", name));
        let reference = tmp(&format!("p_{}_interp.f64", name)).to_string_lossy().to_string();
        let mut args: Vec<&str> = inputs.iter().map(|s| s.as_str()).collect();
        args.push(&reference);
        args.push("1");
        interp_ok(src, &args);
        let want = std::fs::read(&reference).unwrap();
        for t in THREADS {
            let out = tmp(&format!("p_{}_{}.f64", name, t)).to_string_lossy().to_string();
            let mut args: Vec<&str> = inputs.iter().map(|s| s.as_str()).collect();
            args.push(&out);
            args.push("2");
            let run = run_bin_threads(&bin, &args, Some(t));
            assert_eq!(run.code, 0, "{} with {} threads: {}", name, t, run.stderr);
            assert_eq!(std::fs::read(&out).unwrap(), want, "{} with {} threads", name, t);
        }
    }
}

#[test]
fn maps_and_multi_level_reductions_do_not_depend_on_threads() {
    // three levels of blocks, a materialized map and its reduction
    let n: i64 = 4097 * 4096 + 5;
    let src = format!(
        "function f(): i64 {{\n    return reduce(iota({n}), (a, b) => a * 3 - b, 1);\n}}\n\
         function g(): f64 {{\n    return sum(map(iota({n}), (i) => 1.0 / f64(i + 1)));\n}}\n\
         action main(args: string[k]): i32 {{\n    \
         const m = map(iota(100003), (i) => f64(i) * 0.5 - 7.0);\n    \
         writeF64(args[0], m);\n    \
         print(f());\n    \
         print(g());\n    \
         print(reduce(m, (a, b) => a - b, 0.25));\n    \
         return 0;\n}}\n"
    );
    let bin = compile(&src, "p_levels");
    let mut outs = Vec::new();
    for t in THREADS {
        let f = tmp(&format!("p_levels_{}.f64", t)).to_string_lossy().to_string();
        let run = run_bin_threads(&bin, &[&f], Some(t));
        assert_eq!(run.code, 0, "{}", run.stderr);
        outs.push((run.stdout, std::fs::read(&f).unwrap()));
    }
    for (i, o) in outs.iter().enumerate() {
        assert_eq!(o, &outs[0], "{} threads differ from 1 thread", THREADS[i]);
    }
    let xs: Vec<i64> = (0..n).collect();
    let want_i = fixed_reduce(&xs, 1i64, &|a: i64, b: i64| a.wrapping_mul(3).wrapping_sub(b));
    assert!(outs[0].0.starts_with(&format!("{}\n", want_i)), "{}", outs[0].0);
}

/// Rule P (privatized accumulation, DECISIONS D50): same results, same panic.
#[test]
fn privatized_folds_match_the_interpreter() {
    let mut r = Rng(77);
    let bytes: Vec<u8> = (0..50_001).map(|_| (r.next() % 256) as u8).collect();
    let pu = tmp("p_rule_p.u8");
    std::fs::write(&pu, &bytes).unwrap();
    let pu = pu.to_string_lossy().to_string();
    let cases = [
        // non-zero initial value, variable and wrapping increments (u8)
        "function f(x: u8[n]): u8[4] {\n    return fold(x, [5u8, 250u8, 0u8, 7u8], (c, v) => c.with(v % 4u8, c[v % 4u8] + v));\n}\n",
        // the increment first, a converted index, i64 counters
        "function f(x: u8[n]): i64[16] {\n    return fold(x, zeros(), (c, v) => c.with(i64(v) / 16, 3 - i64(v) + c[i64(v) / 16]));\n}\n",
        // an index out of bounds: the panic is the same (200 counters: a u8
        // index may exceed them, so every index is checked)
        "function f(x: u8[n]): u32[200] {\n    return fold(x, zeros(), (c, v) => c.with(v, c[v] + 1u32));\n}\n",
        // 256 counters: a u8 index cannot exceed them, the loop has no check
        "function f(x: u8[n]): u32[256] {\n    return fold(x, zeros(), (c, v) => c.with(v, c[v] + 2u32));\n}\n",
    ];
    for (i, f) in cases.iter().enumerate() {
        let src = format!("{}\naction main(args: string[k]): i32 {{\n    print(f(readBytes(args[0])));\n    return 0;\n}}\n", f);
        let bin = compile(&src, &format!("p_rule_p{}", i));
        let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
        assert!(ll.contains("@isc_thread_count"), "case {}: rule P not applied", i);
        let want = interp(&src, &[&pu]);
        for t in [1, 4] {
            let run = run_bin_threads(&bin, &[&pu], Some(t));
            match &want {
                Outcome::Exit(code, out) => assert_eq!((run.code, &run.stdout), (*code, out), "case {} T={}", i, t),
                Outcome::Panic(m, _) => {
                    assert_eq!(run.code, 101, "case {} T={}", i, t);
                    assert_eq!(run.stderr.trim_end(), m, "case {} T={}", i, t);
                }
            }
        }
    }
}

#[test]
fn filters_and_divisions_of_the_index_do_not_depend_on_threads() {
    // filters of more than one block (by blocks in parallel, D178):
    // integers, the bytes of a slice, tuples (columns), strings (owned); a
    // map whose index is divided by constants (the quotients and remainders
    // carried by the loop, D180)
    let src = r#"function strs(n: i64): string[k] {
    return filter(map(iota(n), (i) => String(i)), (s) => s.length == 2 || s.length == 5);
}
function firsts(t: [i64, f64][k]): i64[k] {
    return map(t, (p) => {
        const [i, x] = p;
        return i;
    });
}
function seconds(t: [i64, f64][k]): f64[k] {
    return map(t, (p) => {
        const [i, x] = p;
        return x;
    });
}
action main(args: string[k]): i32 {
    const n = 3 * 4096 + 17;
    const a = filter(iota(5 * n), (i) => i % 7 == 3 || i == 5 * n - 1);
    print([a.length, sum(a), a[0], a[a.length - 1]] as const);
    const b = map(iota(4 * n), (i) => u8(i * 37 % 251));
    const c = b.slice(5, 4 * n - 3).filter((x) => x != 10u8 && x < 200u8);
    print([c.length, i64(sum(map(c, (x) => u64(x))))] as const);
    const t = filter(map(iota(n), (i) => [i, f64(i) * 0.5] as const), (p) => {
        const [i, x] = p;
        return i % 3 == 1;
    });
    print([t.length, sum(firsts(t)), sum(seconds(t))] as const);
    const s = strs(n);
    print([s.length, sum(map(s, (x) => x.length))] as const);
    print(s[s.length - 1]);
    const d = map(iota(5 * n), (q) => q % 61 == 60 ? i64(b[q % 4096]) : q / 61 * 1000 + q % 61 + q % 7 * 100000 + q / 4096);
    print(sum(d));
    print([d[4095], d[4096], d[5 * n - 1]] as const);
    print(filter(iota(10), (i) => i % 2 == 0));
    return 0;
}
"#;
    let want = "(8790, 270419953, 3, 61524)\n(39016, 3899678)\n(4102, 25237555, 12618777.5)\n(2395, 11705)\n12304\n48645906552\n(67008, 167010, 1108051)\n[0, 2, 4, 6, 8]\n";
    assert_eq!(interp_ok(src, &[]), want);
    let bin = compile(src, "p_filters");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains("srem i64 %t") && ll.contains(", 61\n"), "the remainder by 61 is not carried by the loop");
    for t in THREADS {
        let run = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((run.code, run.stdout.as_str()), (0, want), "{} threads: {}", t, run.stderr);
    }
}

const NESTED_SRC: &str = r#"type Tree = Leaf | Node(Tree, Tree);
function bottomUp(depth: i64): Tree {
    if (depth == 0) return Leaf;
    return Node(bottomUp(depth - 1), bottomUp(depth - 1));
}
function check(t: Tree): i64 {
    return match (t) {
        Leaf => 1,
        Node(l, r) => 1 + check(l) + check(r),
    };
}
function steps(x: i64, k: i64): i64 {
    if (x <= 1) return k;
    return steps(x % 2 == 0 ? x / 2 : 3 * x + 1, k + 1);
}
action main(args: string[k]): i32 {
    print(parallel map(iota(9), (d) => sum(map(iota(1 << (12 - d)), (i) => check(bottomUp(d))))));
    print(parallel sum(map(iota(5), (a) => sum(map(iota(40), (b) => sum(map(iota(30), (c) => steps(a * 1200 + b * 30 + c + 1, 0))))))));
    print(parallel map(iota(4), (a) => reduce(map(iota(5000), (i) => steps(a * 5000 + i + 1, 0)), (x, y) => Math.max(x, y), 0)));
    print(parallel map(iota(3), (a) => reduce(map(iota(3000), (i) => steps(a * 3000 + i + 1, 0)), (x, y) => Math.min(x, y), 1000000)));
    print(parallel map(iota(3), (n) => sum(map(iota(n), (i) => steps(i + 7, 0)))));
    print(parallel map(iota(3), (a) => reduce(map(iota(5000), (i) => steps(i + a + 1, 0)), (x, y) => x + y, 5)));
    return 0;
}
"#;

#[test]
fn loops_in_tasks_are_shared_and_do_not_depend_on_threads() {
    // D201: an exact reduce (D183) of a map whose elements are loops is
    // shared by chunks, in a task too, where the threads that have finished
    // their share take them: three levels, `min` and `max`, ranges of 0, 1
    // and 2 elements; a reduce whose z is not neutral keeps the fixed form.
    // The results of the interpreter for any number of threads.
    let want = interp_ok(NESTED_SRC, &[]);
    let bin = compile(NESTED_SRC, "p_nested");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    let mut in_task = false;
    let mut nested = 0;
    for line in ll.lines() {
        if line.starts_with("define") {
            in_task = line.contains("@isc_task_");
        }
        // a loop of chunks taken in turn: mode 1 of its site (D357)
        if in_task && site_mode(&ll, line).as_deref() == Some("1") {
            nested += 1;
        }
    }
    assert!(nested >= 2, "no loop shared from inside a task");
    for t in THREADS {
        let run = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "{} threads: {}", t, run.stderr);
    }
}

/// The arrays of a `map` and of a `filter` of more than two huge pages, and
/// the chunks of a printed `map` (D254): each thread fills a contiguous
/// range of their blocks (`isc_parallel_for_fill`); new arrays (the first
/// round) and arrays from the cache of the allocator (the second); the
/// same elements and output for any number of threads.
/// The program of `arrays_filled_by_ranges_do_not_depend_on_threads` and
/// its output.
fn new_arrays() -> (&'static str, String) {
    let src: &str = r#"function round(r: i64): i64[3] {
    const n = 1500017 + r;
    const a = parallel map(iota(n), (i) => (i * 7919 + r) % 1000003);
    const b = parallel filter(a, (x) => x % 3 != 0);
    const c = parallel map(iota(6 * n), (i) => u8((i * 37 + r) % 251));
    const d = parallel c.filter((x) => x != 10u8);
    return [parallel sum(b) + b[b.length - 1], i64(parallel sum(map(d, (x) => u64(x)))), b.length * 1000000 + d.length % 1000000];
}
action main(args: string[k]): i32 {
    print(round(0));
    print(round(5));
    const text = parallel map(iota(3000017), (i) => i % 61 == 60 ? 10u8 : u8(65 + (i * 7) % 26));
    printBytes(parallel map(iota(text.length), (i) => text[text.length - 1 - i]));
    return 0;
}
"#;
    let mut want = String::new();
    for r in [0i64, 5] {
        let n = 1500017 + r;
        let b: Vec<i64> = (0..n).map(|i| (i * 7919 + r) % 1000003).filter(|x| x % 3 != 0).collect();
        let d: Vec<u8> = (0..6 * n).map(|i| ((i * 37 + r) % 251) as u8).filter(|&x| x != 10).collect();
        let sb: i64 = b.iter().sum::<i64>() + b[b.len() - 1];
        let sd: i64 = d.iter().map(|&x| x as i64).sum();
        want += &format!("[{}, {}, {}]\n", sb, sd, b.len() as i64 * 1000000 + d.len() as i64 % 1000000);
    }
    let text: Vec<u8> = (0..3000017i64).map(|i| if i % 61 == 60 { 10 } else { 65 + ((i * 7) % 26) as u8 }).collect();
    want += &String::from_utf8(text.iter().rev().copied().collect()).unwrap();
    (src, want)
}

#[test]
fn arrays_filled_by_ranges_do_not_depend_on_threads() {
    let (src, want) = new_arrays();
    let bin = compile(src, "p_new_arrays");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    // a range of blocks for each thread: mode 2 of its site (D357)
    let fills = ll.lines().filter(|l| site_mode(&ll, l).as_deref() == Some("2")).count();
    assert!(fills >= 6, "the arrays are not filled by ranges (mode 2 of isc_parallel_for_site)");
    for t in THREADS {
        let run = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "{} threads: {}", t, run.stderr);
    }
}

/// A `filter` that keeps few elements (D255): the blocks that keep nothing
/// are not read again; the elements kept at the edges of the blocks, in the
/// last block, none at all, and a filter that keeps almost everything; the
/// same results for any number of threads.
#[test]
fn sparse_filters_skip_the_empty_blocks() {
    let src = r#"action main(args: string[k]): i32 {
    const n = 40 * 4096 + 123;
    const marks = map(iota(n), (i) => i == 0 || i == 4095 || i == 4096 || i == 9 * 4096 + 17 || i == 31 * 4096 - 1 || i == n - 1 ? 62u8 : 65u8);
    print(filter(iota(n), (i) => marks[i] == 62u8));
    print(filter(iota(n), (i) => marks[i] == 10u8).length);
    const most = filter(marks, (b) => b != 62u8);
    print([most.length, i64(sum(map(most, (b) => u64(b))))] as const);
    const late = filter(iota(n), (i) => i >= n - 3);
    print(late);
    return 0;
}
"#;
    let n: i64 = 40 * 4096 + 123;
    let want = format!(
        "[0, 4095, 4096, {}, {}, {}]\n0\n({}, {})\n[{}, {}, {}]\n",
        9 * 4096 + 17,
        31 * 4096 - 1,
        n - 1,
        n - 6,
        (n - 6) * 65,
        n - 3,
        n - 2,
        n - 1
    );
    let bin = compile(src, "p_sparse_filters");
    for t in THREADS {
        let run = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "{} threads: {}", t, run.stderr);
    }
}

/// Rule R (D292): an affine recurrence modulo a constant written as a
/// `fold` over `iota` computed in parts from powers of its step. The same
/// integers as the interpreter for every form of the step (the product and
/// the sum in either order, without the sum, without the product, a
/// multiplier above the modulus, the largest modulus allowed), for the
/// paths that keep the loop as written (fewer than 64 steps, a first value
/// outside `0 .. m`, a modulus too large for the powers, a negative
/// multiplier, an update out of bounds and its panic), in a task, and for
/// any number of threads.
#[test]
fn affine_recurrences_match_the_interpreter() {
    let fold = |n: &str, init: &str, step: &str| format!("parallel fold(iota({}), {}, (v, t) => v.with(t + 1, {}))", n, init, step);
    let cases = [
        // the generator of fasta: the parallel parts
        (fold("139967", "fill(139968, 42)", "(v[t] * 3877 + 29573) % 139968"), true),
        (fold("200003", "fill(200010, 7)", "(29573 + 3877 * v[t]) % 139968"), true),
        (fold("50021", "fill(50022, 1)", "(v[t] * 48271) % 2147483647"), true),
        (fold("30011", "fill(30012, 5)", "(v[t] + 999) % 1000003"), true),
        (fold("70001", "fill(70002, 3)", "(v[t] * 1000000000000 + 12345) % 1000003"), true),
        (fold("90001", "fill(90002, 2)", "(v[t] * 3 + 1) % 3037000499"), true),
        // the first value far above m: v[1] in 0 .. m, then the parts
        (fold("40000", "fill(40001, 1000000000000)", "(v[t] * 3 + 1) % 1000003"), true),
        // the loop as written, chosen when the program runs: 63 steps; v[1]
        // negative; the update of v[n] and its panic
        (fold("63", "fill(64, 9)", "(v[t] * 3877 + 29573) % 139968"), true),
        (fold("40000", "fill(40001, -6)", "(v[t] * 3 + 1) % 7"), true),
        (fold("40000", "fill(40000, 5)", "(v[t] * 3 + 1) % 1000003"), true),
        // the loop alone, the rule refused at compilation: m * (m - 1) too
        // large; a negative multiplier
        (fold("40000", "fill(40001, 5)", "(v[t] * 2 + 1) % 4000000000"), false),
        (fold("40000", "fill(40001, 5)", "(v[t] * -3 + 1) % 1000003"), false),
    ];
    for (i, (expr, rule)) in cases.iter().enumerate() {
        let src = format!(
            "function f(): i64[k] {{\n    return {};\n}}\n\naction main(args: string[k]): i32 {{\n    const v = f();\n    print(v);\n    return 0;\n}}\n",
            expr
        );
        let bin = compile(&src, &format!("p_rule_r{}", i));
        let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
        // the parts of rule R: a loop of mode 0 (D357)
        let plain = ll.lines().any(|l| site_mode(&ll, l).as_deref() == Some("0"));
        assert_eq!(plain, *rule, "case {}: rule R applied or not", i);
        let want = interp(&src, &[]);
        for t in THREADS {
            let run = run_bin_threads(&bin, &[], Some(t));
            match &want {
                Outcome::Exit(code, out) => assert_eq!((run.code, &run.stdout), (*code, out), "case {} T={}", i, t),
                Outcome::Panic(m, _) => {
                    assert_eq!(run.code, 101, "case {} T={}", i, t);
                    assert_eq!(run.stderr.trim_end(), m, "case {} T={}", i, t);
                }
            }
        }
    }
    // in the tasks of a `map`: the parts on the thread of each task
    let src = format!(
        "function g(r: i64): i64 {{\n    const v = {};\n    return v[1] + v[5000 + r] * 3 + v[20000 + r];\n}}\n\naction main(args: string[k]): i32 {{\n    print(parallel map(iota(40), (r) => g(r)));\n    return 0;\n}}\n",
        fold("20000 + r", "fill(20001 + r, r)", "(v[t] * 3877 + 29573) % 139968")
    );
    let bin = compile(&src, "p_rule_r_tasks");
    let want = interp_ok(&src, &[]);
    for t in THREADS {
        let run = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "tasks T={}: {}", t, run.stderr);
    }
}

/// D321: the tasks of a parallel fill write at least 16 KiB (16384 bytes,
/// 8192 elements of 2 bytes, B elements of 4 bytes and more), the results
/// of the reductions still by blocks of B: arrays of bytes, `u16` and
/// `f64` around those sizes (one task, two, a partial last one), rows of 61
/// bytes cut by the tasks (lines written by blocks to the output), a sum of
/// floats whose bits fix B; as the interpreter on 1, 3 and 4 threads.
#[test]
fn fills_by_tasks_of_16_kib_do_not_depend_on_threads() {
    let src = "action main(args: string[k]): i32 {
    const n = parseI64(args[0]);
    const bs = map(iota(n), (i) => u8((i * 7 + i / 61) % 251));
    const ws = map(iota(n), (i) => u16((i * 13) % 65521));
    const fs = map(iota(n), (i) => f64(i % 1000) * 0.001 + 1.0 / f64(i + 1));
    print([sum(map(bs, (b) => i64(b))), sum(map(ws, (w) => i64(w))), bs.length]);
    print(sum(fs));
    printBytes(map(iota(n), (q) => q % 61 == 60 || q == n - 1 ? 10u8 : u8(65 + (q / 61 * 60 + q % 61) % 26)));
    return 0;
}
";
    let bin = compile(src, "fills_16k");
    for n in ["16383", "16384", "16385", "32769", "100003", "1048577"] {
        let want = interp_ok(src, &[n]);
        for t in [1, 3, 4] {
            let r = run_bin_threads(&bin, &[n], Some(t));
            assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "n = {}, {} threads: {}", n, t, r.stderr);
        }
    }
}

/// D371: the small blocks of the first 16 classes move between the caches
/// of the threads and the global lists by whole batches (a full list kept
/// in reserve, a reserve given to all the threads in one step): blocks made
/// by the threads of a `map`, freed by `main`, made again by the threads,
/// 40 rounds; nothing wrong in their contents with 1, 2 and 4 threads.
#[test]
fn small_blocks_move_between_threads_by_batches() {
    let src = include_str!("data/heap_batches.isc");
    let bin = compile(src, "heap_batches");
    for t in [1, 2, 4] {
        let r = run_bin_threads(&bin, &["40", "20000"], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, "0\n"), "{} threads: {}", t, r.stderr);
    }
}

/// D372: the TLS block of a compiled program aligned on a page of 4 KiB
/// (the segment `PT_TLS`, its alignment 4096), so that the cache of the
/// allocator of each thread is at the same place of its page in every
/// program, whatever the static data of the runtime.
#[test]
fn thread_caches_at_a_fixed_place_of_their_page() {
    let bin = compile("action main(args: string[k]): i32 {\n    print(sum(map(iota(100000), (i) => `${i}`.length)));\n    return 0;\n}\n", "tls_page");
    let b = std::fs::read(&bin).unwrap();
    let rd = |at: usize, n: usize| -> u64 { b[at..at + n].iter().rev().fold(0u64, |a, &x| (a << 8) | x as u64) };
    assert_eq!(&b[0..4], b"\x7fELF");
    let (phoff, phentsize, phnum) = (rd(0x20, 8) as usize, rd(0x36, 2) as usize, rd(0x38, 2) as usize);
    let tls = (0..phnum).map(|i| phoff + i * phentsize).find(|&ph| rd(ph, 4) == 7).expect("no PT_TLS");
    assert_eq!(rd(tls + 0x30, 8), 4096, "the TLS segment not aligned on a page");
    for t in [1, 4] {
        let r = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, "488890\n"), "{}", r.stderr);
    }
}

/// D460: on one thread a parallel loop runs at once, without the choice of
/// its site (no clock read, nothing written to its words): loops of 0, 1, 2
/// and 1000 elements, nested, with an inner loop chosen by a site, on 1 and
/// 4 threads; the interpreter's output.
#[test]
fn loops_on_one_thread_run_at_once() {
    let src = "function inner(i: i64): i64 {
    return sum(map(iota(i % 7), (j) => (i * j) % 11));
}

action main(args: string[k]): i32 {
    print(map([0, 1, 2, 1000], (n) => sum(map(iota(n), (i) => inner(i) + sum(map(iota(i % 3), (j) => j * i))))));
    return 0;
}
";
    let Outcome::Exit(0, want) = interp(src, &[]) else { panic!("the interpreter failed") };
    let bin = compile(src, "one_thread_loops");
    for t in [1, 4] {
        for _ in 0..3 {
            let r = run_bin_threads(&bin, &[], Some(t));
            assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "T={}: {}", t, r.stderr);
        }
    }
}

/// D520: a `map` of at most 4 elements that are loops of their own (calls
/// of a recursive function) is made where it is, without a task, when the
/// loops of the program run one task after the other (one thread, or
/// inside a parallel loop: `isc_loops_alone`), and by the pool otherwise:
/// maps of 0 to 6 such elements, alone and nested in a `map` of many
/// elements, the interpreter's results on 1 to 8 threads; a panic in one
/// of their elements the interpreter's; the question asked in the LLVM.
#[test]
fn small_maps_of_loops_made_where_they_are() {
    let src = "function walk(i: i64, n: i64, acc: i64): i64 {
    return i == n ? acc : walk(i + 1, n, (acc * 31 + i) % 1000003);
}

function cell(k: i64, i: i64): i64 {
    return walk(0, 50 + (k * 7 + i) % 30, k);
}

action main(args: string[k]): i32 {
    const m = parseI64(args[0]);
    print(parallel map(iota(7), (k) => sum(map(iota(k), (i) => cell(k, i)))));
    print(parallel sum(map(iota(m), (j) => sum(map(iota(j % 5), (i) => cell(j, i))))));
    print(parallel map(iota(4), (i) => cell(i, i)));
    return 0;
}
";
    let bin = compile(src, "small_maps_loops");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains("call zeroext i1 @isc_loops_alone()"), "the small maps of loops not made where they are");
    for m in ["0", "3", "1000"] {
        let want = interp_ok(src, &[m]);
        for t in THREADS {
            let r = run_bin_threads(&bin, &[m], Some(t));
            assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "m {} T={}: {}", m, t, r.stderr);
        }
    }
    let bad = "function walk(i: i64, n: i64, acc: i64): i64 {
    return i == n ? acc : walk(i + 1, n, (acc * 31 + i) % 1000003);
}

action main(args: string[k]): i32 {
    const xs = [5, 6, 7];
    print(sum(map(iota(200), (j) => sum(map(iota(j % 5), (i) => walk(0, 40, xs[i] + j))))));
    return 0;
}
";
    let want = interp_panic(bad, &[]);
    let bin = compile(bad, "small_maps_loops_panic");
    for t in [1, 4] {
        let r = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((r.code, r.stderr.trim_end()), (101, want.as_str()), "T={}", t);
    }
}

/// D651: the caller of a parallel loop, waiting for the others after its
/// share, runs the shares no thread has started. With 64 threads on the
/// processors of this machine many are not running when a loop starts:
/// small loops of each kind (a map of tasks by thread, a fill by ranges,
/// loops in tasks) one after the other, their shares run by whichever
/// thread takes them; the same results as the interpreter and as one
/// thread; the programs of loops in tasks and of arrays filled by ranges
/// on 64 threads (the three modes of the loops).
#[test]
fn shares_of_threads_not_running_are_taken_by_the_caller() {
    let src = r#"function work(i: i64, s: i64): i64 {
    return fold(iota(300), s + i, (a, k) => (a * 31 + k) % 1000003);
}

function round(r: i64, acc: i64): i64 {
    const ys = parallel map(iota(16), (i) => work(i, acc));
    const zs = parallel map(iota(70000), (i) => (i * 7 + acc + r) % 101);
    const ws = parallel map(iota(12), (j) => sum(map(iota(j * 3), (i) => work(i, j + r))));
    return (acc + sum(ys) + zs[r * 31 % 70000] + sum(ws)) % 1000003;
}

action rounds(r: i64, n: i64, acc: i64): i64 {
    if (r == n) {
        return acc;
    }
    return rounds(r + 1, n, round(r, acc));
}

action main(args: string[k]): i32 {
    print(rounds(0, parseI64(args[0]), 7));
    return 0;
}
"#;
    let want = interp_ok(src, &["40"]);
    let bin = compile(src, "p_shares_taken");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    let sites = |mode: &str| ll.lines().filter(|l| site_mode(&ll, l).as_deref() == Some(mode)).count();
    assert!(sites("1") >= 3, "the loops of the test are not parallel");
    for t in [1, 64] {
        let run = run_bin_threads(&bin, &["40"], Some(t));
        assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "{} threads: {}", t, run.stderr);
    }
    // loops of tasks by thread (mode 0) with loops in tasks (1), and with
    // fills by ranges (2)
    let (arrays, arrays_want) = new_arrays();
    let mut modes = [sites("1") > 0, false, false];
    for (src, want, name) in [(NESTED_SRC, interp_ok(NESTED_SRC, &[]), "p_nested_shares_taken"), (arrays, arrays_want, "p_arrays_shares_taken")] {
        let bin = compile(src, name);
        let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
        let has = |mode: &str| ll.lines().any(|l| site_mode(&ll, l).as_deref() == Some(mode));
        modes = [modes[0] || has("1"), modes[1] || has("0"), modes[2] || has("2")];
        let run = run_bin_threads(&bin, &[], Some(64));
        assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "{}, 64 threads: {}", name, run.stderr);
    }
    assert_eq!(modes, [true, true, true], "the modes 1, 0 and 2 of the parallel loops not all run");
}

/// (D762) Runs `bin` with `threads` threads asked for until it has printed
/// `ready` and waits for its input: what it printed, and the ticks of
/// processor of each of its threads then (the workers of the pool never
/// end: one entry for each started so far).
#[cfg(target_os = "linux")]
fn paused(bin: &std::path::Path, threads: usize) -> (String, Vec<u64>) {
    use std::io::Read;
    let mut p = std::process::Command::new(bin)
        .env("ISC_THREADS", threads.to_string())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    while !out.ends_with(b"ready\n") {
        let n = p.stdout.as_mut().unwrap().read(&mut buf).unwrap();
        assert!(n != 0, "ended before `ready`: {}", String::from_utf8_lossy(&out));
        out.extend_from_slice(&buf[..n]);
    }
    let mut ticks = Vec::new();
    for e in std::fs::read_dir(format!("/proc/{}/task", p.id())).unwrap().flatten() {
        let stat = std::fs::read_to_string(e.path().join("stat")).unwrap_or_default();
        // (after the name, in parentheses: the fields from the 3rd; the
        // 14th the ticks in user mode)
        if let Some(t) = stat.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(11)).and_then(|v| v.parse().ok()) {
            ticks.push(t);
        }
    }
    drop(p.stdin.take());
    assert!(p.wait().unwrap().success());
    (String::from_utf8(out).unwrap(), ticks)
}

/// D762: a program that writes no `parallel` starts no thread, whatever
/// the threads it may use (the program of an author: loops of 12 elements,
/// 26 places, 8 threads asked for; every worker of the pool was started at
/// the first loop, and each loop woke them: 551 us a run and 2.2 ms of
/// processor on 8 threads, 301 us and 0.26 ms on one). A loop is shared
/// among the threads only where the program says so. Without it `threads
/// of a program without parallel`, 7 more than on one thread.
#[cfg(target_os = "linux")]
#[test]
fn a_program_without_parallel_starts_no_thread() {
    let src = include_str!("data/brain.isc").replace("    return 0;\n}", "    print(\"ready\");\n    print(readStdinText());\n    return 0;\n}");
    assert!(src.contains("readStdinText") && !src.contains("parallel"));
    let bin = compile(&src, "par_none");
    let (want, base) = paused(&bin, 1);
    let (out, threads) = paused(&bin, 8);
    assert_eq!(out, want);
    assert_eq!(threads.len(), base.len(), "threads of a program without parallel, 8 asked for ({} with one)", base.len());
}

/// The program of the tests of `parallel`: 8 tasks of 60 million steps,
/// the loop written as `the_loop`.
#[cfg(target_os = "linux")]
fn long_tasks(the_loop: &str, body: &str) -> String {
    format!("function work(i: i64): i64 {{\n    return fold(iota(60000000), i, (a, x) => (a * 31 + x) % 1000003);\n}}\n\nfunction all(n: i64): i64[n] {{\n    return {};\n}}\n\naction main(args: string[k]): i32 {{\n    print({});\n    print(\"ready\");\n    print(readStdinText());\n    return 0;\n}}\n", body, the_loop)
}

/// D762: a loop written in a `parallel` is shared among the threads, from
/// its first run: 8 tasks of 60 million steps on 8 threads, every worker
/// started and each of the 8 threads ran a task (by the processor each
/// used: `a thread of the 8 ran no task`). The same loop without the word
/// is run by the calling thread alone, no thread started.
#[cfg(target_os = "linux")]
#[test]
fn a_parallel_loop_is_shared_and_no_other() {
    let plain = compile(&long_tasks("map(iota(8), (i) => work(i))", "map(iota(n), (i) => work(i))"), "par_plain");
    let (want, base) = paused(&plain, 1);
    let (out, threads) = paused(&plain, 8);
    assert_eq!(out, want);
    assert_eq!(threads.len(), base.len(), "threads of a loop without parallel ({} with one)", base.len());
    for (name, the_loop) in [("prefix", "parallel map(iota(8), (i) => work(i))"), ("call", "parallel(map(iota(8), (i) => work(i)))")] {
        let bin = compile(&long_tasks(the_loop, "map(iota(n), (i) => work(i))"), &format!("par_{}", name));
        let (out, threads) = paused(&bin, 8);
        assert_eq!(out, want, "{}", name);
        assert_eq!(threads.len(), base.len() + 7, "{}: threads after a parallel loop of 8 long tasks ({} with one)", name, base.len());
        // each of the 8 threads ran a task: the 8th processor time, from
        // the largest, at least a third of the 4th. (Not `no thread used
        // more than a task and a half`, D768: the caller, its task done,
        // spins until the others end theirs, D651; where other programs
        // use the processors it waited 230 ms so, 47 ticks against 22 to
        // 25 for a task, and the test failed once in a suite.)
        let mut used = threads.clone();
        used.sort_unstable_by(|a, b| b.cmp(a));
        assert!(used.len() >= 8 && used[7] * 3 >= used[3], "{}: a thread of the 8 ran no task: {:?} ticks", name, threads);
    }
}

/// D768: the caller of a shared loop, its share done, sleeps until the
/// others end theirs. 30 loops of 8 tasks on 8 threads, 7 of 20000 steps
/// and one of 5 million: the threads together use the processor time of
/// the tasks, that of the program on one thread (50 to 53 ticks against 49
/// to 53), not that and a thread spinning through each long task (97 to
/// 104 before, 49 to 51 of them the caller's: `the caller did not sleep`).
/// Whichever thread runs the long task: the measure is the sum.
#[cfg(target_os = "linux")]
#[test]
fn the_caller_of_a_shared_loop_sleeps_while_it_waits() {
    let src = "function work(i: i64, n: i64): i64 {\n    return fold(iota(n), i, (a, x) => (a * 31 + x) % 1000003);\n}\n\naction main(args: string[k]): i32 {\n    print(fold(iota(30), 0, (a, r) => (a + sum(parallel map(iota(8), (i) => work(i + r, 20000 + i / 7 * 5000000)))) % 1000003));\n    print(\"ready\");\n    print(readStdinText());\n    return 0;\n}\n";
    let bin = compile(src, "par_caller_sleeps");
    let (want, one) = paused(&bin, 1);
    let (out, threads) = paused(&bin, 8);
    assert_eq!(out, want);
    let (one, all): (u64, u64) = (one.iter().sum(), threads.iter().sum());
    assert!(all * 2 < one * 3, "the caller did not sleep while it waited: {:?} ticks, {} on one thread", threads, one);
}

/// D768: the caller that sleeps is woken, by the last share and by a loop
/// a task opens. 3000 loops of 8 tasks whose first is short (the caller
/// sleeps at most of them), then 8 tasks, the caller's of 3 ms, whose 7
/// last each open 40 loops of 16 tasks, 4 to 7 ms apart (the caller,
/// asleep between two, is woken to take its part: 44 to 56 times, counted
/// under strace): the output of one thread, and an end (a wake-up lost
/// is a program that never ends).
#[test]
fn the_caller_that_sleeps_is_woken() {
    let src = "function work(i: i64, n: i64): i64 {\n    return fold(iota(n), i, (a, x) => (a * 31 + x) % 1000003);\n}\n\nfunction inner(i: i64): i64 {\n    return fold(iota(40), 0, (a, r) => (a + work(i + r, 1000000 + i * 100000) + sum(parallel map(iota(16), (j) => work(i + j + r, 5000)))) % 1000003);\n}\n\nfunction part(i: i64): i64 {\n    if (i == 0) {\n        return work(i, 800000);\n    }\n    return inner(i);\n}\n\naction main(args: string[k]): i32 {\n    print(fold(iota(3000), 0, (a, r) => (a + sum(parallel map(iota(8), (i) => work(i + r, 100 + (i + 7) / 8 * 60000)))) % 1000003));\n    print(parallel map(iota(8), (i) => part(i)));\n    return 0;\n}\n";
    let bin = compile(src, "par_caller_woken");
    let want = run_bin_threads(&bin, &[], Some(1));
    assert_eq!(want.code, 0, "{}", want.stderr);
    for t in [2, 8, 16] {
        let r = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, want.stdout.as_str()), "{} threads: {}", t, r.stderr);
    }
}

/// D762: `parallel` marks the loops written in its expression, not those
/// of the functions it calls: `parallel all(8)`, the loop of `all` written
/// without the word, starts no thread; `all(8)` whose loop is written
/// `parallel map` shares it, wherever it is called from.
#[cfg(target_os = "linux")]
#[test]
fn parallel_marks_what_is_written_in_it() {
    let around = compile(&long_tasks("parallel all(8)", "map(iota(n), (i) => work(i))"), "par_around_call");
    let (want, base) = paused(&around, 1);
    let (out, threads) = paused(&around, 8);
    assert_eq!(out, want);
    assert_eq!(threads.len(), base.len(), "threads of `parallel` around a call ({} with one)", base.len());
    let inside = compile(&long_tasks("all(8)", "parallel map(iota(n), (i) => work(i))"), "par_in_function");
    let (out, threads) = paused(&inside, 8);
    assert_eq!(out, want);
    assert_eq!(threads.len(), base.len() + 7, "threads of a function whose loop is parallel ({} with one)", base.len());
}

/// D766: `parallel` is the word only before an expression; anywhere else it
/// is a name as any other. A value named `parallel` is read, given, and
/// shared by the word itself; a function cannot have the name (`parallel(e)`
/// is the word). Reserved at first (0.10.0): the ray tracer of `bench/rtiow`,
/// whose vector `parallel` is the part of a ray along a normal, no longer
/// compiled (`expected an expression, found )`).
#[test]
fn parallel_is_a_word_before_an_expression_only() {
    let src = "action main(args: string[k]): i32 {\n    const parallel = [1.0, 2.0, 3.0];\n    const perp = parallel map(parallel, (x) => x * 2.0);\n    print(parallel sum(perp) + sum(parallel));\n    print((parallel));\n    print(parallel(map(parallel, (x) => x + 1.0)));\n    return 0;\n}\n";
    let want = "18\n[1, 2, 3]\n[2, 3, 4]\n";
    assert_eq!(interp_ok(src, &[]), want);
    let bin = compile(src, "par_name");
    for t in [1, 4] {
        let r = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, want), "{} threads: {}", t, r.stderr);
    }
    let named = "function parallel(x: i64): i64 {\n    return x;\n}\n\naction main(args: string[k]): i32 {\n    print(parallel(3));\n    return 0;\n}\n";
    let e = format!("{:?}", iscc::frontend("t.isc", named).err());
    assert!(e.contains("`parallel` cannot name a function"), "{}", e);
}

/// D779: an exact `reduce` of at most 256 elements calls the task of its
/// one block itself, its result written where the blocks of a longer one
/// are gathered: no result on the heap, no pool; and its block is the
/// code of that task, not of the function that holds the `reduce`.
/// Reduces of 0 to 5000 elements (sums, a count of bytes, a maximum), the
/// interpreter's results on 1 and 4 threads; the call in the LLVM.
#[test]
fn short_reduces_call_their_tasks() {
    let src = "function total(n: i64): i64 {
    const xs = map(iota(n), (i) => i * 3 + 1);
    return sum(xs);
}

function spaces(n: i64): i64 {
    const b = map(iota(n), (i) => u8(i % 7 == 0 ? 32 : 97 + i % 26));
    return sum(map(b, (x) => x == 32u8 ? 1 : 0));
}

function highest(n: i64): i64 {
    const xs = map(iota(n), (i) => (i * 7919) % 1009);
    return reduce(xs, (a, x) => a > x ? a : x, 0);
}

action main(args: string[k]): i32 {
    const sizes = [0, 1, 2, 31, 32, 63, 64, 65, 128, 255, 256, 257, 300, 4096, 4097, 5000];
    print(join(map(sizes, (n) => `${n} ${total(n)} ${spaces(n)} ${highest(n)}`), \"\\n\"));
    return 0;
}
";
    let bin = compile(src, "short_reduces");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    let called = ll.lines().any(|l| l.trim_start().starts_with("call void @isc_task_") && l.trim_end().ends_with(", i64 0)"));
    assert!(called, "a short reduce does not call its task");
    let want = interp_ok(src, &[]);
    for t in [1, 4] {
        let r = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "T={}: {}", t, r.stderr);
    }
}
