//! Compiler pipeline shared by the `iscc` binary and the tests.

use std::path::{Path, PathBuf};

mod icon;

/// The stack of the thread that compiles (D692): the passes and the code
/// generator recurse into the nested expressions of a function (each `let`
/// one level down), and the editor of isocron-ui nests about 1600 of them in
/// one function (3276 frames of `ex` and `ex_any`): over the 8 MiB of the
/// main thread. Reserved, not used: only the pages touched count.
const COMPILER_STACK: usize = 1 << 30;

/// `f` run on a thread of COMPILER_STACK bytes of stack, its result given
/// back (D692).
pub fn on_big_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(COMPILER_STACK)
            .spawn_scoped(s, f)
            .expect("a thread for the compiler")
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// Parses, type-checks, lowers and optimizes a program and the modules it
/// imports. Errors are rendered as `file:line:col: error: message`.
pub fn frontend(path: &str, src: &str) -> Result<isc_ir::Program, String> {
    on_big_stack(|| frontend_here(path, src))
}

fn frontend_here(path: &str, src: &str) -> Result<isc_ir::Program, String> {
    let t0 = std::time::Instant::now();
    let r = frontend_inner(path, src);
    isc_codegen::phase_time("front end and IR passes", t0);
    r
}

fn frontend_inner(path: &str, src: &str) -> Result<isc_ir::Program, String> {
    let mut files = isc_types::source_files(path);
    let mut user = isc_syntax::parse(src, isc_types::USER_FILE).map_err(|d| d.render(&files))?;
    let loaded = isc_types::modules::load_modules(&mut user, Path::new(path), &mut files);
    let render = |d: isc_syntax::Diagnostic| d.render(&files);
    loaded.map_err(render)?;
    let (_, mut p) = isc_ir::lower::check_and_lower(&user).map_err(render)?;
    isc_ir::passes::optimize(&mut p).map_err(render)?;
    p.files = files.all();
    Ok(p)
}

/// `frontend` for `iscc run` (D616). The program is checked as by `check`
/// and `build` (the same errors, the same requirements); the program the
/// interpreter runs is then lowered again with the functions of the prelude
/// that have a native form in the interpreter kept as functions, under the
/// names it knows (`isc_interp::NATIVE`), not inlined where they are
/// called. The requirements, checked on the first form, are not asked of
/// the second (a function called allocates its result, which the same
/// function inlined does not). A source that names none of them is lowered
/// once.
pub fn frontend_for_run(path: &str, src: &str) -> Result<isc_ir::Program, String> {
    let mut files = isc_types::source_files(path);
    let mut user = isc_syntax::parse(src, isc_types::USER_FILE).map_err(|d| d.render(&files))?;
    let loaded = isc_types::modules::load_modules(&mut user, Path::new(path), &mut files);
    let render = |d: isc_syntax::Diagnostic| d.render(&files);
    loaded.map_err(render)?;
    let (t, mut p) = isc_ir::lower::check_and_lower(&user).map_err(render)?;
    isc_ir::passes::optimize(&mut p).map_err(render)?;
    p.files = files.all();
    // (a text of the source, or of a module it imports, names one: by its
    // public name, which the functions of the prelude that call them have)
    // (`indexOf` in `lastIndexOf`, `replace` in `replaceAll`, `Csv` in the
    // readers of CSV: D626; the mathematical functions by theirs,
    // `pow` by `**` too: D628)
    let named = ["parseF64", "parseI64", "trim", "indexOf", "includes", "Number", "replace", "Csv", "import ", "exp", "log", "sin", "cos", "tan", "atan", "pow", "**"].iter().any(|n| src.contains(n));
    let native: Vec<usize> = t.fns.iter().enumerate().filter(|(_, f)| f.from_prelude && isc_interp::native_form(&f.name)).map(|(i, _)| i).collect();
    if !named || native.is_empty() {
        return Ok(p);
    }
    let mut t = t;
    for &i in &native {
        t.recursive[i] = true;
        t.fns[i].name = format!("{}{}", isc_interp::NATIVE, t.fns[i].name);
    }
    for f in &mut t.fns {
        use isc_syntax::ast::Modifier;
        f.requires.retain(|(m, _)| !matches!(m, Modifier::RequireFused | Modifier::RequireNoAlloc | Modifier::RequireTail));
    }
    let mut p = isc_ir::lower::lower(&t).map_err(render)?;
    isc_ir::passes::optimize(&mut p).map_err(render)?;
    p.files = files.all();
    Ok(p)
}

/// `frontend` of a source read as a part of the prelude: it may name what
/// only the prelude can (`$…`). For the tests of the kernel of the runtime
/// (D601), whose code is the prelude's.
pub fn frontend_as_prelude(path: &str, src: &str) -> Result<isc_ir::Program, String> {
    let files = isc_types::source_files(path);
    let user = isc_syntax::parse(src, isc_types::PRELUDE_FILE).map_err(|d| d.render(&files))?;
    let render = |d: isc_syntax::Diagnostic| d.render(&files);
    let (_, mut p) = isc_ir::lower::check_and_lower(&user).map_err(render)?;
    isc_ir::passes::optimize(&mut p).map_err(render)?;
    p.files = files.all();
    Ok(p)
}

/// The program that reaches every function of the prelude the code
/// generator calls itself (D611): the texts of the integers, padded or not,
/// and of the floats, `toFixed`, the cases, the `print` of a float, and the
/// allocator, which every program has; and the reading of a float
/// (`parseF64`, `tryParseF64`), whose rare paths, `@cold` functions that
/// only the prelude can name, are the same in every program that calls it;
/// those of `lastIndexOf`, `Number`, `replace` and `replaceAll`, and the
/// reading of CSV (`@noInline`) too (D626, D627:
/// the tasks of `replace` named from their function, not in the order of
/// the module, which made the rest of `toFixed` differ before), and of the
/// mathematical functions (D628: the reduction of a large argument of
/// `sin`, the results out of range of `exp` and `pow`, ...).
/// The module compiled once is made from it; a function it does not reach
/// stays in the programs that do.
const PRE_SOURCE: &str = "action main(args: string[k]): i32 {
    const n = args.length;
    const x = f64(n) * 1.5;
    const y = f32(n) + 0.5f32;
    print(toString(n).padStart(8, \"0\") + toString(u64(n)) + toString(x) + toString(y) + x.toFixed(2) + args[0].toUpperCase() + args[0].toLowerCase());
    print(x);
    print(y);
    print(parseF64(args[0]));
    print(match (tryParseF64(args[0])) { Ok(v) => v, Err(e) => 0.0 });
    print(args[0].lastIndexOf(args[n - 1]) + i64(Number(args[0])));
    print(args[0].replace(args[1], args[n - 1]) + args[0].replaceAll(args[1], args[n - 1]));
    print(parseCsvF64(args[0], 1));
    print(match (tryReadCsvF64(args[0], 1)) { Ok(m) => m.length, Err(e) => 0 });
    print([exp(x), log(x), sin(x), cos(x), tan(x), asin(x), acos(x), atan(x), atan2(x, x), x ** x]);
    print([exp(y), log(y), sin(y), cos(y), tan(y), asin(y), acos(y), atan(y), atan2(y, y), y ** y]);
    return 0;
}
";

/// The program the module compiled once is made from (D611).
pub fn pre_program() -> Result<isc_ir::Program, String> {
    frontend("pre.isc", PRE_SOURCE).map_err(|e| format!("the module of the prelude compiled once: {}", e))
}

/// Where the modules compiled once are kept: `$ISC_CACHE_DIR`, or the cache
/// of the user (`$XDG_CACHE_HOME/isocron`, `~/.cache/isocron`;
/// `%LOCALAPPDATA%\isocron\cache` under Windows). None: no such place, or
/// `ISC_PRE=inline` (every program compiles what it reaches, as when the
/// place cannot be written).
pub fn pre_dir() -> Option<PathBuf> {
    if std::env::var("ISC_PRE").is_ok_and(|v| v == "inline") {
        return None;
    }
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    var("ISC_CACHE_DIR")
        .or_else(|| var("XDG_CACHE_HOME").map(|d| d.join("isocron")))
        .or_else(|| if cfg!(windows) { var("LOCALAPPDATA").map(|d| d.join("isocron").join("cache")) } else { var("HOME").map(|d| d.join(".cache").join("isocron")) })
}

/// What a module compiled once depends on, in a word: this compiler (its
/// file: a compiler built again is another one), its version, the target
/// and the options of the code generator.
fn pre_key(codegen: &isc_codegen::Options) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let meta = std::fs::metadata(&exe).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let native = matches!(codegen.isa, isc_codegen::Isa::Native);
    let word = |text: &str| text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let text = format!(
        "{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}|{}|{}|{}",
        env!("CARGO_PKG_VERSION"),
        exe.display(),
        meta.len(),
        modified,
        // (what a compiler built again at the same place, of the same size,
        // would still differ by)
        word(isc_types::PRELUDE),
        RUNTIME.len(),
        codegen.isa,
        if native { isc_codegen::backend::host_features() } else { String::new() },
        codegen.lanes,
        codegen.stream_bytes,
        codegen.stack_scratch,
        codegen.windows,
        codegen.msvc
    );
    // (FNV-1a on 64 bits, twice with two bases: a name, not a secret)
    let hash = |seed: u64| text.bytes().fold(seed, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    Some(format!("{:016x}{:016x}", hash(0xcbf29ce484222325), hash(0x84222325cbf29ce4)))
}

/// The module compiled once for these options (D611): the path of its
/// object and its manifest. Made at the first build that needs it, kept in
/// `dir`, read at the next ones; none (each program then compiles what it
/// reaches) when there is no such place or when it cannot be written. An
/// error of its making is an error of the compiler, not hidden.
fn pre_module(codegen: &isc_codegen::Options, dir: Option<&Path>) -> Result<Option<(PathBuf, isc_codegen::PreManifest)>, String> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    let (Some(dir), Some(key)) = (dir, pre_key(codegen)) else { return Ok(None) };
    // (a process that builds many programs reads it once, and makes it
    // once: its threads wait for the one that does)
    static KNOWN: OnceLock<Mutex<HashMap<PathBuf, isc_codegen::PreManifest>>> = OnceLock::new();
    let mut known = KNOWN.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    let obj = dir.join(format!("pre-{}.o", key));
    let list = dir.join(format!("pre-{}.txt", key));
    if let Some(m) = known.get(&obj) {
        if obj.is_file() {
            return Ok(Some((obj, m.clone())));
        }
    }
    if obj.is_file() {
        // (a list that is not one: the module is made again)
        if let Some(m) = std::fs::read_to_string(&list).ok().and_then(|text| isc_codegen::PreManifest::from_text(&text)) {
            known.insert(obj.clone(), m.clone());
            return Ok(Some((obj, m)));
        }
    }
    if std::fs::create_dir_all(dir).is_err() {
        return Ok(None);
    }
    let p = pre_program()?;
    let (ir, mut manifest) = isc_codegen::emit_pre(&p, codegen)?;
    let wasm = codegen.isa.is_wasm();
    let (windows, msvc) = (codegen.windows && !wasm, codegen.windows && codegen.msvc && !wasm);
    // written under another name, then named: a build beside this one
    // never reads a half of it (the list last: an object without its list
    // is made again)
    let part = |kind: &str| dir.join(format!("pre-{}.{}.{}.part", key, kind, std::process::id()));
    let (obj_part, list_part) = (part("o"), part("txt"));
    // (a place that cannot be written: no module)
    if std::fs::write(&list_part, "").is_err() {
        return Ok(None);
    }
    match isc_codegen::backend::compile_pre(&ir, &obj_part, codegen.isa, windows, msvc) {
        // what LLVM proved of each function, for the programs that call it
        Ok(optimized) => isc_codegen::pre_declarations(&optimized, &mut manifest),
        Err(e) => {
            let _ = std::fs::remove_file(&list_part);
            let _ = std::fs::remove_file(&obj_part);
            return Err(format!("the module of the prelude compiled once: {}", e));
        }
    }
    if std::fs::write(&list_part, manifest.to_text()).is_err() {
        let _ = std::fs::remove_file(&list_part);
        let _ = std::fs::remove_file(&obj_part);
        return Ok(None);
    }
    if std::fs::rename(&obj_part, &obj).and_then(|_| std::fs::rename(&list_part, &list)).is_err() {
        let _ = std::fs::remove_file(&list_part);
        let _ = std::fs::remove_file(&obj_part);
        return Ok(None);
    }
    // the modules of other compilers made a week ago or more: those of
    // compilers that are gone, mostly (one still in use is made again)
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > 7 * 86400);
            if old && e.file_name().to_string_lossy().starts_with("pre-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    known.insert(obj.clone(), manifest.clone());
    Ok(Some((obj, manifest)))
}

#[derive(Default, Clone, Debug)]
pub struct BuildOptions {
    pub output: PathBuf,
    pub emit_llvm: Option<PathBuf>,
    pub emit_asm: Option<PathBuf>,
    /// Keep the symbols in the executable (default: stripped).
    pub debug: bool,
    /// V and target instruction set (experiments; defaults: V = 32, host CPU).
    pub codegen: isc_codegen::Options,
    /// The libraries of the `extern` functions (`--link`, D125): a name
    /// (`-lname`) or the path of a library or an object file.
    pub link: Vec<String>,
    /// Linked with glibc under Linux even without C functions (the tests
    /// under Valgrind, which sees the blocks of glibc's allocator, D289).
    pub glibc: bool,
    /// The icon of a program of Windows (`--icon`, a file `.ico`, D677):
    /// its resources, shown by the explorer, loaded by its windows.
    pub icon: Option<PathBuf>,
}

/// Whether a program for Linux is linked with glibc (D289): when it
/// declares C functions or is given libraries (their code needs the C
/// library), when it is built to run with glibc's allocator
/// (`ISC_ALLOC=glibc` at its build, the second run of the tests) or by a C
/// compiler (`ISC_CC`), or when asked; otherwise it is a static program
/// without a C library.
fn with_glibc(p: &isc_ir::Program, opts: &BuildOptions) -> bool {
    // TLS: the library of the system loaded at run time (D343)
    p.sys_paths[0].iter().any(|(op, _, _)| op.is_tls())
        || !p.externs.is_empty()
        || !opts.link.is_empty()
        || opts.glibc
        || std::env::var("ISC_ALLOC").map(|v| v == "glibc").unwrap_or(false)
        || std::env::var("ISC_CC").is_ok()
}

/// A program for Windows linked with MinGW's C runtime (D541): one that
/// declares C functions or links libraries, whose C code may need it.
fn windows_c_runtime(p: &isc_ir::Program, opts: &BuildOptions) -> bool {
    !p.externs.is_empty() || !opts.link.is_empty()
}

/// What MinGW's start files gave a program for Windows, for one that starts
/// without them (D541): `__main`, which LLVM calls at the start of `main`
/// for MinGW (there, the constructors of C, here none), `_Unwind_Resume`,
/// which the precompiled `alloc` of Rust refers to and never calls (the
/// runtime does not unwind; there, `libgcc_eh`'s), and the directory
/// of the thread-local storage that the loader of Windows reads
/// (`_tls_used`, its data from `_tls_start` to `_tls_end`, the variables of
/// the generated code between them; no callback), as `tlssup.c` of
/// MinGW-w64.
const WINDOWS_START_IR: &str = r#"
define void @__main() {
  ret void
}
define void @_Unwind_Resume(ptr %e) noreturn nounwind {
  call void asm sideeffect "ud2", ""()
  unreachable
}
@_tls_index = global i32 0
@_tls_start = global i8 0, section ".tls"
@_tls_end = global i8 0, section ".tls$ZZZ"
@__xl_z = constant ptr null, section ".CRT$XLZ"
@_tls_used = constant { ptr, ptr, ptr, ptr, i32, i32 } { ptr @_tls_start, ptr @_tls_end, ptr @_tls_index, ptr @__xl_z, i32 0, i32 0 }, section ".rdata$T"
@llvm.used = appending global [1 x ptr] [ptr @_tls_used], section "llvm.metadata"
"#;

/// The remainders of floats (`%` of `f64` and `f32`: `frem` of LLVM, a call
/// of `fmod` and `fmodf` on Windows) for a program without a C library
/// (D664): exact, as C's. `|x|` above `|y|` (the cases of NaN, of a
/// division by zero, of an infinite `x` and of `|x| <= |y|` first): the
/// significands `mx` and `my` (that of a subnormal with an exponent of 1,
/// the value of each `m * 2^(e - 1075)`), the remainder of `mx * 2^(ex -
/// ey)` by `my` taken 11 bits at a time (below `my`, below `2^53`: a
/// remainder shifted by 11 below `2^64`), then given the scale of `y`
/// (exact: a multiple of `2^-1074` below `2^53` of them) and the sign of
/// `x`. The same for `f32` (24 bits, 8 at a time, `2^-149`).
const FMOD_IR: &str = r#"
define double @fmod(double %x, double %y) nounwind {
entry:
  %ux = bitcast double %x to i64
  %uy = bitcast double %y to i64
  %ex.s = lshr i64 %ux, 52
  %ex = and i64 %ex.s, 2047
  %ey.s = lshr i64 %uy, 52
  %ey = and i64 %ey.s, 2047
  %ax = shl i64 %ux, 1
  %ay = shl i64 %uy, 1
  %yzero = icmp eq i64 %ay, 0
  %ynan = fcmp uno double %y, %y
  %xinf = icmp eq i64 %ex, 2047
  %bad.a = or i1 %yzero, %ynan
  %bad = or i1 %bad.a, %xinf
  br i1 %bad, label %nan, label %ok
nan:
  %p = fmul double %x, %y
  %q = fdiv double %p, %p
  ret double %q
ok:
  %le = icmp ule i64 %ax, %ay
  br i1 %le, label %small, label %work
small:
  %eq = icmp eq i64 %ax, %ay
  %sx0 = and i64 %ux, -9223372036854775808
  %z = bitcast i64 %sx0 to double
  %r.small = select i1 %eq, double %z, double %x
  ret double %r.small
work:
  %mx.f = and i64 %ux, 4503599627370495
  %my.f = and i64 %uy, 4503599627370495
  %xsub = icmp eq i64 %ex, 0
  %ysub = icmp eq i64 %ey, 0
  %mx.n = or i64 %mx.f, 4503599627370496
  %my.n = or i64 %my.f, 4503599627370496
  %mx = select i1 %xsub, i64 %mx.f, i64 %mx.n
  %my = select i1 %ysub, i64 %my.f, i64 %my.n
  %ex1 = select i1 %xsub, i64 1, i64 %ex
  %ey1 = select i1 %ysub, i64 1, i64 %ey
  %r0 = urem i64 %mx, %my
  %d0 = sub i64 %ex1, %ey1
  br label %loop
loop:
  %r = phi i64 [ %r0, %work ], [ %rn, %step ]
  %d = phi i64 [ %d0, %work ], [ %dn, %step ]
  %more = icmp sgt i64 %d, 0
  br i1 %more, label %step, label %done
step:
  %few = icmp slt i64 %d, 11
  %k = select i1 %few, i64 %d, i64 11
  %rs = shl i64 %r, %k
  %rn = urem i64 %rs, %my
  %dn = sub i64 %d, %k
  br label %loop
done:
  %rf = uitofp i64 %r to double
  %big = icmp uge i64 %ey1, 53
  %e.n = sub i64 %ey1, 52
  %s.n = shl i64 %e.n, 52
  %e.s = sub i64 %ey1, 1
  %s.s = shl i64 1, %e.s
  %sbits = select i1 %big, i64 %s.n, i64 %s.s
  %scale = bitcast i64 %sbits to double
  %m = fmul double %rf, %scale
  %mb = bitcast double %m to i64
  %sx = and i64 %ux, -9223372036854775808
  %rb = or i64 %mb, %sx
  %res = bitcast i64 %rb to double
  ret double %res
}
define float @fmodf(float %x, float %y) nounwind {
entry:
  %ux = bitcast float %x to i32
  %uy = bitcast float %y to i32
  %ex.s = lshr i32 %ux, 23
  %ex = and i32 %ex.s, 255
  %ey.s = lshr i32 %uy, 23
  %ey = and i32 %ey.s, 255
  %ax = shl i32 %ux, 1
  %ay = shl i32 %uy, 1
  %yzero = icmp eq i32 %ay, 0
  %ynan = fcmp uno float %y, %y
  %xinf = icmp eq i32 %ex, 255
  %bad.a = or i1 %yzero, %ynan
  %bad = or i1 %bad.a, %xinf
  br i1 %bad, label %nan, label %ok
nan:
  %p = fmul float %x, %y
  %q = fdiv float %p, %p
  ret float %q
ok:
  %le = icmp ule i32 %ax, %ay
  br i1 %le, label %small, label %work
small:
  %eq = icmp eq i32 %ax, %ay
  %sx0 = and i32 %ux, -2147483648
  %z = bitcast i32 %sx0 to float
  %r.small = select i1 %eq, float %z, float %x
  ret float %r.small
work:
  %mx.f = and i32 %ux, 8388607
  %my.f = and i32 %uy, 8388607
  %xsub = icmp eq i32 %ex, 0
  %ysub = icmp eq i32 %ey, 0
  %mx.n = or i32 %mx.f, 8388608
  %my.n = or i32 %my.f, 8388608
  %mx = select i1 %xsub, i32 %mx.f, i32 %mx.n
  %my = select i1 %ysub, i32 %my.f, i32 %my.n
  %ex1 = select i1 %xsub, i32 1, i32 %ex
  %ey1 = select i1 %ysub, i32 1, i32 %ey
  %r0 = urem i32 %mx, %my
  %d0 = sub i32 %ex1, %ey1
  br label %loop
loop:
  %r = phi i32 [ %r0, %work ], [ %rn, %step ]
  %d = phi i32 [ %d0, %work ], [ %dn, %step ]
  %more = icmp sgt i32 %d, 0
  br i1 %more, label %step, label %done
step:
  %few = icmp slt i32 %d, 8
  %k = select i1 %few, i32 %d, i32 8
  %rs = shl i32 %r, %k
  %rn = urem i32 %rs, %my
  %dn = sub i32 %d, %k
  br label %loop
done:
  %rf = uitofp i32 %r to float
  %big = icmp uge i32 %ey1, 24
  %e.n = sub i32 %ey1, 23
  %s.n = shl i32 %e.n, 23
  %e.s = sub i32 %ey1, 1
  %s.s = shl i32 1, %e.s
  %sbits = select i1 %big, i32 %s.n, i32 %s.s
  %scale = bitcast i32 %sbits to float
  %m = fmul float %rf, %scale
  %mb = bitcast float %m to i32
  %sx = and i32 %ux, -2147483648
  %rb = or i32 %mb, %sx
  %res = bitcast i32 %rb to float
  ret float %res
}
"#;

/// `WINDOWS_START_IR` for Microsoft's ABI (D542): the directory of the
/// thread-local storage; `_fltused`, which the objects that use floats
/// refer to; `__chkstk`, which a function whose frame passes a page calls
/// first (the size in `rax`: each page of the frame touched from the top,
/// no register changed; the loop of `chkstk.S` of LLVM's compiler-rt); and
/// `__CxxFrameHandler3`, the routine of the tables of unwinding of the
/// precompiled `core` of Rust, never called (nothing unwinds: it lets the
/// search go on, 1).
const WINDOWS_MSVC_START_IR: &str = r#"
@_fltused = global i32 0
@_tls_index = global i32 0
@_tls_start = global i8 0, section ".tls"
@_tls_end = global i8 0, section ".tls$ZZZ"
@__xl_z = constant ptr null, section ".CRT$XLZ"
@_tls_used = constant { ptr, ptr, ptr, ptr, i32, i32 } { ptr @_tls_start, ptr @_tls_end, ptr @_tls_index, ptr @__xl_z, i32 0, i32 0 }, section ".rdata$T"
@llvm.used = appending global [1 x ptr] [ptr @_tls_used], section "llvm.metadata"
define i32 @__CxxFrameHandler3(ptr %a, ptr %b, ptr %c, ptr %d) {
  ret i32 1
}
module asm ".text"
module asm ".globl __chkstk"
module asm "__chkstk:"
module asm "  push %rcx"
module asm "  push %rax"
module asm "  cmp $0x1000, %rax"
module asm "  lea 24(%rsp), %rcx"
module asm "  jb 1f"
module asm "2:"
module asm "  sub $0x1000, %rcx"
module asm "  test %rcx, (%rcx)"
module asm "  sub $0x1000, %rax"
module asm "  cmp $0x1000, %rax"
module asm "  ja 2b"
module asm "1:"
module asm "  sub %rax, %rcx"
module asm "  test %rcx, (%rcx)"
module asm "  pop %rax"
module asm "  pop %rcx"
module asm "  ret"
"#;

/// The start of a program for WASI without wasi-libc (D543): the command's
/// `_start` calls that of the runtime, which ends the process.
const WASI_START_IR: &str = r#"
declare void @isc_wasi_start()
define void @_start() {
  call void @isc_wasi_start()
  unreachable
}
"#;

/// The start of a thread of wasi-threads without wasi-libc (D543): the
/// engine calls `wasi_thread_start(tid, start)` in the new thread, whose
/// stack pointer is that of the module's start; it is set from the first
/// word of `start` (the top of the stack the runtime made for it) before
/// any code that uses the stack, in assembly (a global of WebAssembly,
/// as `wasi_thread_start.s` of wasi-libc), then the runtime's function of
/// the thread runs. And the size and alignment of the thread-local
/// storage, which only the intrinsics of LLVM give.
const WASI_THREADS_IR: &str = r#"
declare i32 @llvm.wasm.tls.size.i32()
declare i32 @llvm.wasm.tls.align.i32()
define i32 @isc_wasm_tls_size() {
  %s = call i32 @llvm.wasm.tls.size.i32()
  ret i32 %s
}
define i32 @isc_wasm_tls_align() {
  %a = call i32 @llvm.wasm.tls.align.i32()
  ret i32 %a
}
module asm ".globaltype __stack_pointer, i32"
module asm ".functype isc_wasi_thread (i32, i32) -> ()"
module asm ".section .text.wasi_thread_start,\22\22,@"
module asm ".globl wasi_thread_start"
module asm ".type wasi_thread_start,@function"
module asm "wasi_thread_start:"
module asm ".functype wasi_thread_start (i32, i32) -> ()"
module asm "local.get 1"
module asm "i32.load 0"
module asm "global.set __stack_pointer"
module asm "local.get 0"
module asm "local.get 1"
module asm "call isc_wasi_thread"
module asm "end_function"
"#;

/// Compiles the IR to a native executable.
pub fn build(p: &isc_ir::Program, opts: &BuildOptions) -> Result<(), String> {
    build_in(p, opts, pre_dir().as_deref())
}

/// `build`, the module of the prelude compiled once (D611) kept in `cache`;
/// none: every function the program reaches is compiled in it.
pub fn build_in(p: &isc_ir::Program, opts: &BuildOptions, cache: Option<&Path>) -> Result<(), String> {
    // a primitive of the system that the target lacks (D324)
    let reached = |path: &[String]| path.iter().map(|n| format!("`{}`", n)).collect::<Vec<_>>().join(" -> ");
    if opts.codegen.isa.is_wasm() {
        if let Some((op, path, at)) = p.sys_paths[2].iter().find(|(op, _, _)| !op.on_wasi()) {
            let why = if op.is_unix() { "the module `unix` is Linux only" } else { "no sockets" };
            return Err(format!("{}:{}: the target WebAssembly (WASI preview 1) has no `{}` ({}): reached by {}", at.line, at.col, op.name(), why, reached(path)));
        }
    } else if opts.codegen.windows {
        // the module `unix` (D632)
        if let Some((op, path, at)) = p.sys_paths[1].iter().find(|(op, _, _)| !op.on_windows()) {
            return Err(format!("{}:{}: the target Windows has no `{}` (the module `unix` is Linux only): reached by {}", at.line, at.col, op.name(), reached(path)));
        }
    } else if let Some((op, path, at)) = p.sys_paths[0].iter().find(|(op, _, _)| !op.on_linux()) {
        // the module `win32` (D636)
        return Err(format!("{}:{}: the target Linux has no `{}` (the module `win32` is Windows only): reached by {}", at.line, at.col, op.name(), reached(path)));
    }
    // the functions of the prelude compiled once (D611): the program
    // declares them, and is linked with their module
    let pre = pre_module(&opts.codegen, cache)?;
    let t0 = std::time::Instant::now();
    let (mut ir, using) = on_big_stack(|| match &pre {
        Some((_, manifest)) => isc_codegen::emit_using(p, &opts.codegen, manifest),
        None => isc_codegen::emit_with(p, &opts.codegen).map(|ir| (ir, false)),
    })?;
    if isc_codegen::timing() {
        isc_codegen::phase_time(&format!("IR of LLVM made ({} lines)", ir.lines().count()), t0);
    }
    let pre = pre.as_ref().filter(|_| using).map(|(o, _)| o.as_path());
    // a program for Windows starts without a C library unless it calls C
    // (D541): what MinGW's start files gave it then comes with its code
    let own_start = opts.codegen.windows && !opts.codegen.isa.is_wasm() && !windows_c_runtime(p, opts);
    let msvc = opts.codegen.windows && opts.codegen.msvc && !opts.codegen.isa.is_wasm();
    if own_start {
        ir.push_str(if msvc { WINDOWS_MSVC_START_IR } else { WINDOWS_START_IR });
        ir.push_str(FMOD_IR);
    }
    // and a program for WASI without wasi-libc unless it calls C (D543)
    let wasi_alone = opts.codegen.isa.is_wasm() && p.externs.is_empty() && opts.link.is_empty();
    if wasi_alone {
        ir.push_str(WASI_START_IR);
    }
    // the threads are the runtime's under wasi-libc's start too: its
    // `wasi_thread_start` is not linked (the module's comes first)
    if opts.codegen.isa == isc_codegen::Isa::Wasm32Threads {
        ir.push_str(WASI_THREADS_IR);
    }
    if let Some(f) = &opts.emit_llvm {
        std::fs::write(f, &ir).map_err(|e| format!("cannot write `{}`: {}", f.display(), e))?;
    }
    let isa = opts.codegen.isa;
    let wasm = matches!(isa, isc_codegen::Isa::Wasm32 | isc_codegen::Isa::Wasm32Threads);
    let threads = isa == isc_codegen::Isa::Wasm32Threads;
    // (WebAssembly from an iscc on Windows too)
    let windows = opts.codegen.windows && !wasm;
    let obj = opts.output.with_extension("o");
    // (a large program: its machine code in parts made at once, D711)
    let parts = isc_codegen::backend::compile_parts(&ir, &obj, opts.emit_asm.as_deref(), opts.codegen.isa, windows, msvc)?;
    let objs: Vec<PathBuf> = std::iter::once(obj.clone()).chain(parts.iter().cloned()).collect();
    let remove_objs = || {
        for o in &objs {
            let _ = std::fs::remove_file(o);
        }
    };
    // the embedded runtime, written next to the object file for the linker
    // (an iscc on Windows: its own runtimes are those of Windows, for the
    // levels of its processor below, D382; RUNTIME_WINDOWS, the base level,
    // for an iscc that builds for Windows from elsewhere)
    let (var, bytes, triple) = if msvc {
        ("ISC_RUNTIME_MSVC", RUNTIME_MSVC, "x86_64-pc-windows-msvc")
    } else if windows && !cfg!(windows) {
        ("ISC_RUNTIME_WINDOWS", RUNTIME_WINDOWS, "x86_64-pc-windows-gnu")
    } else if threads {
        ("ISC_RUNTIME_WASM_THREADS", RUNTIME_WASM_THREADS, "wasm32-wasip1-threads")
    } else if wasm {
        ("ISC_RUNTIME_WASM", RUNTIME_WASM, "wasm32-wasip1")
    } else if runtime_v4(isa) {
        ("ISC_RUNTIME", RUNTIME_V4, "")
    } else if runtime_v3(isa) {
        ("ISC_RUNTIME", RUNTIME_V3, "")
    } else {
        ("ISC_RUNTIME", RUNTIME, "")
    };
    let (rt, temporary) = match std::env::var(var) {
        Ok(p) => (PathBuf::from(p), false),
        Err(_) => {
            if bytes.is_empty() {
                remove_objs();
                return Err(format!(
                    "this iscc has no runtime for {}: install the Rust target (`rustup target add {}`) and build iscc again",
                    triple, triple
                ));
            }
            let f = opts.output.with_extension("rt.a");
            std::fs::write(&f, bytes).map_err(|e| format!("cannot write `{}`: {}", f.display(), e))?;
            (f, true)
        }
    };
    // the icon of a program of Windows (D677): its resources in an object
    // of their own, next to the other
    let res = match (&opts.icon, windows) {
        (Some(ico), true) => {
            let bytes = std::fs::read(ico).map_err(|e| format!("cannot read the icon `{}`: {}", ico.display(), e))?;
            let o = icon::icon_object(&bytes).map_err(|e| format!("{}: {}", ico.display(), e))?;
            let f = opts.output.with_extension("icon.o");
            std::fs::write(&f, o).map_err(|e| format!("cannot write `{}`: {}", f.display(), e))?;
            Some(f)
        }
        (Some(_), false) => return Err("`--icon` gives its icon to a program of Windows: build it for Windows (`--target x86_64-windows`)".into()),
        _ => None,
    };
    let linked = if msvc {
        link_windows_msvc(&objs, pre, res.as_deref(), &rt, &opts.output, opts.debug, &opts.link, own_start, opts.codegen.windows_gui)
    } else if windows {
        link_windows(&objs, pre, res.as_deref(), &rt, &opts.output, opts.debug, &opts.link, own_start, opts.codegen.windows_gui)
    } else if wasm {
        link_wasm(&objs, pre, &rt, &opts.output, opts.debug, triple, threads, &opts.link, wasi_alone)
    } else if !with_glibc(p, opts) {
        link_linux_static(&objs, pre, &rt, &opts.output, opts.debug)
    } else {
        link(&objs, pre, &rt, &opts.output, opts.debug, &opts.link)
    };
    remove_objs();
    if let Some(f) = &res {
        let _ = std::fs::remove_file(f);
    }
    if temporary {
        let _ = std::fs::remove_file(&rt);
    }
    linked
}

/// The runtime of compiled programs (`crates/isc-runtime`), built by
/// `build.rs` and embedded in `iscc`. `$ISC_RUNTIME` may name another
/// `libisc_runtime.a`.
const RUNTIME: &[u8] = include_bytes!(env!("ISC_RUNTIME_LIB"));

/// The same runtime built for x86-64-v3 (AVX2, BMI2, FMA, D188); the one
/// above when the host is not an x86-64.
const RUNTIME_V3: &[u8] = include_bytes!(env!("ISC_RUNTIME_V3_LIB"));

/// The same runtime built for x86-64-v4 (AVX-512, D241); the one above when
/// it could not be built.
const RUNTIME_V4: &[u8] = include_bytes!(env!("ISC_RUNTIME_V4_LIB"));

/// The runtime for x86-64-v4 when the target has its instructions: `native`
/// and `avx512` on a host with AVX-512 F, BW, CD, DQ and VL (not `avx2`: the
/// tests under valgrind, which has no AVX-512, ask for it, D241).
pub fn runtime_v4(isa: isc_codegen::Isa) -> bool {
    use isc_codegen::Isa;
    if !matches!(isa, Isa::Native | Isa::Avx512) || !runtime_v3(isa) {
        return false;
    }
    let host = isc_codegen::backend::host_features();
    let has = |f: &str| host.split(',').any(|x| x == f);
    ["+avx512f", "+avx512bw", "+avx512cd", "+avx512dq", "+avx512vl"].iter().all(|f| has(f))
}

/// The runtime for x86-64-v3 when the target has its instructions: `avx2`
/// and `avx512` are the host's CPU, and so is `native` (D188).
pub fn runtime_v3(isa: isc_codegen::Isa) -> bool {
    use isc_codegen::Isa;
    if !matches!(isa, Isa::Native | Isa::Avx2 | Isa::Avx512) || !cfg!(target_arch = "x86_64") {
        return false;
    }
    let host = isc_codegen::backend::host_features();
    let has = |f: &str| host.split(',').any(|x| x == f);
    ["+avx", "+avx2", "+bmi", "+bmi2", "+fma", "+lzcnt", "+movbe", "+f16c", "+popcnt", "+sse4.2", "+ssse3"].iter().all(|f| has(f))
}

/// The same runtime for WebAssembly (`wasm32-wasip1`); empty when the Rust
/// target was not installed when `iscc` was built. `$ISC_RUNTIME_WASM` may
/// name another one.
const RUNTIME_WASM: &[u8] = include_bytes!(env!("ISC_RUNTIME_WASM_LIB"));

/// The same runtime with threads (`wasm32-wasip1-threads`).
const RUNTIME_WASM_THREADS: &[u8] = include_bytes!(env!("ISC_RUNTIME_WASM_THREADS_LIB"));

/// The same runtime for Windows (`x86_64-pc-windows-gnu`, D246); empty when
/// the Rust target was not installed when `iscc` was built.
const RUNTIME_WINDOWS: &[u8] = include_bytes!(env!("ISC_RUNTIME_WINDOWS_LIB"));
const RUNTIME_MSVC: &[u8] = include_bytes!(env!("ISC_RUNTIME_MSVC_LIB"));

/// The files of MinGW-w64 the linker needs for Windows (D246), under a
/// prefix like `/usr` (`x86_64-w64-mingw32/lib` and
/// `lib/gcc/x86_64-w64-mingw32/<version>`): `$ISC_MINGW_DIR`, else `/usr`.
fn mingw_dirs() -> Result<(PathBuf, PathBuf), String> {
    let root = PathBuf::from(std::env::var("ISC_MINGW_DIR").unwrap_or_else(|_| "/usr".into()));
    let lib = root.join("x86_64-w64-mingw32/lib");
    if !lib.join("crt2.o").is_file() {
        return Err(format!("no MinGW-w64 in `{}` (crt2.o): install it (Debian: mingw-w64-x86-64-dev, gcc-mingw-w64-x86-64-posix) or set ISC_MINGW_DIR", lib.display()));
    }
    let gcc_root = root.join("lib/gcc/x86_64-w64-mingw32");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&gcc_root)
        .map_err(|e| format!("cannot read `{}`: {}", gcc_root.display(), e))?
        .filter_map(|d| d.ok())
        .map(|d| d.path())
        .filter(|p| p.join("libgcc.a").is_file())
        .collect();
    // the threads of POSIX or of Win32: the runtime uses neither, the
    // POSIX one first
    versions.sort_by_key(|p| (!p.to_string_lossy().ends_with("posix"), p.clone()));
    let gcc = versions.into_iter().next().ok_or_else(|| format!("no libgcc.a under `{}`", gcc_root.display()))?;
    Ok((lib, gcc))
}

// The files of MinGW-w64 embedded when iscc was built (build.rs, D247),
// the start files of glibc and the C library of WASI (D248).
include!(concat!(env!("OUT_DIR"), "/mingw_files.rs"));
include!(concat!(env!("OUT_DIR"), "/link_files.rs"));

/// The linker of Windows programs (D247), and whether it needs `-flavor
/// gnu` (`lld`, `rust-lld`): `$ISC_LLD`; else the `rust-lld` of Rust when
/// there is one (iscc on Linux); else `ld.lld` of LLVM, in the `PATH` or in
/// `C:\Program Files\LLVM\bin` (iscc on Windows: the LLVM it uses).
fn windows_linker() -> Result<(PathBuf, bool), String> {
    let flavor = |p: &Path| matches!(p.file_stem().and_then(|s| s.to_str()), Some("lld" | "rust-lld"));
    if let Ok(p) = std::env::var("ISC_LLD") {
        let p = PathBuf::from(p);
        let f = flavor(&p);
        return Ok((p, f));
    }
    if let Ok(sysroot) = rust_sysroot() {
        let rustlib = sysroot.join("lib/rustlib");
        if let Some(p) = std::fs::read_dir(&rustlib).ok().into_iter().flatten().filter_map(|d| d.ok()).map(|d| d.path().join("bin").join(if cfg!(windows) { "rust-lld.exe" } else { "rust-lld" })).find(|p| p.is_file()) {
            return Ok((p, true));
        }
    }
    let exe = if cfg!(windows) { "ld.lld.exe" } else { "ld.lld" };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(windows) {
        dirs.push(PathBuf::from("C:\\Program Files\\LLVM\\bin"));
    }
    dirs.into_iter()
        .map(|d| d.join(exe))
        .find(|p| p.is_file())
        .map(|p| (p, false))
        .ok_or_else(|| "no linker for Windows: install LLVM 21 (its ld.lld), or set ISC_LLD".to_string())
}

/// Writes `files` into the new directory `dir`, for the linker.
fn write_files(dir: &Path, files: &[(&str, &[u8])]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make `{}`: {}", dir.display(), e))?;
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).map_err(|e| format!("cannot write `{}`: {}", dir.join(name).display(), e))?;
    }
    Ok(())
}

/// Runs a linker on `args`: LLD in the process when iscc has it (D248, its
/// flavor given by `argv0`), else `external` (the program, and whether it
/// needs `-flavor flavor`).
fn run_linker(argv0: &str, flavor: &str, args: Vec<std::ffi::OsString>, external: &dyn Fn() -> Result<(PathBuf, bool), String>) -> Result<(), String> {
    if isc_codegen::lld::available() {
        let mut all = vec![std::ffi::OsString::from(argv0)];
        all.extend(args);
        return isc_codegen::lld::link(&all);
    }
    let (prog, needs_flavor) = external()?;
    let mut cmd = std::process::Command::new(&prog);
    if needs_flavor {
        cmd.args(["-flavor", flavor]);
    }
    let status = cmd.args(&args).status().map_err(|e| format!("cannot run the linker `{}`: {}", prog.display(), e))?;
    if !status.success() {
        return Err(format!("the linker `{}` failed ({})", prog.display(), status));
    }
    Ok(())
}

/// The LLD of the Rust toolchain (`rust-lld`, which needs `-flavor`), for an
/// iscc without LLD in it (a build of development).
fn rust_lld() -> Result<(PathBuf, bool), String> {
    let rustlib = rust_sysroot()?.join("lib/rustlib");
    let lld = std::fs::read_dir(&rustlib)
        .map_err(|e| format!("cannot read `{}`: {}", rustlib.display(), e))?
        .filter_map(|d| d.ok())
        .map(|d| d.path().join("bin/rust-lld"))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("no `rust-lld` under `{}`", rustlib.display()))?;
    Ok((lld, true))
}

/// The path or `-lname` of a library given by `--link`.
fn lib_arg(l: &str) -> std::ffi::OsString {
    if l.contains('/') || l.contains('\\') || l.ends_with(".a") || l.ends_with(".o") || l.ends_with(".lib") || l.ends_with(".so") || l.contains(".so.") {
        l.into()
    } else {
        format!("-l{}", l).into()
    }
}

/// The subsystem of a program for Windows (D640): `windows` for one
/// started without a console (`--subsystem windows`), `console` otherwise.
fn subsystem(gui: bool) -> &'static str {
    if gui {
        "windows"
    } else {
        "console"
    }
}

/// Links a program for Windows as the linker of MinGW (`-m i386pep`): the
/// start files and the libraries of MinGW-w64 (`msvcrt`, `kernel32`,
/// `synchronization` for `WaitOnAddress`, `ws2_32` for the sockets of
/// `net`, D339, `secur32`, `crypt32` and `ncrypt` for SChannel, D343: only
/// the functions a program calls are imported), those embedded in iscc (written
/// next to the program for the linker), else those of `$ISC_MINGW_DIR`; a
/// console executable whose main thread has a stack of 8 MiB, as on Linux.
/// The linker: LLD in iscc (D248), else `windows_linker`.
fn link_windows(obj: &[PathBuf], pre: Option<&Path>, res: Option<&Path>, rt: &Path, out: &Path, debug: bool, libs: &[String], own_start: bool, gui: bool) -> Result<(), String> {
    if own_start {
        return link_windows_alone(obj, pre, res, rt, out, debug, gui);
    }
    let tmp = out.with_extension("mingw");
    let (lib, gcc) = if MINGW_FILES.is_empty() {
        mingw_dirs()?
    } else {
        write_files(&tmp, MINGW_FILES)?;
        (tmp.clone(), tmp.clone())
    };
    let mut a: Vec<std::ffi::OsString> = ["-m", "i386pep", "--subsystem", subsystem(gui), "--stack", "8388608", "--gc-sections", "-o"].iter().map(|x| x.into()).collect();
    a.push(out.into());
    a.push(lib.join("crt2.o").into());
    a.push(gcc.join("crtbegin.o").into());
    a.extend(obj.iter().map(|o| o.into()));
    a.extend(pre.map(|p| p.into()));
    a.extend(res.map(|p| p.into()));
    a.extend(libs.iter().map(|l| lib_arg(l)));
    a.push(rt.into());
    a.extend(["-L".into(), lib.clone().into(), "-L".into(), gcc.clone().into(), "--start-group".into()]);
    for l in ["mingw32", "gcc", "gcc_eh", "mingwex", "msvcrt", "moldname", "kernel32", "synchronization", "ws2_32", "secur32", "crypt32", "ncrypt", "user32", "gdi32"] {
        a.push(format!("-l{}", l).into());
    }
    a.push("--end-group".into());
    a.push(gcc.join("crtend.o").into());
    if !debug {
        a.push("-s".into());
    }
    let r = run_linker("ld.lld", "gnu", a, &windows_linker);
    if !MINGW_FILES.is_empty() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    r
}

/// Links a program for Windows that starts without a C library (D541): its
/// entry `isc_win_start` of the runtime, `kernel32` and the synchronization
/// API set only (their import libraries, from MinGW-w64: no code of MinGW
/// in the program); a console executable whose main thread has a stack of
/// 8 MiB.
fn link_windows_alone(obj: &[PathBuf], pre: Option<&Path>, res: Option<&Path>, rt: &Path, out: &Path, debug: bool, gui: bool) -> Result<(), String> {
    let tmp = out.with_extension("mingw");
    let lib = if MINGW_FILES.is_empty() {
        mingw_dirs()?.0
    } else {
        write_files(&tmp, MINGW_FILES)?;
        tmp.clone()
    };
    let mut a: Vec<std::ffi::OsString> = ["-m", "i386pep", "--subsystem", subsystem(gui), "--stack", "8388608", "--gc-sections", "-e", "isc_win_start", "-o"].iter().map(|x| x.into()).collect();
    a.push(out.into());
    a.extend(obj.iter().map(|o| o.into()));
    a.extend(pre.map(|p| p.into()));
    a.extend(res.map(|p| p.into()));
    a.push(rt.into());
    a.extend(["-L".into(), lib.clone().into(), "--start-group".into()]);
    // the DLLs of the network and of TLS loaded by the runtime at their
    // first use (`isc_runtime_core::winload`); `user32` and `gdi32` for the
    // module `win32` (D636: only what a program calls is imported)
    for l in ["kernel32", "synchronization", "user32", "gdi32"] {
        a.push(format!("-l{}", l).into());
    }
    a.push("--end-group".into());
    if !debug {
        a.push("-s".into());
    }
    let r = run_linker("ld.lld", "gnu", a, &windows_linker);
    if !MINGW_FILES.is_empty() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    r
}

/// Links a program for Windows with Microsoft's ABI (D542), by LLD as
/// Microsoft's `link` (`lld-link`): a console executable whose main thread
/// has a stack of 8 MiB. Without C (`own_start`), as `link_windows_alone`:
/// the entry of the runtime, `kernel32` and the synchronization API set
/// (the import libraries of MinGW-w64), no default library. With C,
/// Microsoft's C runtime, static (`libcmt`, `libvcruntime`, `libucrt`: no
/// DLL beyond those of Windows), its start calling `main`; its libraries
/// and those of the SDK found as Visual Studio's own tools find them, in
/// the directories of `LIB` (set by a Developer Command Prompt): iscc never
/// has them.
fn link_windows_msvc(obj: &[PathBuf], pre: Option<&Path>, res: Option<&Path>, rt: &Path, out: &Path, debug: bool, libs: &[String], own_start: bool, gui: bool) -> Result<(), String> {
    let mut a: Vec<std::ffi::OsString> = vec!["/nologo".into(), format!("/subsystem:{}", subsystem(gui)).into(), "/stack:8388608".into(), "/opt:ref".into(), "/machine:x64".into()];
    a.push(format!("/out:{}", out.display()).into());
    if debug {
        a.push("/debug:dwarf".into());
    }
    let tmp = out.with_extension("mingw");
    if own_start {
        let lib = if MINGW_FILES.is_empty() {
            mingw_dirs()?.0
        } else {
            write_files(&tmp, MINGW_FILES)?;
            tmp.clone()
        };
        a.extend(["/entry:isc_win_start".into(), "/nodefaultlib".into()]);
        a.extend(obj.iter().map(|o| o.into()));
        a.extend(pre.map(|p| p.into()));
        a.extend(res.map(|p| p.into()));
        a.push(rt.into());
        for l in ["kernel32", "synchronization", "user32", "gdi32"] {
            a.push(lib.join(format!("lib{}.a", l)).into());
        }
    } else {
        if std::env::var_os("LIB").map(|v| v.is_empty()).unwrap_or(true) {
            return Err("a program with C for x86_64-windows-msvc is linked with Microsoft's C runtime, which iscc does not have: build it from a Developer Command Prompt of Visual Studio, whose `LIB` names the directories of its libraries and of the Windows SDK".into());
        }
        a.extend(obj.iter().map(|o| o.into()));
        a.extend(pre.map(|p| p.into()));
        a.extend(res.map(|p| p.into()));
        for l in libs {
            a.push(if l.contains('/') || l.contains('\\') || l.ends_with(".lib") || l.ends_with(".a") || l.ends_with(".obj") { l.into() } else { format!("{}.lib", l).into() });
        }
        a.push(rt.into());
        for l in ["libcmt", "libvcruntime", "libucrt", "kernel32", "synchronization", "user32", "gdi32"] {
            a.push(format!("/defaultlib:{}", l).into());
        }
    }
    let r = run_linker("lld-link", "link", a, &windows_linker);
    if own_start && !MINGW_FILES.is_empty() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    r
}

/// The Rust sysroot, which holds the WebAssembly linker (`rust-lld`) and the
/// WASI C library of each target (`lib/rustlib/<target>/lib/self-contained`):
/// `$ISC_RUST_SYSROOT`, else `rustc --print sysroot`.
fn rust_sysroot() -> Result<PathBuf, String> {
    if let Ok(s) = std::env::var("ISC_RUST_SYSROOT") {
        return Ok(s.into());
    }
    let rustc = std::env::var("HOME").map(|h| PathBuf::from(h).join(".cargo/bin/rustc")).ok().filter(|p| p.is_file());
    let rustc = rustc.unwrap_or_else(|| "rustc".into());
    let o = std::process::Command::new(&rustc)
        .args(["--print", "sysroot"])
        .output()
        .map_err(|e| format!("cannot run `{}` to find the WebAssembly linker: {}", rustc.display(), e))?;
    Ok(String::from_utf8_lossy(&o.stdout).trim().into())
}

/// Links a WebAssembly program for WASI preview 1 (wasm-ld: LLD in iscc,
/// D248, else the `rust-lld` of Rust), the runtime and the wasi-libc of the
/// Rust target (`crt1-command.o`, `libc.a`: embedded in iscc, else those of
/// the Rust sysroot): the result is a WASI command module, run by any WASI
/// engine. With threads (wasi-threads), the memory is shared and imported,
/// and `wasi_thread_start` is exported, as the proposal requires.
#[allow(clippy::too_many_arguments)]
fn link_wasm(obj: &[PathBuf], pre: Option<&Path>, rt: &Path, out: &Path, debug: bool, triple: &str, threads: bool, libs: &[String], alone: bool) -> Result<(), String> {
    if alone {
        let mut a: Vec<std::ffi::OsString> = vec!["-o".into(), out.into()];
        a.extend(obj.iter().map(|o| o.into()));
        a.extend(pre.map(|p| p.into()));
        a.push(rt.into());
        a.extend(["--gc-sections", "-z", "stack-size=8388608"].iter().map(|x| x.into()));
        if threads {
            a.extend(["--shared-memory", "--import-memory", "--export-memory", "--max-memory=4294967296", "--export=wasi_thread_start"].iter().map(|x| x.into()));
        }
        if !debug {
            a.push("--strip-all".into());
        }
        return run_linker("wasm-ld", "wasm", a, &rust_lld);
    }
    let tag = if threads { "threads-" } else { "" };
    let embedded: Vec<(&str, &[u8])> = WASI_FILES.iter().filter(|(n, _)| n.strip_prefix(tag).map(|r| !r.starts_with("threads-") && (r == "libc.a" || r == "crt1-command.o")).unwrap_or(false)).map(|(n, b)| (n.strip_prefix(tag).unwrap(), *b)).collect();
    let tmp = out.with_extension("wasi");
    let libc_dir = if isc_codegen::lld::available() && embedded.len() == 2 {
        write_files(&tmp, &embedded)?;
        tmp.clone()
    } else {
        let d = rust_sysroot()?.join("lib/rustlib").join(triple).join("lib/self-contained");
        if !d.join("libc.a").is_file() {
            return Err(format!("no WASI C library in `{}`: rustup target add {}", d.display(), triple));
        }
        d
    };
    let mut a: Vec<std::ffi::OsString> = vec!["-o".into(), out.into(), libc_dir.join("crt1-command.o").into()];
    a.extend(obj.iter().map(|o| o.into()));
    a.extend(pre.map(|p| p.into()));
    // the libraries of the `extern` functions, then the runtime before the C
    // library: its functions of memory (`strlen`, `memcmp`, `bcmp`, D543)
    // are the only ones, as glibc's are not under Linux (D289)
    a.extend(libs.iter().map(|l| lib_arg(l)));
    a.extend([rt.into(), libc_dir.join("libc.a").into()]);
    // the stack of the main thread: 8 MiB, as on Linux (wasm-ld gives 64 KiB)
    a.extend(["--gc-sections", "-z", "stack-size=8388608"].iter().map(|x| x.into()));
    if threads {
        a.extend(["--shared-memory", "--import-memory", "--export-memory", "--max-memory=4294967296", "--export=wasi_thread_start"].iter().map(|x| x.into()));
    }
    if !debug {
        a.push("--strip-all".into());
    }
    let r = run_linker("wasm-ld", "wasm", a, &rust_lld);
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// The shared libraries of glibc of this machine, for programs linked by
/// LLD in iscc (D248): `libc.so.6`, `libm.so.6`, and `libpthread.so.0` when
/// it exists (its functions are in libc from glibc 2.34 on).
fn glibc_libraries() -> Result<Vec<PathBuf>, String> {
    let dirs = ["/lib/x86_64-linux-gnu", "/usr/lib/x86_64-linux-gnu", "/lib64", "/usr/lib64", "/usr/lib", "/lib"];
    let find = |name: &str| dirs.iter().map(|d| Path::new(d).join(name)).find(|p| p.is_file());
    let mut v = Vec::new();
    for name in ["libm.so.6", "libc.so.6"] {
        v.push(find(name).ok_or_else(|| format!("no `{}` on this machine: iscc links programs with the glibc of the system", name))?);
    }
    if let Some(p) = find("libpthread.so.0") {
        v.push(p);
    }
    Ok(v)
}

/// Links a program for Linux with LLD in iscc (D248): a position-independent
/// executable, the start files of glibc embedded in iscc, the `libc.so.6`
/// and `libm.so.6` of this machine (no development files needed): the
/// program uses the glibc of the system, as when linked by `cc`.
fn link_linux_lld(obj: &[PathBuf], pre: Option<&Path>, rt: &Path, out: &Path, debug: bool, libs: &[String]) -> Result<(), String> {
    let sys = glibc_libraries()?;
    let tmp = out.with_extension("crt");
    write_files(&tmp, GLIBC_FILES)?;
    // the functions of glibc for the threads of the runtime (D289)
    let mut a: Vec<std::ffi::OsString> = ["-pie", "-m", "elf_x86_64", "--hash-style=gnu", "--build-id", "--eh-frame-hdr", "-z", "relro", "-z", "now", "--dynamic-linker", "/lib64/ld-linux-x86-64.so.2", "--gc-sections", "--allow-shlib-undefined", "--defsym=isc_os=isc_os_glibc", "-o"].iter().map(|x| x.into()).collect();
    a.push(out.into());
    a.push(tmp.join("Scrt1.o").into());
    a.push(tmp.join("crti.o").into());
    a.extend(obj.iter().map(|o| o.into()));
    a.extend(pre.map(|p| p.into()));
    for d in ["/usr/local/lib", "/usr/lib/x86_64-linux-gnu", "/lib/x86_64-linux-gnu", "/usr/lib64", "/lib64", "/usr/lib", "/lib"] {
        if Path::new(d).is_dir() {
            a.extend(["-L".into(), d.into()]);
        }
    }
    // the libraries of the `extern` functions, then the C library, before
    // the runtime (D125)
    a.extend(libs.iter().map(|l| lib_arg(l)));
    a.push("--as-needed".into());
    a.extend(sys.iter().map(|p| p.into()));
    a.push(rt.into());
    a.extend(sys.iter().map(|p| p.into()));
    a.push("--no-as-needed".into());
    // `__libc_csu_init` and `__libc_csu_fini` of the `Scrt1.o` of a glibc
    // older than 2.34; from 2.34 on, `__libc_start_main` ignores them and
    // runs the constructors itself: they run once either way
    if tmp.join("libc_nonshared.a").is_file() {
        a.push(tmp.join("libc_nonshared.a").into());
    }
    a.push(tmp.join("crtn.o").into());
    if !debug {
        a.push("-s".into());
    }
    let r = isc_codegen::lld::link(&{
        let mut all = vec![std::ffi::OsString::from("ld.lld")];
        all.extend(a);
        all
    });
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// Links a static program for Linux without a C library (D289) with LLD in
/// iscc: position-independent (`-static -pie`: its addresses random, as a
/// program of glibc's), its entry `isc_start` of the runtime, which applies
/// its relocations and makes its thread-local storage, the functions of
/// the runtime for its threads (`isc_os_own`); nothing else than its object
/// and the runtime.
fn link_linux_static(obj: &[PathBuf], pre: Option<&Path>, rt: &Path, out: &Path, debug: bool) -> Result<(), String> {
    let mut a: Vec<std::ffi::OsString> = [
        "-static",
        "-pie",
        "--no-dynamic-linker",
        "-m",
        "elf_x86_64",
        "--build-id",
        "--eh-frame-hdr",
        "-z",
        "relro",
        "-z",
        "now",
        "-z",
        "text",
        "-z",
        "noexecstack",
        "--gc-sections",
        "-e",
        "isc_start",
        "--defsym=isc_os=isc_os_own",
        "-o",
    ]
    .iter()
    .map(|x| x.into())
    .collect();
    a.push(out.into());
    a.extend(obj.iter().map(|o| o.into()));
    a.extend(pre.map(|p| p.into()));
    a.push(rt.into());
    if !debug {
        a.push("-s".into());
    }
    // more arguments for the linker, for the measures (D772: `ISC_LINK_ARGS=
    // --shuffle-sections=.text*=7` puts the functions of the program and of
    // the runtime in another order, one place of the code among all)
    if let Ok(more) = std::env::var("ISC_LINK_ARGS") {
        a.extend(more.split_whitespace().map(|x| x.into()));
    }
    run_linker("ld.lld", "gnu", a, &rust_lld)?;
    let bytes = std::fs::read(out).map_err(|e| format!("cannot read `{}`: {}", out.display(), e))?;
    check_static_relocations(&bytes).map(|_| ()).map_err(|e| format!("`{}`: {} (a fault of iscc)", out.display(), e))
}

/// Links the object `obj` (made from LLVM IR, with a `main`) with the
/// runtime as a static program for Linux (D546): for the tests of the
/// runtime itself, whose faults (a block freed twice, a byte written past
/// its end) no program of Isocron can make.
pub fn link_static_object(obj: &Path, out: &Path) -> Result<(), String> {
    let rt = out.with_extension("rt.a");
    std::fs::write(&rt, RUNTIME).map_err(|e| format!("cannot write `{}`: {}", rt.display(), e))?;
    let r = link_linux_static(&[obj.to_path_buf()], None, &rt, out, false);
    let _ = std::fs::remove_file(&rt);
    r
}

/// The relocations of a static program for Linux, read as its start
/// (`isc_start`) reads them (D545): the table `DT_RELA` of its dynamic
/// segment, each entry `R_X86_64_RELATIVE` (8), the only kind it applies;
/// no table of another kind (`DT_RELR`, `DT_REL`, `DT_JMPREL`) and no
/// library needed (`DT_NEEDED`), which it would skip without a word. The
/// count of relocations and the place of their table in the file, or what
/// is wrong.
pub fn check_static_relocations(elf: &[u8]) -> Result<(usize, usize), String> {
    let u16_at = |at: usize| elf.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or("a truncated ELF file");
    let u32_at = |at: usize| elf.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as u64).ok_or("a truncated ELF file");
    let u64_at = |at: usize| elf.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).ok_or("a truncated ELF file");
    if elf.get(..4) != Some(b"\x7fELF") || elf.get(4) != Some(&2) {
        return Err("not an ELF file of 64 bits".into());
    }
    let (phoff, phentsize, phnum) = (u64_at(0x20)? as usize, u16_at(0x36)?, u16_at(0x38)?);
    // the segments: those loaded (to read addresses), the dynamic one
    let mut loads = Vec::new();
    let mut dynamic = None;
    for i in 0..phnum {
        let h = phoff + i * phentsize;
        let (kind, offset, vaddr, filesz) = (u32_at(h)?, u64_at(h + 8)?, u64_at(h + 16)?, u64_at(h + 32)?);
        match kind {
            1 => loads.push((vaddr, offset, filesz)),
            2 => dynamic = Some((offset as usize, filesz as usize)),
            _ => {}
        }
    }
    let Some((dyn_at, dyn_size)) = dynamic else { return Ok((0, 0)) };
    let (mut rela, mut relasz) = (None, 0u64);
    for k in 0..dyn_size / 16 {
        let (tag, val) = (u64_at(dyn_at + 16 * k)?, u64_at(dyn_at + 16 * k + 8)?);
        match tag {
            0 => break,
            7 => rela = Some(val),
            8 => relasz = val,
            1 => return Err("the static program needs a library (DT_NEEDED)".into()),
            17 | 23 | 36 => return Err(format!("the static program has a table of relocations its start does not read (dynamic tag {})", tag)),
            _ => {}
        }
    }
    let Some(rela) = rela else { return Ok((0, 0)) };
    let at = loads
        .iter()
        .find(|(vaddr, _, filesz)| rela >= *vaddr && rela + relasz <= vaddr + filesz)
        .map(|(vaddr, offset, _)| (rela - vaddr + offset) as usize)
        .ok_or("the table of relocations is outside the segments loaded")?;
    let n = relasz as usize / 24;
    for i in 0..n {
        let (offset, info) = (u64_at(at + 24 * i)?, u64_at(at + 24 * i + 8)?);
        if info & 0xffff_ffff != 8 {
            return Err(format!("the static program has a relocation of type {} at {:#x}, which its start (`isc_start`) does not apply", info & 0xffff_ffff, offset));
        }
    }
    Ok((n, at))
}

/// Links the program with the runtime (which needs only the C library, and
/// `libm` for `fmod`). Unused sections are dropped and, unless `debug`, the
/// symbols are stripped: the code that runs is the same, the file is smaller.
fn link(obj: &[PathBuf], pre: Option<&Path>, rt: &Path, out: &Path, debug: bool, libs: &[String]) -> Result<(), String> {
    let t0 = std::time::Instant::now();
    let r = link_here(obj, pre, rt, out, debug, libs);
    isc_codegen::phase_time("link", t0);
    r
}

fn link_here(obj: &[PathBuf], pre: Option<&Path>, rt: &Path, out: &Path, debug: bool, libs: &[String]) -> Result<(), String> {
    // LLD in iscc and the start files of glibc: no compiler needed (D248);
    // `$ISC_CC` asks for a C compiler as the linker all the same
    if isc_codegen::lld::available() && !GLIBC_FILES.is_empty() && std::env::var("ISC_CC").is_err() {
        return link_linux_lld(obj, pre, rt, out, debug, libs);
    }
    let cc = std::env::var("ISC_CC").unwrap_or_else(|_| "cc".into());
    let mut cmd = std::process::Command::new(&cc);
    cmd.arg("-o").arg(out).args(obj);
    if let Some(p) = pre {
        cmd.arg(p);
    }
    cmd.arg("-Wl,--gc-sections").arg("-Wl,--defsym=isc_os=isc_os_glibc");
    // the libraries of the `extern` functions, then the C library, before
    // the runtime: the runtime's archive holds weak copies of C functions
    // (Rust's `compiler_builtins`, `cbrt` among them) that would otherwise
    // replace those of the C library for an `extern` (D125)
    for l in libs {
        if l.contains('/') || l.ends_with(".so") || l.ends_with(".a") || l.ends_with(".o") {
            cmd.arg(l);
        } else {
            cmd.arg(format!("-l{}", l));
        }
    }
    cmd.args(["-lm", "-lc"]).arg(rt);
    if !debug {
        cmd.arg("-s");
    }
    let status = cmd
        .args(["-lm", "-lc"])
        .status()
        .map_err(|e| format!("cannot run the linker `{}`: {}", cc, e))?;
    if !status.success() {
        return Err(format!("the linker `{}` failed ({})", cc, status));
    }
    Ok(())
}
