//! Compiled programs are bit-identical to the interpreter (P4).

mod common;
use common::*;

const SIZES: [usize; 12] = [0, 1, 15, 16, 17, 31, 32, 33, 4095, 4096, 4097, 70_001];

fn same_file(a: &str, b: &str) {
    assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap(), "{} != {}", a, b);
}

#[test]
fn sum_dot_std_dev_match_interpreter() {
    let sum = compile(SUM, "c_sum");
    let dot = compile(DOT, "c_dot");
    let std = compile(STD, "c_std");
    for (i, n) in SIZES.iter().enumerate() {
        let a = random_f64s(100 + i as u64, *n);
        let b = random_f64s(200 + i as u64, *n);
        let pa = write_f64s(&format!("c_a{}.f64", n), &a);
        let pb = write_f64s(&format!("c_b{}.f64", n), &b);
        let o1 = tmp(&format!("c_o1_{}.f64", n)).to_string_lossy().to_string();
        let o2 = tmp(&format!("c_o2_{}.f64", n)).to_string_lossy().to_string();
        // sum
        let r = run_bin(&sum, &[&pa, &o1, "3"]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(r.stdout.trim().parse::<u64>().is_ok());
        interp_ok(SUM, &[&pa, &o2, "1"]);
        same_file(&o1, &o2);
        assert_eq!(read_f64s(&o1)[0].to_bits(), fixed_reduce(&a, 0.0, &|x, y| x + y).to_bits());
        // dot
        let r = run_bin(&dot, &[&pa, &pb, &o1, "2"]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        interp_ok(DOT, &[&pa, &pb, &o2, "1"]);
        same_file(&o1, &o2);
        // std_dev
        let r = run_bin(&std, &[&pa, &o1, "2"]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        interp_ok(STD, &[&pa, &o2, "1"]);
        same_file(&o1, &o2);
    }
}

/// With few vector registers the accumulators are updated in several passes
/// over each block (`reduce_passes`): SSE with V = 32 (16 `xmm` registers),
/// AVX2 with V = 64. The result must stay the fixed form.
#[test]
fn reductions_in_passes_match_interpreter() {
    use isc_codegen::{emit::reduce_passes, Isa, Options};
    assert_eq!(reduce_passes(32, 8, 2, Isa::Sse.vector_registers()), 2);
    assert_eq!(reduce_passes(64, 8, 2, Isa::Avx2.vector_registers()), 2);
    assert_eq!(reduce_passes(32, 8, 1, Isa::Avx2.vector_registers()), 1);
    let mut targets = vec![(32u32, Isa::Sse), (64, Isa::Sse)];
    if std::arch::is_x86_feature_detected!("avx2") {
        targets.push((64, Isa::Avx2));
    }
    for (lanes, isa) in targets {
        let tag = format!("v{}_{:?}", lanes, isa);
        let opts = Options { lanes, isa, ..Options::default() };
        let sum = compile_with(SUM, &format!("p_sum_{}", tag), opts);
        let dot = compile_with(DOT, &format!("p_dot_{}", tag), opts);
        let std = compile_with(STD, &format!("p_std_{}", tag), opts);
        for (i, n) in [0usize, 1, 31, 33, 63, 65, 1000, 4095, 4096, 4097, 70_001].iter().enumerate() {
            let a = random_f64s(300 + i as u64, *n);
            let b = random_f64s(400 + i as u64, *n);
            let pa = write_f64s(&format!("p_a{}_{}.f64", n, tag), &a);
            let pb = write_f64s(&format!("p_b{}_{}.f64", n, tag), &b);
            let o1 = tmp(&format!("p_o1_{}_{}.f64", n, tag)).to_string_lossy().to_string();
            let o2 = tmp(&format!("p_o2_{}_{}.f64", n, tag)).to_string_lossy().to_string();
            for (bin, src, args) in [(&sum, SUM, vec![pa.as_str()]), (&dot, DOT, vec![&pa, &pb]), (&std, STD, vec![&pa])] {
                let mut a1 = args.clone();
                a1.extend([o1.as_str(), "2"]);
                let r = run_bin(bin, &a1);
                assert_eq!(r.code, 0, "{}", r.stderr);
                let mut a2 = args.clone();
                a2.extend([o2.as_str(), "1"]);
                interp_lanes_ok(src, &a2, lanes as usize);
                same_file(&o1, &o2);
            }
        }
    }
}

#[test]
fn histogram_matches_interpreter() {
    let h = compile(HIST, "c_hist");
    let mut rng = Rng(7);
    for n in [0usize, 1, 255, 100_000] {
        let bytes: Vec<u8> = (0..n).map(|_| (rng.next() % 256) as u8).collect();
        let p = tmp(&format!("c_h{}.u8", n));
        std::fs::write(&p, &bytes).unwrap();
        let p = p.to_string_lossy().to_string();
        let o1 = tmp("c_h_o1.f64").to_string_lossy().to_string();
        let o2 = tmp("c_h_o2.f64").to_string_lossy().to_string();
        let r = run_bin(&h, &[&p, &o1, "3"]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        interp_ok(HIST, &[&p, &o2, "1"]);
        same_file(&o1, &o2);
    }
}

#[test]
fn simd_is_visible_in_the_assembly() {
    for (name, src) in [("c_sum", SUM), ("c_dot", DOT), ("c_std", STD)] {
        let bin = compile_asm(src, &format!("{}_asm", name));
        let asm = std::fs::read_to_string(bin.with_extension("s")).unwrap();
        // packed double-precision additions (SSE2 `addpd` or AVX `vaddpd`)
        let packed = asm.lines().filter(|l| l.contains("addpd")).count();
        assert!(packed >= 8, "{}: only {} packed additions", name, packed);
        let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
        assert!(ll.contains(&format!("<{} x double>", isc_codegen::emit::LANES)), "{}: no V-lane accumulator", name);
        // no fast-math flag on floating-point instructions (section 13)
        for flag in ["fast ", "reassoc", "contract", "nnan", "ninf", "nsz", "arcp", "afn"] {
            assert!(!ll.contains(flag), "{}: fast-math flag `{}`", name, flag);
        }
    }
}

/// D731: the state of a loop of tail calls that the loop owns, its arrays
/// of scalars updated in place (D653), passes each of their blocks through
/// `@isc.late.own` at each iteration: LLVM takes them for blocks of their
/// own, never the same memory (n-body: 15 million loads a run blocked by a
/// store they could not take their value from, 1.61 G instructions for 5
/// million steps, now 1.28 G); inlined after the passes, no call left. The
/// roots and divisions of a `fold` split (D260) stay in vectors of 2 lanes
/// (a fence on their inputs): LLVM made roots of 4 lanes of them, then kept
/// two (18 roots a step for 10). The output of the interpreter.
#[test]
fn states_of_loops_owned_and_roots_in_pairs() {
    let src = include_str!("../../../examples/benchmarks_game/nbody.isc");
    let bin = compile_asm(src, "c_nbody_asm");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains("call noalias ptr @isc.late.own("), "the blocks of the state of `steps` not passed through `@isc.late.own`");
    assert!(ll.contains("@llvm.arithmetic.fence.v2f64("), "no fence on the inputs of the roots of the split `fold`");
    let asm = std::fs::read_to_string(bin.with_extension("s")).unwrap();
    assert!(!asm.contains("isc.late.own"), "`@isc.late.own` still called");
    let wide: Vec<&str> = asm.lines().filter(|l| l.contains("sqrtpd") && (l.contains("%ymm") || l.contains("%zmm"))).collect();
    assert!(wide.is_empty(), "roots of more than 2 lanes: {:?}", wide);
    // (the loop of `steps` updates the arrays of its state in place and
    // passes on no part of what it was given: left to LICM, D744, its jump
    // back not marked `llvm.licm.disable`)
    let licm_off = |jump: &str| {
        let Some(id) = jump.split("!llvm.loop !").nth(1) else { return false };
        let Some(def) = ll.lines().find(|l| l.starts_with(&format!("!{} = distinct", id.trim()))) else { return false };
        let kind = def.rsplit('!').next().unwrap().trim_end_matches('}').trim();
        ll.lines().any(|l| l.starts_with(&format!("!{} = !{{!\"llvm.licm.disable\"}}", kind)))
    };
    let steps: Vec<&str> = ll.split("\ndefine ").filter(|f| f.contains("call noalias ptr @isc.late.own(")).collect();
    assert!(!steps.is_empty(), "no function of `steps` in the IR");
    for f in &steps {
        let marked: Vec<&str> = f.lines().filter(|l| l.trim_start().starts_with("br ") && licm_off(l)).collect();
        assert!(marked.is_empty(), "the loop of `steps` marked `llvm.licm.disable`: {:?}", marked);
    }
    // (its state kept in registers from one step to the next: the smallest
    // loop holding the roots of a step reads and writes no memory but its
    // frame and its constants)
    let lines: Vec<&str> = asm.lines().collect();
    let labels: std::collections::HashMap<&str, usize> =
        lines.iter().enumerate().filter(|(_, l)| l.starts_with(".LBB")).filter_map(|(i, l)| l.split(':').next().map(|n| (n, i))).collect();
    let mut step: Option<&[&str]> = None;
    for (i, l) in lines.iter().enumerate() {
        let target = l.trim_start().strip_prefix('j').and_then(|r| r.split_whitespace().nth(1));
        let Some(&at) = target.and_then(|t| labels.get(t)) else { continue };
        let body = &lines[at.min(i)..=i];
        if at < i && body.iter().filter(|b| b.contains("sqrtpd")).count() >= 5 && step.is_none_or(|s| body.len() < s.len()) {
            step = Some(body);
        }
    }
    let step = step.expect("no loop holding the roots of a step");
    let memory: Vec<&str> = step.iter().copied().filter(|l| l.contains("(%r") && !l.contains("(%rsp)") && !l.contains("(%rip)")).collect();
    assert!(memory.is_empty(), "the state of `steps` read or written at each step: {:?}", memory);
    for n in ["0", "1", "1000"] {
        let r = run_bin(&bin, &[n]);
        assert_eq!((r.code, r.stdout.as_str()), (0, interp_ok(src, &[n]).as_str()), "{} steps: {}", n, r.stderr);
    }
}

#[test]
fn scans_of_tail_calls_keep_their_mark() {
    // a loop of tail calls with no array of its state updated in place: a
    // scan of a few bytes, its jump back marked `llvm.licm.disable` (D681,
    // D744: `time.format` 33 % slower, `trim`, `parseUrl`, `normalize` 5 to
    // 9 % with LICM over such loops)
    let src = r#"function firstOf(b: u8[n], at: i64, c: u8, d: u8): i64 {
    return at >= b.length || b[at] == c || b[at] == d ? at : firstOf(b, at + 1, c, d);
}

action main(args: string[k]): i32 {
    print(map(args, (a) => firstOf(bytes(a), 0, 47u8, 63u8)));
    return 0;
}
"#;
    let bin = compile_asm(src, "c_scan_mark");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    let scan = ll.split("\ndefine ").find(|f| f.lines().next().is_some_and(|l| l.contains("({ ptr, i64 } %a0, i64 %a1, i8 %a2, i8 %a3)"))).expect("no function `firstOf`");
    let jump = scan.lines().find(|l| l.trim_start().starts_with("br label %") && l.contains("!llvm.loop !")).expect("the jump back of `firstOf` not marked");
    let id = jump.split("!llvm.loop !").nth(1).unwrap().trim();
    let def = ll.lines().find(|l| l.starts_with(&format!("!{} = distinct", id))).unwrap();
    let kind = def.rsplit('!').next().unwrap().trim_end_matches('}').trim();
    assert!(ll.lines().any(|l| l.starts_with(&format!("!{} = !{{!\"llvm.licm.disable\"}}", kind))), "{}", def);
    let r = run_bin(&bin, &["a/b", "xyz", "?q", ""]);
    assert_eq!((r.code, r.stdout.as_str()), (0, interp_ok(src, &["a/b", "xyz", "?q", ""]).as_str()), "{}", r.stderr);
}

#[test]
fn multi_level_reduction_matches_fixed_form() {
    // 4097 * 4096 + 5 elements: three levels of blocks
    let n: i64 = 4097 * 4096 + 5;
    let src = format!(
        "function f(): i64 {{\n    return reduce(iota({}), (a, b) => a * 3 - b, 1);\n}}\nfunction g(): f64 {{\n    return sum(map(iota({}), (i) => 1.0 / f64(i + 1)));\n}}\naction main(args: string[k]): i32 {{\n    print(f());\n    print(g());\n    return 0;\n}}\n",
        n, n
    );
    let bin = compile(&src, "c_levels");
    let r = run_bin(&bin, &[]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let xs: Vec<i64> = (0..n).collect();
    let want_i = fixed_reduce(&xs, 1i64, &|a: i64, b: i64| a.wrapping_mul(3).wrapping_sub(b));
    let fs: Vec<f64> = (0..n).map(|i| 1.0 / (i + 1) as f64).collect();
    let want_f = fixed_reduce(&fs, 0.0, &|a, b| a + b);
    assert_eq!(r.stdout, format!("{}\n{}\n", want_i, isc_interp::rt::format_f64(want_f)));
}

#[test]
fn panics_match_interpreter() {
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("action main(args: string[k]): i32 {\n    const x = iota(3);\n    print(x[parseI64(args[0])]);\n    return 0;\n}\n", vec!["3"]),
        ("action main(args: string[k]): i32 {\n    const x = iota(3);\n    print(x[parseI64(args[0])]);\n    return 0;\n}\n", vec!["-1"]),
        ("function f(x: i64): i64 {\n    return 10 / x;\n}\n\naction main(args: string[k]): i32 {\n    print(f(parseI64(args[0])));\n    return 0;\n}\n", vec!["0"]),
        ("function f(x: i64): i64 {\n    return 2 ** x;\n}\n\naction main(args: string[k]): i32 {\n    print(f(parseI64(args[0])));\n    return 0;\n}\n", vec!["-3"]),
        ("action main(args: string[k]): i32 {\n    print(parseI64(args[0]));\n    return 0;\n}\n", vec!["x1"]),
        ("action main(args: string[k]): i32 {\n    const [r, ns] = bench(parseI64(args[0]), () => 1);\n    return 0;\n}\n", vec!["0"]),
        ("action main(args: string[k]): i32 {\n    const x = readF64(args[0]);\n    print(1);\n    return 0;\n}\n", vec!["/nonexistent"]),
        ("action main(args: string[k]): i32 {\n    const a = readF64(args[0]);\n    print(sum(a * readF64(args[1])));\n    return 0;\n}\n", vec!["@three", "/dev/null"]),
    ];
    let three = write_f64s("c_three.f64", &[1.0, 2.0, 3.0]);
    for (i, (src, args)) in cases.iter().enumerate() {
        let args: Vec<&str> = args.iter().map(|a| if *a == "@three" { three.as_str() } else { *a }).collect();
        let args = &args;
        let bin = compile(src, &format!("c_panic{}", i));
        let r = run_bin(&bin, args);
        let want = interp_panic(src, args);
        assert_eq!(r.code, 101, "case {}: {}", i, r.stderr);
        assert_eq!(r.stderr.trim_end(), want, "case {}", i);
    }
}

#[test]
fn printing_and_semantics_match_interpreter() {
    let src = r#"function ints(x: i64): [i64, i64, i64, u8, i32, u64] {
    return [x / -2, x % 3, -x, u8(x) * 7u8, i32(f64(x) * 1000000000.0), u64(x) - 1u64] as const;
}

function floats(y: f64): [f64, f64, f64, i8, u8] {
    return [y ** 3, sqrt(y), y % 0.7, i8(y * 100.0), u8(-y)] as const;
}

function arrs(n: i64): f64[3] {
    return [1.5, -0.0, 2.0] * f64(n);
}

action main(args: string[k]): i32 {
    const x = parseI64(args[0]);
    print(ints(x));
    print(floats(f64(x) / 7.0));
    print(arrs(x));
    print(iota(5) == iota(5) && !(x < 0));
    print(map(iota(20), (i) => i * x % 7));
    print(fold(iota(10), 0u64, (a, i) => a * 31u64 + u64(i)));
    print(reduce([1.0, 2.0, 3.0], (a, b) => a > b ? a : b, -1.0));
    print(clock() > 0u64);
    print(args);
    print(());
    return i32(x % 5);
}
"#;
    let bin = compile(src, "c_print");
    for x in ["17", "-123456789", "0", "9223372036854775807"] {
        let r = run_bin(&bin, &[x]);
        match interp(src, &[x]) {
            Outcome::Exit(code, out) => {
                assert_eq!(r.code, code & 0xff, "x = {}", x);
                assert_eq!(r.stdout, out, "x = {}", x);
            }
            Outcome::Panic(m, _) => panic!("{}", m),
        }
    }
}

/// `iscc build --target wasm32-wasi`: the POC kernels give the same bits as
/// the interpreter (and the same exit code and panic message), run by a WASI
/// engine. Without an engine, only the compilation is checked.
#[test]
fn webassembly_matches_interpreter() {
    let progs = [("w_sum", SUM), ("w_dot", DOT), ("w_std", STD)];
    let bins: Vec<_> = progs.iter().map(|(n, s)| compile_wasm(s, n)).collect();
    for b in &bins {
        let head = std::fs::read(b).unwrap();
        assert_eq!(&head[..4], b"\0asm", "{}: not a WebAssembly module", b.display());
    }
    let Some(runner) = wasi_runner() else {
        eprintln!("no WASI engine (wasmtime): the WebAssembly programs were compiled but not run");
        return;
    };
    for n in [0usize, 1, 33, 4097, 70_001] {
        let a = random_f64s(500 + n as u64, n);
        let b = random_f64s(600 + n as u64, n);
        let pa = write_f64s(&format!("w_a{}.f64", n), &a);
        let pb = write_f64s(&format!("w_b{}.f64", n), &b);
        let o1 = tmp(&format!("w_o1_{}.f64", n)).to_string_lossy().to_string();
        let o2 = tmp(&format!("w_o2_{}.f64", n)).to_string_lossy().to_string();
        for (k, (_, src)) in progs.iter().enumerate() {
            let inputs: Vec<&str> = if k == 1 { vec![&pa, &pb] } else { vec![&pa] };
            let mut a1 = inputs.clone();
            a1.extend([o1.as_str(), "2"]);
            let r = run_wasm(&runner, &bins[k], &a1);
            assert_eq!(r.code, 0, "{}", r.stderr);
            let mut a2 = inputs.clone();
            a2.extend([o2.as_str(), "1"]);
            interp_ok(src, &a2);
            same_file(&o1, &o2);
        }
    }
    // a panic: same message and exit code
    let src = "action main(args: string[k]): i32 {\n    const x = iota(3);\n    print(x[parseI64(args[0])]);\n    return 0;\n}\n";
    let w = compile_wasm(src, "w_panic");
    let r = run_wasm(&runner, &w, &["7"]);
    assert_eq!(r.code, 101);
    assert_eq!(r.stderr.trim(), interp_panic(src, &["7"]).trim());
    // input/output errors: the Linux numbering of the interpreter (D67)
    let missing = tmp("w_missing.f64").to_string_lossy().to_string();
    let dir = tmp("").to_string_lossy().to_string();
    for path in [missing.as_str(), dir.as_str()] {
        let r = run_wasm(&runner, &bins[0], &[path, &o1_path(), "1"]);
        assert_eq!(r.code, 101, "{}", r.stderr);
        assert_eq!(r.stderr.trim(), interp_panic(SUM, &[path, &o1_path(), "1"]).trim());
    }
    // wasm32-wasi-threads: the same bits with 1, 2, 3, 4 and 8 threads
    let n = 4096 * 9 + 17;
    let a = random_f64s(700, n);
    let b = random_f64s(701, n);
    let pa = write_f64s("wt_a.f64", &a);
    let pb = write_f64s("wt_b.f64", &b);
    let o2 = tmp("wt_o2.f64").to_string_lossy().to_string();
    let o1 = o1_path();
    for (k, (name, src)) in progs.iter().enumerate() {
        let wt = compile_wasm_isa(src, &format!("{}_threads", name), isc_codegen::Isa::Wasm32Threads);
        let inputs: Vec<&str> = if k == 1 { vec![&pa, &pb] } else { vec![&pa] };
        let mut a2 = inputs.clone();
        a2.extend([o2.as_str(), "1"]);
        interp_ok(src, &a2);
        for t in [1, 2, 3, 4, 8] {
            let mut a1 = inputs.clone();
            a1.extend([o1.as_str(), "2"]);
            let r = run_wasm_threads(&runner, &wt, &a1, Some(t));
            assert_eq!(r.code, 0, "{} with {} threads: {}", name, t, r.stderr);
            same_file(&o1, &o2);
        }
    }
}

/// Rule P on `wasm32-wasi-threads`: private copies allocated by the tasks
/// (the allocator of wasi-libc is shared by the threads), same counts for
/// any number of threads.
#[test]
fn webassembly_threads_histogram() {
    let Some(runner) = wasi_runner() else {
        eprintln!("no WASI engine (wasmtime): not run");
        return;
    };
    let mut rng = Rng(11);
    let bytes: Vec<u8> = (0..300_001).map(|_| (rng.next() % 256) as u8).collect();
    let p = tmp("wt_h.u8");
    std::fs::write(&p, &bytes).unwrap();
    let p = p.to_string_lossy().to_string();
    let o1 = tmp("wt_h1.f64").to_string_lossy().to_string();
    let o2 = tmp("wt_h2.f64").to_string_lossy().to_string();
    interp_ok(HIST, &[&p, &o2, "1"]);
    let w = compile_wasm_isa(HIST, "wt_hist", isc_codegen::Isa::Wasm32Threads);
    for t in [1, 2, 3, 8] {
        let r = run_wasm_threads(&runner, &w, &[&p, &o1, "3"], Some(t));
        assert_eq!(r.code, 0, "{} threads: {}", t, r.stderr);
        same_file(&o1, &o2);
    }
}

fn o1_path() -> String {
    tmp("w_o1_err.f64").to_string_lossy().to_string()
}


#[test]
fn the_runtime_for_x86_64_v3_is_linked_only_for_targets_that_have_it() {
    // D188: `sse` and `avx` (the Celeron of the POC, the i5-3330 of the
    // Benchmarks Game) keep the runtime of the x86-64 baseline; `native`,
    // `avx2` and `avx512` are the host, x86-64-v3 when it has AVX2, BMI2, FMA
    use isc_codegen::Isa;
    assert!(!iscc::runtime_v3(Isa::Sse));
    assert!(!iscc::runtime_v3(Isa::Avx));
    assert!(!iscc::runtime_v3(Isa::Wasm32));
    let f = isc_codegen::backend::host_features();
    let v3 = cfg!(target_arch = "x86_64") && ["+avx2", "+bmi2", "+fma"].iter().all(|x| f.split(',').any(|y| y == *x));
    if !v3 {
        assert!(!iscc::runtime_v3(Isa::Native));
    }
    assert_eq!(iscc::runtime_v3(Isa::Native), iscc::runtime_v3(Isa::Avx2));
}

/// D212, D213: the generated code starts on a page (`isc_code_start`, so
/// that its place does not depend on the size of the runtime before it), and
/// each recursive function on 64 bytes (a small function called at each node
/// stays whole in the cache of decoded instructions).
#[test]
fn generated_code_starts_on_a_page() {
    let src = "function depth(n: i64): i64 {
    if (n == 0) return 0;
    return 1 + depth(n - 1);
}
action main(args: string[k]): i32 {
    print(depth(10));
    return 0;
}
";
    let bin = compile(src, "code_start");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains("define hidden void @isc_code_start() align 4096"), "no start of the code on a page");
    assert!(ll.lines().any(|l| l.starts_with("define internal") && l.contains("@isc_fn_0(") && l.contains(" align 64")), "the recursive function is not aligned");
    let run = run_bin(&bin, &[]);
    assert_eq!((run.code, run.stdout.as_str()), (0, "10\n"), "{}", run.stderr);
}

/// D260: a `fold` over `iota` of an even constant whose body computes roots
/// and divisions that do not depend on the accumulator: those computed
/// first, two elements at a time (vectors of 2 lanes), then the loop of the
/// accumulator. The same bits as the interpreter, for pairs of bodies as in
/// n-body, a `fold` of 6 elements, and one of 9 (odd: not split).
#[test]
fn split_folds_match_interpreter() {
    let src = "type S = { x: f64[5], y: f64[5], v: f64[5] };
function pairI(): i64[10] { return [0, 0, 0, 0, 1, 1, 1, 2, 2, 3]; }
function pairJ(): i64[10] { return [1, 2, 3, 4, 2, 3, 4, 3, 4, 4]; }
function start(): S {
    return { x: [0.0, 1.5, 2.25, 3.125, 4.0625], y: [1.0, -0.5, 0.75, -2.0, 3.5], v: [0.0, 0.1, -0.2, 0.3, -0.4] };
}
function step(s: S): S {
    const pi = pairI();
    const pj = pairJ();
    const v = fold(iota(10), s.v, (v, k) => {
        const i = pi[k];
        const j = pj[k];
        const dx = s.x[i] - s.x[j];
        const dy = s.y[i] - s.y[j];
        const d = Math.sqrt(dx * dx + dy * dy);
        const f = 0.01 / (d * d * d);
        const g = f * dx + 1.0 / dy;
        return v.with(i, v[i] - f * dy).with(j, v[j] + g);
    });
    return { x: s.x + 0.01 * v, y: s.y - 0.01 * v, v: v };
}
function steps(s: S, n: i64): S {
    if (n == 0) return s;
    return steps(step(s), n - 1);
}
action main(args: string[k]): i32 {
    const s = steps(start(), parseI64(args[0]));
    print(s.x);
    print(s.y);
    print(s.v);
    const t = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    print(fold(iota(6), 0.0, (a, k) => {
        const q = 1.0 / t[k];
        const r = Math.sqrt(t[k] + q);
        return a * 0.5 + q * r;
    }));
    print(fold(iota(9), 0.0, (a, k) => {
        const r = Math.sqrt(t[k]) / 3.0;
        return a * 0.25 + r;
    }));
    return 0;
}
";
    let bin = compile(src, "split_fold");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains("call <2 x double> @llvm.sqrt.v2f64("), "no root in a vector of 2 lanes");
    assert!(ll.contains("fdiv <2 x double>"), "no division in a vector of 2 lanes");
    for n in ["0", "1", "7", "1000"] {
        let want = interp_ok(src, &[n]);
        let run = run_bin(&bin, &[n]);
        assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "{} steps: {}", n, run.stderr);
    }
}

/// D260: a split `fold` panics as written. Its values computed before the
/// loop read an index out of bounds at element 3 (`idx[3]` is the argument);
/// when the accumulator is short, the loop itself fails first, at element 2:
/// that panic, not the later one; when it is long, the panic of element 3,
/// at its place in the source.
#[test]
fn split_folds_panic_as_written() {
    let src = "action main(args: string[k]): i32 {
    const n = parseI64(args[0]);
    const len = parseI64(args[1]);
    const t = [4.0, 9.0, 16.0, 25.0, 36.0];
    const idx = [0, 1, 2, n, 4, 0];
    const r = fold(iota(6), map(iota(len), (i) => 0.0), (acc, k) => {
        const root = Math.sqrt(t[idx[k]]);
        return acc.with(2 * k, acc[k] + root);
    });
    print(r);
    return 0;
}
";
    let bin = compile(src, "split_fold_panic");
    let ll = std::fs::read_to_string(bin.with_extension("ll")).unwrap();
    assert!(ll.contains("call <2 x double> @llvm.sqrt.v2f64("), "the fold is not split");
    for args in [["7", "3"], ["7", "12"], ["9", "5"]] {
        let m = interp_panic(src, &args);
        let run = run_bin(&bin, &args);
        assert_eq!(run.code, 101, "{:?}: {}", args, run.stderr);
        assert!(run.stderr.contains(&m), "{:?}: {} / {}", args, run.stderr, m);
    }
    let want = interp_ok(src, &["3", "12"]);
    let run = run_bin(&bin, &["3", "12"]);
    assert_eq!((run.code, run.stdout.as_str()), (0, want.as_str()), "{}", run.stderr);
}

/// D346, rule L: `fold(iota(n), init, (a, i) => c ? i : a)` computed from
/// `i = n - 1` down to the first `i` where `c` holds: found, not found,
/// `n = 0`, two reads, an `&&`, a widening conversion; a read out of bounds
/// stops the program as the interpreter does (the loop as written).
#[test]
fn last_index_of_a_fold_from_the_end() {
    let src = r#"function lastOf(b: u8[n], c: u8): i64 {
    return fold(iota(b.length), -1, (a, i) => b[i] == c ? i : a);
}

function lastPair(b: u8[n]): i64 {
    return fold(iota(Math.max(b.length - 1, 0)), 7, (a, i) => b[i] == 97u8 && i64(b[i + 1]) > 98 ? i : a);
}

function lastBefore(b: u8[n], at: i64): i64 {
    return fold(iota(at), -1, (s, i) => b[i] == 10u8 ? i : s);
}

action main(args: string[k]): i32 {
    const b = bytes(args[0]);
    print([lastOf(b, 47u8), lastOf(b, 120u8), lastOf(bytes(""), 47u8), lastPair(b), lastPair(bytes("ab"))] as const);
    print(lastBefore(b, parseI64(args[1])));
    return 0;
}
"#;
    let ok = |args: &[&str], want: &str| {
        assert_eq!(interp_ok(src, args), want, "interpreter {:?}", args);
        let bin = compile(src, "last_index_fold");
        let r = run_bin(&bin, args);
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert_eq!(r.stdout, want, "compiled {:?}", args);
    };
    ok(&["ac/b\nx/acab", "11"], "(6, 5, -1, 7, 7)\n4\n");
    ok(&["ac/b\nx/acab", "4"], "(6, 5, -1, 7, 7)\n-1\n");
    ok(&["zzz", "0"], "(-1, -1, -1, 7, 7)\n-1\n");
    let want = interp_panic(src, &["ab\ncd", "9"]);
    assert!(want.contains("out of bounds"), "{}", want);
    let bin = compile(src, "last_index_fold");
    let r = run_bin(&bin, &["ab\ncd", "9"]);
    assert_eq!(r.code, 101, "{}", r.stderr);
    assert_eq!(r.stderr.trim(), want.trim());
}

/// D692: a function of 3000 statements in a row, each a `let` nested in the
/// one before: the passes and the code generator recurse that deep (two
/// frames a level in the generator), over the 2 MiB of the thread of a test
/// (and the 8 MiB of a main thread for the 1600 of the editor of
/// isocron-ui): the compilation runs on a thread of its own with a large
/// stack. Compiled from the thread of this test, its result right.
#[test]
fn deep_nests_compile() {
    let mut src = String::from("function deep(x: i64): i64 {\n    const v0 = x + 1;\n");
    for i in 1..3000 {
        src.push_str(&format!("    const v{} = v{} * 3 % 1000003 + {};\n", i, i - 1, i % 7));
    }
    src.push_str("    return v2999;\n}\n\naction main(args: string[k]): i32 {\n    print(deep(args.length));\n    return 0;\n}\n");
    // (the value computed apart)
    let mut v: i64 = 1;
    for i in 1..3000 {
        v = v * 3 % 1000003 + i % 7;
    }
    let bin = compile(&src, "deep_nests");
    let r = run_bin(&bin, &[]);
    assert_eq!((r.code, r.stdout.trim()), (0, v.to_string().as_str()), "{}", r.stderr);
}

/// D761: a program of the author (`brain.isc`: `map` of `map`, a `fold` of
/// records of arrays) that `iscc build` could not build: after the late
/// inlining of the functions of the runtime (D600), `instcombine` did not
/// reach a fixpoint in one iteration, and named in a list of passes it
/// checks that it does and ends the process (`LLVM ERROR: Instruction
/// Combining on isc_task_9 did not reach a fixpoint after 1 iterations`).
/// The check, an aid of the tests of LLVM, is off now; compiled, the
/// program prints what the interpreter prints.
#[test]
fn late_inlining_without_a_fixpoint_of_instcombine() {
    let src = include_str!("data/brain.isc");
    let want = interp_ok(src, &[]);
    let bin = compile(src, "c_brain");
    let o = std::process::Command::new(&bin).output().unwrap();
    assert_eq!((o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned()), (Some(0), want));
}
