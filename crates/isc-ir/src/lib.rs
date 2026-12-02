//! Isocron high-level IR (SPEC section 13).
//!
//! The IR is produced from the typed AST by `lower`: every non-recursive
//! function is inlined and every higher-order function is specialized, so a
//! program is a single expression tree (the body of `main`). Types are
//! monomorphic and sizes are erased: array lengths are run-time values, and
//! the size tests required by section 4 are explicit `CheckSize` nodes.
//!
//! `passes` then applies, in order, the fusion preparation (rule F1), the
//! binding of temporaries, and the ownership analysis (section 8) whose
//! results (`Use::Move`, `drop` flags, `Copy` nodes) drive the code
//! generator. The interpreter ignores them.

pub use isc_types::tast::{Fallible, KernelOp, MathFn, SysOp, KERNEL_ARENA, KERNEL_ZONE};

pub mod blocks;
pub mod lower;
pub mod passes;
pub mod print;
pub mod ranges;
pub mod report;
pub mod requirements;
pub mod statements;
pub mod verify;

pub use isc_syntax::ast::{BinOp, UnOp};
use isc_syntax::Span;
pub use isc_types::types::IntKind;

pub type VarId = u32;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Int(IntKind),
    F64,
    F32,
    Bool,
    Unit,
    Str,
    /// An integer of any size (D156): laid out, owned and freed as a
    /// string (its bytes: `isc_runtime_core::big`).
    Big,
    /// A tuple: its parts shared by the copies of the type (D713: a type is
    /// cloned at each node of the IR made, the state of a program a tuple of
    /// 50 parts and more).
    Tuple(std::sync::Arc<[Type]>),
    /// An array; its length when the program fixes it (D204). Its element
    /// shared as the parts of a tuple.
    Array(std::sync::Arc<Type>, Fixed),
    /// A value of the recursive type `Program::recs[i]`: a pointer to a
    /// node on the heap, with a reference count (D103).
    Rec(u32),
    /// A resource of the system (D339): its number (a descriptor, a
    /// socket); closed exactly once, which the checker proves (a linear
    /// value of the typed tree), so a scalar here.
    Handle,
}

/// The length of an array known when the program is compiled (`f64[5]`,
/// D204), or not (`f64[n]`): read by the generated code only. Two array
/// types are the same type whatever it says: it takes no part in equality
/// or hashing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fixed(pub Option<u32>);

impl Fixed {
    pub const ANY: Fixed = Fixed(None);
}

impl PartialEq for Fixed {
    fn eq(&self, _: &Fixed) -> bool {
        true
    }
}

impl Eq for Fixed {}

impl std::hash::Hash for Fixed {
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

impl Type {
    pub fn is_array(&self) -> bool {
        matches!(self, Type::Array(_, _))
    }
    pub fn elem(&self) -> &Type {
        match self {
            Type::Array(e, _) => e,
            _ => panic!("elem of non-array type {:?}", self),
        }
    }
    pub fn is_scalar(&self) -> bool {
        matches!(self, Type::Int(_) | Type::F64 | Type::F32 | Type::Bool)
    }
    pub fn is_float(&self) -> bool {
        matches!(self, Type::F64 | Type::F32)
    }
    /// True when a value of this type owns heap memory.
    /// A slice of an array of this type is a view of its source (rule F4,
    /// D97): its elements are contiguous. The columns of an array of tuples
    /// are placed according to its length, so a slice of one is a copy.
    pub fn slice_is_view(&self) -> bool {
        matches!(self, Type::Array(e, _) if !matches!(**e, Type::Tuple(_) | Type::Array(_, _)))
    }

    /// Holds a node of a recursive type (counted owners, D129, D175).
    pub fn has_nodes(&self) -> bool {
        match self {
            Type::Rec(_) => true,
            Type::Array(e, _) => e.has_nodes(),
            Type::Tuple(ts) => ts.iter().any(|t| t.has_nodes()),
            _ => false,
        }
    }

    pub fn has_heap(&self) -> bool {
        match self {
            // a string is owned and freed as an array of bytes (D134)
            Type::Array(_, _) | Type::Rec(_) | Type::Str | Type::Big => true,
            Type::Tuple(ts) => ts.iter().any(|t| t.has_heap()),
            _ => false,
        }
    }
}

/// Integer literals are stored canonically: the value truncated to the width
/// of its type, then sign-extended (signed types) or zero-extended (unsigned
/// types) to 64 bits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lit {
    Int(i64),
    F64(f64),
    F32(f32),
    Bool(bool),
    Unit,
}

/// Canonical representation of an integer of kind `k`.
pub fn canon(k: IntKind, v: i128) -> i64 {
    let bits = k.bits();
    let mask: u128 = if bits == 64 { u64::MAX as u128 } else { (1u128 << bits) - 1 };
    let t = (v as u128) & mask;
    if k.signed() && bits < 64 && (t >> (bits - 1)) & 1 == 1 {
        (t | !mask) as i64
    } else {
        t as u64 as i64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Borrow,
    /// Last use of an owned variable: ownership is transferred.
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionOp {
    ReadF64,
    ReadF32,
    ReadBytes,
    WriteF64,
    WriteF32,
    WriteBytes,
    /// `print`, with the index of its shape in `Program::shapes`.
    Print(u32),
    Clock,
    /// Text (D135).
    ReadText,
    WriteText,
    /// The bytes of a `[n]u8` to the standard output (D136).
    PrintBytes,
    /// A fallible form of an action (D138): `(value, message)`, or a
    /// message for a write.
    OrError(Fallible),
    /// A call of the C function `Program::externs[i]` (D125).
    Extern(u32),
    /// The standard input (D155): its bytes, its text.
    ReadStdin,
    ReadStdinText,
    /// A primitive of the system (D322): its value and the code of its
    /// error, a tuple.
    Sys(SysOp),
    /// A primitive of the kernel of the runtime (D601): the raw memory of
    /// the arena and the zone of the thread.
    Kernel(KernelOp),
}

/// The operations on strings (D134).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrOp {
    /// `a ++ b`: a new string.
    Concat,
    /// The number of bytes.
    Len,
    /// The bytes, a new `[k]u8`.
    Bytes,
    /// A string of bytes (a panic if they are not UTF-8).
    FromBytes,
    /// The text of a scalar (that of `print`): a new string.
    ToString,
    /// `==`, `!=`, `<`, `<=`, `>`, `>=` by bytes.
    Cmp(BinOp),
    /// Text (D135): new arrays of new strings, or a new string.
    Lines,
    Split,
    Join,
    /// The functions of TypeScript (D155).
    StartsWith,
    EndsWith,
    /// `replaceAll` of texts by the runtime (`$runtimeReplaceAll`, D626): a new string.
    ReplaceAll,
    ToUpper,
    ToLower,
    PadStart,
    PadEnd,
    Repeat,
    /// `toFixed(x, d)` of a `f64`.
    ToFixed,
    Slice,
    /// `argsort(x)` of an array of scalars or strings (D155): a new `[n]i64`.
    ArgSort,
    /// `$group(keys)` (D167): the first, last and count of each distinct
    /// key, in the order of first occurrence: a new `[3m]i64`.
    Group,
    /// `$groupCounts(keys)` (D317): the columns of `Group`, the last
    /// indices zeros (`countBy` reads the first indices and the counts).
    GroupCounts,
    /// `$hashIndex(keys)` (D492): the index of hashes of the distinct keys
    /// of a map, a new `[s]i64` (a power of two at least twice the keys).
    HashIndex,
    /// `$hashFind(keys, index, k)` (D492): the position of `k`, -1 if absent.
    HashFind,
    /// `readWord(b, at, n)` (D580): the `n` bytes of `b` from `at` as a word.
    ReadWord,
    /// `$panic(a, b, c)` (D582): a panic, its message the three texts, of
    /// the type its place expects.
    Panic,
    /// `leadingZeros(x)` (D588): the zero bits above the highest one.
    LeadingZeros,
    /// `$textTail(w0, w1, w2, n, minus)` (D588): the last `n` bytes of
    /// three words, a `-` before them when `minus`.
    TextTail,
    /// `$floatBits(x)`: the bits of a float as a `u64`.
    FloatBits,
    /// `$bitsFloat(w)`: the `f64` of the bits of a `u64`.
    BitsFloat,
    /// `$bitsFloat32(w)`: the `f32` of the low 32 bits of a `u64`.
    BitsFloat32,
    /// `$mulHigh(a, b)`: the high half of the product of two `u64`.
    MulHigh,
    /// `$decimalText(d, w1, w2, n, point, minus)`: a decimal number of 17
    /// digits as a string, `n` of them written, `point` before the point.
    DecimalText,
    /// `$withText(t, at, piece)`: `t` with the bytes of `piece` from `at`,
    /// written in `t` itself when it is given (a variable at its last use).
    WithText,
    /// `$fixedText(i0, i1, i2, ni, f0, f1, f2, nf, minus)`: the last `ni`
    /// bytes of three words, then a point and the last `nf` bytes of three
    /// others when `nf` is not 0, a `-` before them when `minus`.
    FixedText,
    /// An operation of `bigint` (D156).
    Big(BigOp),
    /// A regular expression (D157); a `RegExp` is the string `flags/source`.
    Rx(RxOp),
    /// ECMAScript's `parseFloat(s)`, `parseInt(s, radix)` (D156; `Number(s)`
    /// is `$jsNumber` of the prelude).
    JsParseFloat,
    JsParseInt,
}

impl StrOp {
    /// The operation panics for some values of its operands (D581): bytes
    /// that are not UTF-8 (`stringOf`), an empty separator (`split`), a
    /// slice past the end or inside a character, a negative count
    /// (`repeat`), a number of digits out of 0 to 100 (`toFixed`), a word
    /// out of its bytes (`readWord`), a `bigint` from a text that is no
    /// integer, divided by zero or raised to a negative or huge exponent, a
    /// regular expression made of a pattern that is not one or replacing
    /// all without the flag `g`, a text written outside another or inside
    /// one of its characters (`$withText`). The passes never compute it
    /// where the program does not (`passes::cannot_panic`). A memory
    /// exhausted is no panic of a value: not counted, as for `iota(n)`.
    pub fn may_panic(&self) -> bool {
        matches!(
            self,
            StrOp::FromBytes
                | StrOp::Split
                | StrOp::Slice
                | StrOp::Repeat
                | StrOp::ToFixed
                | StrOp::ReadWord
                | StrOp::Panic
                | StrOp::TextTail
                | StrOp::DecimalText
                | StrOp::WithText
                | StrOp::FixedText
                | StrOp::Big(BigOp::Div | BigOp::Rem | BigOp::Pow | BigOp::Parse)
                | StrOp::Rx(RxOp::New | RxOp::Replace | RxOp::ReplaceAll)
        )
    }
}

/// The operations of `bigint` (D156): `/` truncated toward zero, `%` of the
/// sign of the dividend, as ECMAScript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BigOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Neg,
    /// `<`, `<=`, `>`, `>=` (equality is by bytes: the bytes are canonical).
    Cmp(BinOp),
    /// From an `i64`, a `u64`, a text (a panic if it is not an integer).
    FromI64,
    FromU64,
    Parse,
    /// To an `i64` (modulo 2^64), the nearest `f64`, its decimal text.
    ToI64,
    ToF64,
    ToString,
    /// `argsort` of an array of `bigint`.
    ArgSort,
}

/// The operations of regular expressions (D157).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RxOp {
    /// `RegExp(source, flags)`: checked (a panic when it cannot compile).
    New,
    Test,
    Search,
    Count,
    Matches,
    /// `s.replace(re, to)`, `s.replaceAll(re, to)`.
    Replace,
    ReplaceAll,
}

/// A C function declared with `extern` (D125): its parameters (scalars,
/// `string`, arrays of scalars) and its result (a scalar or `()`).
#[derive(Clone, Debug, PartialEq)]
pub struct ExternFn {
    pub name: String,
    pub params: Vec<Type>,
    pub ret: Type,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lambda {
    pub params: Vec<VarId>,
    pub body: Box<Expr>,
    /// Set by the ownership pass: the parameter owns its value and must be
    /// freed at the end of the body (fold accumulator not consumed).
    pub drop_params: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Type,
    pub span: Span,
    /// Inside a function with `allowReassoc` (SPEC section 10, D109): its
    /// floating-point operations may be reassociated and contracted.
    pub reassoc: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Lit(Lit),
    Var(VarId, Use),
    /// `stmt` marks a statement of an action: it is evaluated in order and
    /// never removed (section 12). `drop` (set by the ownership pass) frees
    /// the variable after the body.
    Let { var: VarId, init: Box<Expr>, body: Box<Expr>, stmt: bool, drop: bool },
    Tuple(Vec<Expr>),
    Proj(Box<Expr>, u32),
    /// Scalar operations.
    Unary(UnOp, Box<Expr>),
    /// Scalar operations; `and`/`or` are lowered to `If`.
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// Scalar base, integer exponent (section 10).
    Pow(Box<Expr>, Box<Expr>),
    /// Scalar conversion to `ty`.
    Convert(Box<Expr>),
    Sqrt(Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    /// Length of an array, as `i64`.
    Len(Box<Expr>),
    ArrayLit(Vec<Expr>),
    /// An array literal of scalar constants (D173): data of the program,
    /// borrowed and never freed (a consumer gets a copy).
    ConstArray(Vec<Lit>),
    /// An array literal of string literals (D401): data of the program, the
    /// array and the bytes of its strings, borrowed and never freed (a
    /// consumer gets a copy, each string copied).
    ConstStrs(Vec<String>),
    Index(Box<Expr>, Box<Expr>),
    /// `x[a..b]`, the bounds as `i64`: a new array of `b - a` elements, a
    /// panic unless `0 <= a <= b <= len(x)` (SPEC section 6; a view that is
    /// not copied comes with rule F4).
    Slice(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `window(x, k)`, `k` as `i64`: the `len(x) - k + 1` windows of `k`
    /// elements, a view of `x` (SPEC section 6); a panic when `k > len(x)`.
    Window(Box<Expr>, Box<Expr>),
    Update { target: Box<Expr>, index: Box<Expr>, value: Box<Expr>, require_unique: bool },
    /// Element-wise map over one or more arrays of equal length.
    Map(Vec<Expr>, Lambda),
    /// Fixed-form reduction (section 10).
    Reduce(Box<Expr>, Lambda, Box<Expr>),
    Fold(Box<Expr>, Box<Expr>, Lambda),
    /// The elements of `x` where the lambda is true, in order: a new array
    /// (SPEC section 6; rule F2 fuses it with its consumer, phase 2).
    Filter(Box<Expr>, Lambda),
    /// `mapParallel(x, f)` (D373): the action of the lambda applied to each
    /// element of `x` (a variable), each application a task of the pool,
    /// at the same time; a new array of the results, in the order of `x`.
    /// Never fused, never removed (an action).
    Tasks(Box<Expr>, Lambda),
    /// Inclusive cumulation from left to right (SPEC section 6): a new array,
    /// out[i] = op(out[i - 1], x[i]) with out[-1] = e (rule M2).
    Scan(Box<Expr>, Lambda, Box<Expr>),
    Zeros(Box<Expr>),
    Iota(Box<Expr>),
    Fill(Box<Expr>, Box<Expr>),
    /// Panics unless both `i64` values are equal, then evaluates the body.
    CheckSize(Box<Expr>, Box<Expr>, Box<Expr>),
    /// Panics if the `i64` value is negative (a `size` argument), then
    /// evaluates the body.
    CheckNonNegative(Box<Expr>, Box<Expr>),
    /// Deep copy (inserted by the ownership pass).
    Copy(Box<Expr>),
    /// The copy of a part of a value whose parts listed (paths in the value
    /// copied: strings, arrays, integers of any size) nothing reads again:
    /// those moved out of it rather than copied, zeros left in their place,
    /// which its drop frees as nothing (D693). The place is a variable that
    /// owns its value, then projections and indices, the last index into an
    /// array of tuples or of owned values on the heap (passes::take_dead_parts).
    CopyTaking(Box<Expr>, Vec<Vec<u32>>),
    /// The zero value of the type: 0, `false`, empty string, empty array,
    /// tuple of zeros (the unused slots of a value of a sum type).
    Zero,
    Action(ActionOp, Vec<Expr>),
    /// Evaluates the body `reps` times; the result is `(last value, ns)`.
    Bench(Box<Expr>, Box<Expr>),
    /// A call of the recursive function `Program::fns[f]` (SPEC section 11:
    /// not inlined). The arguments are borrowed; the result is new.
    Call(u32, Vec<Expr>),
    /// A new node of a recursive type holding the tuple (its parts are taken
    /// by the node), and the tuple a node holds (borrowed from the node).
    Box(Box<Expr>),
    Unbox(Box<Expr>),
    /// A mathematical function of the runtime (D108).
    Math(MathFn, Vec<Expr>),
    /// A string literal: a new string each time it is evaluated (D134).
    StrLit(String),
    /// Component `i` of a tuple variable that owns its value, taken out of
    /// it (D138): every component that owns memory is taken once, by a
    /// `let` right after the tuple's own; the tuple is then not freed as a
    /// whole, each component is (`let (a, b) = f(x)` without copies).
    Take(Box<Expr>, u32),
    /// An operation on strings (D134); its operands are only read.
    StrOp(StrOp, Vec<Expr>),
    /// Evaluates the body, then frees the variable: set by the ownership
    /// pass in the branch of an `if` that does not consume a variable the
    /// other branch moves (D105).
    Free(VarId, Box<Expr>),
    /// The standard input read by parts (D702), only as the source of a
    /// `fold` (`statements::input_pieces` makes it there, in an action):
    /// texts, each a view of the bytes read so far up to the last one
    /// that the table (256 bytes of 0 or 1) marks, the last one the rest
    /// of the input; checked as UTF-8 as `readStdinText` checks the whole
    /// input, its panic at this place. Each text lives during the step of
    /// the `fold` that reads it alone. Elsewhere (and in the interpreter):
    /// the whole input, one text (none for an empty input).
    InputPieces(Box<Expr>),
}

/// A recursive sum type, for its type arguments: the tuple a node holds (the
/// layout of a sum: the tag, then the slots of every variant).
#[derive(Clone, Debug, PartialEq)]
pub struct RecType {
    pub name: String,
    pub layout: Type,
    pub shape: Shape,
}

/// A recursive function, specialized for its type arguments.
/// A text whose runs of a class of bytes the lowering inlined (D690,
/// D702): `var` the parameter of the text of `$rangeRuns` or `$classRuns`
/// (bound by the first `let` of the inlined body), `class` the bytes of
/// the class (256 entries, 1 in it).
#[derive(Clone, Debug, PartialEq)]
pub struct RunsSite {
    pub var: VarId,
    pub class: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    pub params: Vec<VarId>,
    pub body: Expr,
    pub span: isc_syntax::Span,
    /// `requireTail` (SPEC section 9), with its position (D106).
    pub require_tail: Option<isc_syntax::Span>,
    /// `@cold` (D584): compiled `cold` and `noinline`, its calls unlikely.
    pub cold: bool,
    /// `@noInline`: compiled `noinline`, its calls not unlikely.
    pub no_inline: bool,
    /// Per parameter: owned by the function and taken apart on entry (the
    /// state of a loop, D206); its caller lends it, so the generated code
    /// copies it once on entry.
    pub consumed: Vec<bool>,
    /// Per parameter: given by the caller (D637), for a function that is
    /// called without being recursive (too large to inline, `@noInline`,
    /// `@cold`) and whose body consumes the parameter (updates it in place,
    /// gives it back, keeps it in a value): the caller moves its argument
    /// there at its last use and copies it otherwise, as the inlined body
    /// would; the function owns it, moves it or frees it on every path.
    pub given: Vec<bool>,
    /// Per parameter: the body requires it unique (`requireUnique` of an
    /// update of it in place, D637): a caller that would copy its argument
    /// there is refused, as the inlined body would be.
    pub unique: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VarInfo {
    pub name: String,
    pub ty: Type,
    /// Bound by code of the prelude inlined into the program (D598): its
    /// checks are not in the report of the program.
    pub prelude: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// The files of the program: their numbers (`Span::file`) and names
    /// (the program, the prelude, the modules), for the memory report
    /// (D659); set by the driver.
    pub files: Vec<(u32, String)>,
    /// The `args` parameter of `main`.
    pub args: VarId,
    /// `main` frees the array `args` (it owns it and does not give it away:
    /// set by the ownership pass, D96).
    pub drop_args: bool,
    /// Why each `Copy` was inserted, in evaluation order, for the memory
    /// report (D98).
    pub copy_reasons: Vec<(isc_syntax::Span, String)>,
    /// The `parallel` of the program (D762): the place of the word, and
    /// the line and the column where its expression ends. A loop written
    /// between the two is shared among the threads of the program; any
    /// other is run by the thread that reaches it (`written_parallel`).
    pub parallels: Vec<(isc_syntax::Span, u32, u32)>,
    /// The recursive functions (D102).
    pub fns: Vec<Function>,
    /// The recursive types (D103).
    pub recs: Vec<RecType>,
    /// Where a function is chosen at run time (defunctionalized, D107).
    pub choices: Vec<isc_syntax::Span>,
    /// The functions with `allowReassoc` (D109), for the memory report.
    pub reassoc_fns: Vec<(String, isc_syntax::Span)>,
    /// The C functions declared with `extern` (D125).
    pub externs: Vec<ExternFn>,
    pub body: Expr,
    pub vars: Vec<VarInfo>,
    /// The shapes of the printed values (`ActionOp::Print`).
    pub shapes: Vec<Shape>,
    /// The primitives of the system that `main` reaches, each with a path of
    /// calls to it and the place of the call in the program (D324): a target
    /// that lacks one refuses the program.
    /// The primitives of the system the program reaches when built for each
    /// system (D324, D635): Linux, Windows, WebAssembly (`sysPlatform()`),
    /// each with the path of the calls that reach it first.
    pub sys_paths: [Vec<(SysOp, Vec<String>, isc_syntax::Span)>; 3],
    /// The tuples of sum types told apart by their type alone, with the
    /// slots of each variant (D448): a value of one frees the fields of its
    /// variant only.
    pub sum_slots: Vec<(Type, Vec<Vec<u32>>)>,
    /// The arrays of texts whose texts are views of the texts of an array
    /// or a text that lives longer (D555): each owns its block alone, freed
    /// without its texts, and is never moved (`passes::borrow_elements`).
    pub views: std::collections::BTreeSet<VarId>,
    /// The runs of a class of bytes of a text (`matches(s, /[c]+/g)`, D690)
    /// as the lowering inlined them: the variable of the text in the
    /// prelude's function and the class, for `statements::input_pieces`
    /// (D702).
    pub runs: Vec<RunsSite>,
    /// The function of the prelude that checks a part of the standard
    /// input read by parts as UTF-8 (`$stdinCheck`, D702), lowered when
    /// the program reads its input as a text: the code generator calls it
    /// for each part of an `InputPieces`.
    pub stdin_check: Option<u32>,
    /// The functions of the prelude that write the text of an `i64` and of
    /// a `u64` (`$rtIntText`, `$rtUintText`, D588), lowered when the program
    /// writes one: the code generator calls them for `toString` of an
    /// integer that none of its fusions writes in place.
    pub int_text: Option<(u32, u32)>,
    /// The functions of the prelude that write the text of a `f64` and of
    /// a `f32` (`$rtF64Text`, `$rtF32Text`), lowered when the program
    /// writes one: the code generator calls them for `toString` of a float,
    /// and for `print` of one, their text then written in a buffer of the
    /// stack.
    pub float_text: Option<(u32, u32)>,
    /// The function of the prelude that gives the name of a float that is
    /// no number (`$rtFloatName`), lowered with those of `float_text`: the
    /// code generator calls it for `print` of such a float, which writes no
    /// digit.
    pub float_name: Option<u32>,
    /// The function of the prelude that writes `x.toFixed(d)`
    /// (`$rtFixedText`), lowered when the program calls `toFixed`: the code
    /// generator calls it after its check of `d`.
    pub fixed_text: Option<u32>,
    /// The functions from this one on were lowered for the texts above
    /// (`int_text`, `float_text`, `float_name`, `fixed_text`) and are
    /// called by them alone, never by the program. The code generator
    /// emits those the program reaches only.
    pub text_fns: u32,
    /// The function of the prelude that gives the digits of a `u64` in three
    /// words and their number (`$rtDigitWords`, D606), lowered when the
    /// program writes the text of an integer and pads a text: the code
    /// generator writes the padded text of an integer from them, in one
    /// block (D348).
    pub digit_words: Option<u32>,
    /// The function of the prelude that finishes `toUpperCase` and
    /// `toLowerCase` of a text that is not ASCII (`$caseText`), lowered
    /// when the program has one: the code generator calls it where a byte
    /// of the text is not ASCII.
    pub case_text: Option<u32>,
    /// The entries of the allocator written in Isocron (D605), lowered for
    /// every program: `$kStart`, `$kAlloc`, `$kFree`.
    pub kernel: Option<(u32, u32, u32, u32, u32)>,
    /// `$argsortInt` of the prelude, when the program sorts integers of 64
    /// bits (D724): its calls are recognized as `argsort` by the gather of a
    /// permutation (D548).
    pub argsort_fn: Option<u32>,
}

impl Program {
    /// The place `at` is written in a `parallel` of the program (D762):
    /// between the word and the end of its expression, in its file. The
    /// body of a function called there is written elsewhere: its loops are
    /// shared only if it says so itself.
    pub fn written_parallel(parallels: &[(isc_syntax::Span, u32, u32)], at: isc_syntax::Span) -> bool {
        parallels.iter().any(|&(from, line, col)| at.file == from.file && (at.line, at.col) >= (from.line, from.col) && (at.line, at.col) < (line, col))
    }
    /// The functions of the allocator written in Isocron (D605): its three
    /// entries and what they call. They are in every program, called by
    /// the generated code alone.
    pub fn kernel_fns(&self) -> std::collections::HashSet<u32> {
        let mut seen = std::collections::HashSet::new();
        let mut todo: Vec<u32> = self.kernel.map(|(a, b, c, d, e)| vec![a, b, c, d, e]).unwrap_or_default();
        while let Some(f) = todo.pop() {
            if seen.insert(f) {
                calls_of(&self.fns[f as usize].body, &mut todo);
            }
        }
        seen
    }

    /// The functions that the text of the IR does not show: those of the
    /// allocator that the program itself does not call (a program reads its
    /// own code there, not the runtime's).
    pub fn hidden_fns(&self) -> std::collections::HashSet<u32> {
        let kernel = self.kernel_fns();
        let mut called = Vec::new();
        calls_of(&self.body, &mut called);
        for (i, f) in self.fns.iter().enumerate() {
            if !kernel.contains(&(i as u32)) {
                calls_of(&f.body, &mut called);
            }
        }
        // (what the program calls, and what those call)
        let mut shown = std::collections::HashSet::new();
        while let Some(f) = called.pop() {
            if kernel.contains(&f) && shown.insert(f) {
                calls_of(&self.fns[f as usize].body, &mut called);
            }
        }
        kernel.difference(&shown).copied().collect()
    }
}

/// The functions called in `e`.
fn calls_of(e: &Expr, out: &mut Vec<u32>) {
    if let ExprKind::Call(f, _) = &e.kind {
        out.push(*f);
    }
    for c in e.children() {
        calls_of(c, out);
    }
}

/// What `print` shows beyond the IR type of a value: the names of the
/// fields of records, which are tuples in the IR.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// As the type says: no record inside.
    Plain,
    Tuple(Vec<Shape>),
    /// Field names, in the order of the IR tuple, and their shapes.
    Record(Vec<String>, Vec<Shape>),
    Array(Box<Shape>),
    /// A sum type (an IR tuple: the tag, then the slots of every variant):
    /// for each variant, its constructor, the indices of its slots, and
    /// their shapes.
    Sum(Vec<(String, Vec<u32>, Vec<Shape>)>),
    /// A recursive type: the shape of its layout is `Program::recs[i].shape`.
    Rec(u32),
}

impl Expr {
    pub fn new(kind: ExprKind, ty: Type, span: Span) -> Expr {
        Expr { kind, ty, span, reassoc: false }
    }

    /// Marks this expression and all inside it `reassoc`, but for a float
    /// whose bits are read or made (`$floatBits`, `$bitsFloat`,
    /// `$bitsFloat32`): the operations that compute it stay as the prelude
    /// writes them (the reading of a float, and the mathematical functions,
    /// D628, give the same bits wherever they are called).
    pub fn mark_reassoc(&mut self) {
        self.reassoc = true;
        if matches!(self.kind, ExprKind::StrOp(StrOp::FloatBits | StrOp::BitsFloat | StrOp::BitsFloat32, _)) {
            return;
        }
        for c in self.children_mut() {
            c.mark_reassoc();
        }
    }
    /// Places at `at` what, in this expression, is written in the prelude
    /// or in a standard module (D762): the loops of `sum`, `dot`, `min`...
    /// called in a `parallel` are written there for the program, as those
    /// it writes itself (`Program::written_parallel`); the body of a
    /// function of the program called there keeps its own place.
    pub fn place_library_at(&mut self, at: Span) {
        if !isc_syntax::is_program_file(self.span.file) {
            self.span = at;
        }
        for c in self.children_mut() {
            c.place_library_at(at);
        }
    }
    pub fn lit(l: Lit, ty: Type, span: Span) -> Expr {
        Expr::new(ExprKind::Lit(l), ty, span)
    }
    pub fn i64(v: i64, span: Span) -> Expr {
        Expr::new(ExprKind::Lit(Lit::Int(v)), Type::Int(IntKind::I64), span)
    }
    pub fn var(v: VarId, ty: Type, span: Span) -> Expr {
        Expr::new(ExprKind::Var(v, Use::Borrow), ty, span)
    }

    /// The direct child expressions (lambda bodies included).
    pub fn children(&self) -> Kids<&Expr> {
        use ExprKind::*;
        match &self.kind {
            Lit(_) | Var(..) | Zero | StrLit(_) | ConstArray(_) | ConstStrs(_) => Kids::few([None, None, None]),
            Let { init, body, .. } => Kids::few([Some(init), Some(body), None]),
            Tuple(es) | ArrayLit(es) | Action(_, es) | Call(_, es) | Math(_, es) | StrOp(_, es) => Kids::from_iter(es.len(), es.iter()),
            Proj(e, _) | Take(e, _) | Unary(_, e) | Convert(e) | Sqrt(e) | Len(e) | Zeros(e) | Iota(e) | Copy(e) | CopyTaking(e, _) | Box(e) | Unbox(e) | Free(_, e) | InputPieces(e) => {
                Kids::few([Some(e), None, None])
            }
            Binary(_, a, b) | Pow(a, b) | Index(a, b) | Fill(a, b) | Bench(a, b) | CheckNonNegative(a, b) | Window(a, b) => Kids::few([Some(a), Some(b), None]),
            If(a, b, c) | CheckSize(a, b, c) | Slice(a, b, c) => Kids::few([Some(a), Some(b), Some(c)]),
            Update { target, index, value, .. } => Kids::few([Some(index), Some(value), Some(target)]),
            Map(ins, l) => Kids::from_iter(ins.len() + 1, ins.iter().chain(std::iter::once(&*l.body))),
            Filter(x, l) | Tasks(x, l) => Kids::few([Some(x), Some(&l.body), None]),
            Reduce(x, l, e) | Scan(x, l, e) => Kids::few([Some(x), Some(e), Some(&l.body)]),
            Fold(x, i, l) => Kids::few([Some(x), Some(i), Some(&l.body)]),
        }
    }

    pub fn children_mut(&mut self) -> Kids<&mut Expr> {
        use ExprKind::*;
        match &mut self.kind {
            Lit(_) | Var(..) | Zero | StrLit(_) | ConstArray(_) | ConstStrs(_) => Kids::few([None, None, None]),
            Let { init, body, .. } => Kids::few([Some(init), Some(body), None]),
            Tuple(es) | ArrayLit(es) | Action(_, es) | Call(_, es) | Math(_, es) | StrOp(_, es) => {
                let n = es.len();
                Kids::from_iter(n, es.iter_mut())
            }
            Proj(e, _) | Take(e, _) | Unary(_, e) | Convert(e) | Sqrt(e) | Len(e) | Zeros(e) | Iota(e) | Copy(e) | CopyTaking(e, _) | Box(e) | Unbox(e) | Free(_, e) | InputPieces(e) => {
                Kids::few([Some(e), None, None])
            }
            Binary(_, a, b) | Pow(a, b) | Index(a, b) | Fill(a, b) | Bench(a, b) | CheckNonNegative(a, b) | Window(a, b) => Kids::few([Some(a), Some(b), None]),
            If(a, b, c) | CheckSize(a, b, c) | Slice(a, b, c) => Kids::few([Some(a), Some(b), Some(c)]),
            Update { target, index, value, .. } => Kids::few([Some(index), Some(value), Some(target)]),
            Map(ins, l) => {
                let n = ins.len() + 1;
                Kids::from_iter(n, ins.iter_mut().chain(std::iter::once(&mut *l.body)))
            }
            Filter(x, l) | Tasks(x, l) => Kids::few([Some(x), Some(&mut l.body), None]),
            Reduce(x, l, e) | Scan(x, l, e) => Kids::few([Some(x), Some(e), Some(&mut l.body)]),
            Fold(x, i, l) => Kids::few([Some(x), Some(i), Some(&mut l.body)]),
        }
    }
}

/// The children of an expression (D716): three at most without a block of
/// the heap (most nodes have one to three), a vector beyond. Every walk of
/// the compiler reads them: as vectors, their blocks were a third of the
/// time of the front end of a large program (`malloc` and `free`).
pub enum Kids<T> {
    /// Up to three, the first ones `Some`.
    Few([Option<T>; 3]),
    Many(Vec<T>),
}

impl<T> Kids<T> {
    fn few(a: [Option<T>; 3]) -> Self {
        Kids::Few(a)
    }

    fn from_iter(n: usize, it: impl Iterator<Item = T>) -> Self {
        if n <= 3 {
            let mut a = [None, None, None];
            for (slot, x) in a.iter_mut().zip(it) {
                *slot = Some(x);
            }
            Kids::Few(a)
        } else {
            Kids::Many(it.collect())
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Kids::Few(a) => a.iter().filter(|x| x.is_some()).count(),
            Kids::Many(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T> std::ops::Index<usize> for Kids<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        match self {
            Kids::Few(a) => a[i].as_ref().expect("no such child"),
            Kids::Many(v) => &v[i],
        }
    }
}

impl<T> std::ops::IndexMut<usize> for Kids<T> {
    fn index_mut(&mut self, i: usize) -> &mut T {
        match self {
            Kids::Few(a) => a[i].as_mut().expect("no such child"),
            Kids::Many(v) => &mut v[i],
        }
    }
}

impl<T> IntoIterator for Kids<T> {
    type Item = T;
    type IntoIter = KidsIter<T>;
    fn into_iter(self) -> KidsIter<T> {
        match self {
            Kids::Few(a) => KidsIter::Few(a.into_iter()),
            Kids::Many(v) => KidsIter::Many(v.into_iter()),
        }
    }
}

/// The iterator of `Kids`.
pub enum KidsIter<T> {
    Few(std::array::IntoIter<Option<T>, 3>),
    Many(std::vec::IntoIter<T>),
}

impl<T> Iterator for KidsIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        match self {
            KidsIter::Few(it) => it.next().flatten(),
            KidsIter::Many(it) => it.next(),
        }
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = match self {
            KidsIter::Few(it) => it.as_slice().iter().filter(|x| x.is_some()).count(),
            KidsIter::Many(it) => it.len(),
        };
        (n, Some(n))
    }
}

impl<T> DoubleEndedIterator for KidsIter<T> {
    fn next_back(&mut self) -> Option<T> {
        match self {
            KidsIter::Few(it) => loop {
                match it.next_back() {
                    Some(Some(x)) => return Some(x),
                    Some(None) => continue,
                    None => return None,
                }
            },
            KidsIter::Many(it) => it.next_back(),
        }
    }
}

impl<T> ExactSizeIterator for KidsIter<T> {}
