# Changelog

## Unreleased

- An exact `reduce` of 256 elements or fewer (a sum, a count, a maximum of
  a short array or text) calls the task of its block itself, its result
  written at once where it is used: its vector code is no longer copied
  into each function that holds such a `reduce` (since 0.10.0), where a
  short text never ran it. `http.header` as fast as in 0.9.1 again (it was
  1.0 % slower over 12 orders of the functions), a request of the client
  of `http` 0.2 to 1.4 % shorter (`get.small` 0.4 and 0.65 % over 12
  orders and over 16 places of its stack, `request.post` 0.2 and 1.4 %)
  (D779).
- A program no longer writes 32 KiB of memory the first time one of its
  loops counts the threads (the shares of the pool of threads, zero
  already): 8 pages and as many page faults fewer in every program that
  has a loop, and the first exchange of a client of `http` 31 us for 39
  (D781).
- A program whose functions make fewer than 300 000 lines of LLVM IR is
  compiled whole; the line was 200 000, and a program that uses both the
  client and the server of `http` had grown past it after 0.9.1: compiled
  in two parts, its requests were 0.3 to 0.5 % slower and the reading of
  a chunked body ran 1 % more instructions. Such a program takes 11.6 s
  to compile for 6.6; larger ones are cut in parts as before (D781).

## 0.10.2 — 2026-12-04

- The thread that calls a shared loop sleeps while it waits for the other
  threads to end their part, instead of spinning until they do: where the
  tasks are of unequal lengths, or the processors shared with other
  programs, it no longer uses a processor for nothing (D769).
- The example `examples/benchmarks_game/knucleotide.isc` shares its counts
  among the threads again: its two `countBy` are written in functions of
  the program, which say `parallel` for their own loops; without the word
  since 0.10.0 they ran on one thread (1054 ms against 587 before; 582 ms
  now, 4 threads) (D770).
- The task of a loop made of one task (a loop by blocks over 4096
  elements or fewer) is called by the runtime without a frame of its own
  under it, as before 0.10.0: a `match` over 4096 shapes 1.070 ns an
  element to 1.043 over 32 places of its code and of its blocks (1.031
  with the compiler of the reference of D743) (D771).
- The closure given to `bench` is counted on its own by the limit of the
  sizes of 0.10.1 (D765), as it is compiled: a `main` of many measures no
  longer has the functions they measure called instead of inlined
  (`path.dirname` 11.7 ns in such a program, 6.9 again) (D771).
- The image of the Benchmarks Game builds again: the versions of the
  crates of the Rust programs are fixed by a `Cargo.lock` (the newest
  `getrandom` asks for an edition that Cargo 1.84.1 does not read) (D770).
- The test that bytes are UTF-8 (`stringOf`, `utf8`, `http.text`) no
  longer saves two registers and tests an empty rest for a text of whole
  blocks of 64 bytes (since 0.10.0): 237 instructions for 1 KiB of ASCII
  against 255 (244 in 0.9.1); `http.text` of a body of 1 KiB as fast as in
  0.9.1 again (it was 2.7 % slower) (D772).
- A server of one loop (`net.serverOf`, `http.serve` on one thread) no
  longer asks the system for the processors of the program before each
  of its first 64 waits (since 0.10.0: 63 calls of `sched_getaffinity` at
  the start of each server): 200 exchanges of 64 bytes through a server
  6.94 us each, 7.03 with them (6.81 to 6.84 with the compiler of the
  reference of D743) (D772).
- `iscc build` gives the words of the variable `ISC_LINK_ARGS` to the
  linker of a static program of Linux: `ISC_LINK_ARGS=
  --shuffle-sections=.text*=7` puts the functions of the program and of
  the runtime in another order, to measure a program at several places of
  its code (`bench/regress.py --places`) (D772).
- `json.stringify` writes each member of an object in one text when its
  key has nothing to escape (it made the text of the key between its
  quotes, then the member's): an object of 4 members 99.5 ns to 93.8; the
  document of `bench/primitives/json.isc` 2.6 % faster than with the
  compiler of the reference of D743 over 32 places of its code (it was 0.5
  to 1.2 % slower since 0.10.0) (D773).
- A server answers a turn whose arrivals are each whole requests, their
  connections kept, from the arrivals themselves (`http.serve`,
  `http.serveOn`): no table of the connections made and sorted for it, no
  places, nothing kept after it; any other turn (a request cut, a
  connection that closes or ends, a fault) as before. With 16 connections
  on 2 cores 440 thousand requests a second against 429, the latency of
  50 % 34 us against 35 (D774).
- A server with fewer than 16 connections a loop no longer reads the
  counter of the processor at each of its waits (4 reads a wait since
  0.10.0, about 25 cycles each: they time the tries of a loop that has
  16 or more) (D774).
- A compiled program of Linux that can listen grows the table of
  descriptors of its process at its start, before it has a second thread
  (the kernel then grows it without a wait): its first listener no longer
  starts a thread for it (about 30 us of a processor, once, since 0.10.0)
  (D774).
- A listener that is not shared, and a server on it, are opened and closed
  without the lock of the shared listeners and without the count that only
  the servers of a shared listener read; a server on a listener of its own
  no longer counts its loops at each wait, and a wait with a delay reads
  the clock once (a server opened and closed: 706 instructions of the
  program against 854 before this change; an exchange through a server
  1770 against 1890) (D774).

## 0.10.1 — 2026-12-02

- The first request of a server of `http.serve`, sent the instant its
  port answers, is no longer reset 4 to 8 times of 100 (0.10.0; at most 1
  of 300 before): the port was found free by a listener closed before the
  loops took theirs, and the connections that came to it were reset; it is
  now found free by a socket that never listens (D767).
- `parallel` is the word only before an expression; anywhere else it is a
  name as any other, which a value may have (reserved in 0.10.0: a program
  with a variable of that name no longer compiled, as the ray tracer of
  `bench/rtiow`); a function cannot have it (D766).
- A program whose functions inlined one another into a function of 36000
  lines of IR is compiled: a function compiled for its size (and `main`)
  now has the largest functions it inlines called instead, down to the
  limit of 4000 nodes (D765). The build of such a program never ended
  (more than half an hour in the passes of LLVM, 0.9.1 and 0.10.0).

## 0.10.0 — 2026-12-02

**The program says which loops are shared among the cores** (DECISIONS
D762): `parallel e` shares the loops written in `e`; a loop without the
word runs on the thread that reaches it, and a program that never writes
it starts no thread. Before, every `map`, `reduce`, `filter`, `scan` and
`fold` of rule P or R was shared, the runtime choosing by its measures of
each loop when not to (D357, D691): a program of loops of 12 elements
started every thread of the machine and woke them at each loop (551 us a
run and 2.2 ms of processor on 8 threads, 301 us and 0.26 ms on one). The
result of a program does not change, with or without the word. **A program
written for 0.9.1 still gives the same output, on one thread: write
`parallel` before the loops to share.** `parallel` is a reserved word.

- Two functions that call each other in tail position keep no frame: 300
  million calls where 30 million ended on `stack overflow` (a call in tail
  position was a wish that LLVM dropped when it inlined one function into
  the other; it is a `musttail` now where the result is given in
  registers, D763).
- A lambda may return a function, as a `function` does: `const add = (a)
  => (b) => a + b;` then `add(1)` was refused (`a function computed by an
  expression`), D764.
The server of HTTP answers a request for less: 2 to 12 % less CPU time
than 0.9.0 on 2 and 4 cores, as many requests a second or more (DECISIONS
D754, D755).

- The compiler makes an exact `reduce` of 32 to 256 elements where it is,
  without a task; a `filter(iota(n), ...)` whose condition reads bytes at
  `j + p` by masks of 32 bits, a `map` after it applied to each index
  kept; a `map` of a `filter` to the same scalars in vector code. The
  runtime runs a parallel loop of one task at once and tests the bytes of
  a short text by words of 8. `http` keeps the requests of a connection
  in one array of records and skips the arrays of a turn whose reads gave
  whole requests (D754).
- A loop of a server tries its connections for up to twice its mean work
  before it sleeps, and tries again as soon as a sleep ends within that
  time: the cheaper turns of D754 had made the loops sleep twice as often
  on 4 cores (98 thousand times in 10 s at 1024 connections against 17
  thousand for 0.9.0), the latency of 99 % 12 % above 0.9.0; now 42
  thousand, below 0.9.0 (D755).
- The measures of the server of HTTP (`bench/http_servers`): wrk runs on
  its cores and their siblings (`bench/machine.sh apply http`), with as
  many threads as divide the connections, so that it is no longer the
  limit on 4 cores and opens as many connections as asked (16 were 12);
  every table of results/http_servers.md measured again (D757).
- A server of HTTP answers its connections in the order of their requests:
  they are watched edge-triggered, as nginx does (level-triggered, a
  connection just answered could pass ahead of those waiting). On 2 cores
  at 16 connections the latency of 99 % 59 to 70 us against 80 to 125 for
  0.9.0, the median of 6 rounds 61 us against nginx's 71 (D758).
- The first request of a connection no longer waits for the kernel: a
  process with threads waited for a grace period of RCU each time its
  table of descriptors doubled (at the 64th descriptor, the 128th, the
  256th...), its loops 25 to 54 ms in `accept4`, the first response of
  each of 256 connections opened at once 26 to 34 ms after its request
  (0.9.0: 25 to 66). The table now has room for 4096 descriptors once the
  program listens, then twice the room once half is taken, grown by a
  thread of its own. On 4 cores at 256 connections the latency of 99.9 %
  of the requests 0.43 to 0.46 ms against 0.9 to 8.1 for 0.9.0, the
  longest response 0.6 to 8.3 ms against 31 to 44 (D759, D760).
- Two loops of a server that the scheduler put on one processor part at
  once: a loop that finds another loop of its listener on its processor
  moves to one of its processors where none is. They stayed together for
  0.05 to 0.9 s, each waiting a tick of 4 ms for the other, the latency
  of 99 % 2 to 3.5 ms in such a round (0.9.0 the same); in 12 rounds on 4
  cores at 256 connections, 411 to 508 us against 561 to 3130 for 0.9.0
  (D760).
- `iscc build` no longer ends on `LLVM ERROR: Instruction Combining ... did
  not reach a fixpoint` for some programs (a `map` of `map` in a `fold`):
  a check of LLVM's own tests ran in the passes after the late inlining
  (D761).

## 0.9.1 — 2026-11-23

Fixes and speed, the language the same: n-body, behind C since 0.8.0, is
ahead again, and the server of HTTP keeps its memory whatever its
connections. The Benchmarks Game and the server measured again against
0.9.0 (D744, D745), each change against the one before by
`bench/regress.py` (DECISIONS D731 to D746).

- n-body ahead of C again: 2373 to 1902 ms in the Benchmarks Game (C 1944,
  Rust 1947), Isocron the fastest on the 10 programs. The arrays of the
  state of a loop it owns are blocks of their own for LLVM, the roots and
  divisions of a split `fold` kept in pairs (D731); a loop of tail calls
  that updates arrays of its state in place is left to LICM, which keeps
  them in registers from one iteration to the next (D744).
- The memory of the server of HTTP barely grows with its connections:
  its table holds the connections with a request not yet complete, a turn
  answers 16 connections at most, the allocators carve the first blocks
  of a class of a thread by its own needs; the loops of `serve` share one
  listener, each connection given to the loop that has the fewest (D736 to
  D741). On 2 cores, from 16 to 1024 connections: 868 to 968 KiB (0.9.0:
  1.0 to 3.1 MiB), 5 to 7 % more requests a second, the latency of 99 %
  with 16 connections 46 us in six rounds alternated with nginx (52)
  (D742, D743, D745).
- No regression left by them (D743): a loop of a server with 16
  connections or more tries its connections for at most its mean work
  before it sleeps (on 4 cores its loops slept between requests, the
  latency of 99 % 11 % above 0.9.0), loops that outnumber the processors
  ask for slices of 100 us; `filter` compresses the elements it keeps in
  registers instead of storing them by a masked compress, which made
  later loads wait (`replaceAll` 12 % slower where its blocks fell); the
  first blocks of a class of a thread are taken from a run of 32 at the
  places they had before (`textResponse` 27 % slower at 4 of 12
  placements of its texts). In 8 rounds alternated with 0.9.0 on 2 and 4
  cores (D745, at the release): as many or more requests a second (-0.7
  to +8.4 %), the latency of 50 % at most 3.9 % above and that of 99 %
  never above, the CPU time of a request the same.

## 0.9.0 — 2026-11-19

Faster and smaller programs, and a faster compiler: the language is the
same, no name removed. Two programs written plainly, a ray tracer ported
from Rust (`bench/rtiow`) and the word count of benhoyt/countwords
(`bench/countwords`), showed where the compiled code copied or kept memory;
each change is general, measured on the Benchmarks Game and the forms of
`bench/primitives` too.

- Large values given to and by recursive functions stay in memory, at the
  place the caller gives; a state written over the one given; the state of
  a loop of tail calls kept where it was given (D679 to D681, D687, D693
  to D696). rtiow on one thread 17.8 to 6.98 s (Rust 7.04 s), on eight
  0.86 s (Rust 2.78 s).
- Nodes of recursive types: a node holds the slots of its own variant
  alone, a task counts only the nodes its iteration made, no text in a
  node of a region (D678, D682 to D684).
- Texts: written to a file by parts as they are made (D686, D727), texts
  of up to 16 bytes compared without a call (D699, D708), texts of 1 to
  56 bytes in a region of their own, blocks of 16 to 64 bytes (D718), the
  runs of a class of bytes found without the engine of regular
  expressions (D690).
- `countBy` of texts by a table written in Isocron, in compact arrays: its
  input read once, by parts from the standard input (D697, D698, D702,
  D709, D725). countwords 0.222 to 0.167 s, the fastest of its programs in
  C, C++, Rust, Zig and Go, its peak 17.1 to 4.6 MiB (Rust 6.1).
- The pure values of the statements of an action computed in the
  statement that reads them when no effect lies between (D701, D703).
- `argsort`, `sort` and `sortBy` of integers of 64 bits by a radix sort
  written in Isocron, two arrays where the runtime took four (D724):
  `sort` of integers -37 %. The gather of a sort moves the elements of an
  array that dies (D706, D717), in its own place (D726); the first
  elements of an array that dies are that array (D720).
- A value is freed right after the last read of the rest of its scope, not
  at its end (D720, D723); the last call of an action that gives nothing
  is a tail call (D719).
- The allocator: a medium block kept too large is cut for a request, the
  refills of a small class start from one block (D721); the first chunk of
  the arrays in pages of 4 KiB (D688).
- The compiler: the cycles of the calls found once, types that share
  their parts, the children of a node without a block of the heap, copies
  and frees of large values by functions of their own, a large module
  compiled in parts on several threads, the compiler on a thread of a
  large stack (D692, D710 to D716): the front end of the largest program
  of isocron-ui 39 to 7.2 s, its code made by LLVM on several threads.
- Windows: the wheel turned across, a character typed with Alt, the icon
  of a program (D674, D675, D677).
- Measured and refused (time for memory): small pages for the medium
  blocks (D707, D722).
- A text written by parts again when the values of its lines are
  computed in the statement of the write (D727: rtiow 3.0 to 1.0 MiB on
  one thread, Rust 3.2); a loop given a copy of a literal is still a loop
  (D728: pidigits, slower and 30 times larger since 0.8.0, 275 to 8.2 MiB).
- `bench/regress.py`: the A/B of two compilers over the corpus, countwords,
  rtiow and the primitives (times, peaks without huge pages, outputs),
  run before each push (D727).
- Known: n-body slower since 0.8.0 (D653, its state updated in place: its
  loop no longer in vectors; D729), not yet fixed: 2373 ms against C
  1944 (D730), the fastest on 9 of the 10 programs of the Benchmarks Game.

## 0.8.0 — 2026-11-13

What a library of graphical interfaces written in Isocron
([isocron-ui](https://github.com/jbillard/isocron-ui), after GPUI) asked of
the language, its compiler and its standard library: windows of Windows,
Unix sockets and shared memory, the system known when a program is built,
and a state passed from function to function updated in place rather than
copied. Each defect it met in the compiler is fixed here. The language is
the same; no name removed.

- The module `win32`: a window of Windows (on a thread of its own), its
  events, the image it shows; its title, its size in units of 96 dots per
  inch (multiplied by the density of the screen), the shape of the
  pointer, the clipboard, a box of messages, the path of the program; a
  window resized with the image of its new size; `win32.openWith` asks
  its edges and its buttons (resizable, minimizable, maximizable). Its
  calls of the system are made by the compiled program, no function of
  the runtime (D636, D641, D643, D645, D646, D649, D666, D668, D669).
- `iscc build --subsystem windows`: a program of Windows without a
  console (D640).
- The module `unix`: Unix sockets (a path or a name of the abstract space
  of Linux), descriptors passed with bytes, memory shared, `poll`,
  `writeFd` (its reader gone, an error and not the signal `SIGPIPE`)
  (D632, D650).
- `sys.platform()` is known when a program is built: a condition on it
  keeps the branch of the target's system alone, the other one neither
  checked against the target nor compiled (D635).
- `~`, the complement of the bits of an integer, as in TypeScript (D633).
- `@noInline` and `@cold` are taken on a function that takes a function
  (D648).
- A state (a record of arrays, a tuple) given from function to function
  and changed by `{ ...st, f: g(st.f) }` is updated in place: its parts
  are taken where it is read for the last time rather than copied, through
  loops, cycles of functions, the parts of its parts and the results of
  calls (D653 to D667). A machine of Lua written in Isocron no longer
  copies its whole state at each operation.
- `concat` moves the elements of the arrays it reads for the last time
  (texts, records, arrays of them) rather than copying them (D638); the
  array of a loop is given by its callers rather than copied at each call
  (D644); a parameter is given to a function that is called rather than
  inlined (D637).
- A parallel loop no longer waits for a thread of the pool that has not
  started: a loop of 0.28 ms took 4 ms when one processor was busy
  (D651).
- Vector code: a tuple of scalars made and taken apart inside it, a field
  of a record of the context (D634).
- Fixed: a value freed at once was freed again before a tail call (an
  invalid free, D639); a field replaced by an array of another length kept
  the old length (D642); a `concat` taking its array in one branch of an
  `if` made a module LLVM refused (D647); a local of the type checker
  named after a field `text` hid the insertions of a template literal
  (D652); the accumulator of a `fold` had the type of its first value (an
  array growing from `[]` read with the length 0, D658); the payload of a
  variant read out of its node was taken for new memory (D663); a program
  for Windows that computes `%` of floats did not link (`fmod`, D664); the
  booleans of an array read under a mask were bytes (a module LLVM
  refused, D672).

## 0.7.0 — 2026-11-10

The first step of the runtime written in Isocron is complete: every part of
it that Isocron runs at least as fast as Rust is Isocron code; the 135
functions still written in Rust are listed in
`crates/isc-runtime/frontier.txt`, a list a test lets only shrink.
Compilations are faster: a program reads and checks the part of the
prelude it reaches. The language is the same; no name removed.

- `lastIndexOf`, `replace` and `replaceAll` of texts, `Number` of a text
  and the readers of CSV (`parseCsvF64`, `readCsvF64`, `tryReadCsvF64`)
  are written in Isocron: the same values and messages; `lastIndexOf` 13
  to 94 % fewer instructions, `Number` 34 to 86 %, the readers of CSV 65
  to 71 % (each field read once), `replace` 11 to 98 % and `replaceAll`
  23 to 96 % (`$` patterns 96 to 98 %); `replaceAll` of a needle of 3 to
  16 bytes stays the runtime's; a program that calls them takes longer to
  compile (D626). A search from the end (`fold(iota(n), init,
  (a, i) => c ? i : a)`) runs by vectors.
- `@noInline`: a function compiled once and called, never inlined, its
  calls as likely as the code around them (`@cold` without "rarely").
- Faster compilations of programs that read CSV texts (−37 to −56 %
  instructions of the compiler for one `parseCsvF64`) or call `replace`,
  `replaceAll` and `lastIndexOf` (−10 to −50 %): their rare paths and the
  reading of CSV are compiled once in the module of the prelude, whose
  tasks and loops are now named the same in every program (D627).
- `exp`, `log`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2` and
  `pow` (and `x ** y` of a floating `y`), of `f64` and `f32`, are written in
  Isocron: musl's algorithms, the same bits as before for every input
  (every input of each function of one `f32` compared), their common path
  inline where they are called, no longer a call of the runtime: 2 to
  58 % fewer instructions a call, up to 73 % fewer cycles; a chain of
  calls of `exp` or `log`, each on the result of the one before, 0.6 to
  1.8 % slower (D628). A program that uses them takes longer to compile
  (the code of their common path compiled in it).
- Faster compilations: the places of the declarations of the prelude are
  found when iscc is built, and a compilation parses and checks the
  functions of the prelude its program reaches, not the 5989 lines of it:
  an empty program checked in 1.8 ms instead of 12.1, a hello compiled
  with 49 % fewer instructions of the compiler (139.7 million against
  273.6), the same executables (D629).

## 0.6.0 — 2026-11-10

The runtime starts to be written in Isocron. On Linux the small blocks of a
program come from an allocator written in Isocron; the texts of integers
and floats, `toFixed`, the `print` of floats, the readings of integers and
floats, the pads, `join`, the cases, `trim`, `indexOf` and `includes` are
code of the prelude or of the code generator instead of Rust, each at least
as fast as its Rust version and most of them much faster; `floor`, `ceil`,
`trunc`, `round` and `abs` of floats are instructions of the processor. The
parts that no program inlines are compiled once for a compiler and a
target and kept in the cache of the user. The ten programs of the
Benchmarks Game: the fastest on 10 of 10. The language is the same; no
name removed.

- On Linux, the blocks of 1 to 1024 bytes of a compiled program come from an
  allocator written in Isocron (in the prelude), its fast paths inlined in
  the generated code: a block taken and given back runs 10 % fewer
  instructions; larger blocks, Windows and WebAssembly as before (D605).
- `padStart`, `padEnd`, `join`, `toUpperCase` and `toLowerCase` are made by
  the generated code and the prelude, no longer by the runtime: 21 to 85 %
  fewer instructions a text (D606, D607, D608).
- Fixed: under `iscc run`, a padding to a width near the least `i64`
  overflowed (D606).
- `toFixed` and `print` of a float are written in Isocron: 19 to 95 % fewer
  instructions (D610).
- `parseF64` and `tryParseF64` are written in Isocron: the same values, bit
  for bit, with 5 to 83 % fewer instructions a text (decimals twice as
  fast, texts of many digits three times); a program that reads a float is
  43 KB larger (D614).
- `Math.floor`, `Math.ceil`, `Math.trunc`, `Math.round` and `Math.abs` of a
  float are instructions of the processor, on 8 `f64` or 16 `f32` at once
  in a `map`: 92 to 97 % fewer cycles an element (D613).
- The parts of the runtime written in Isocron that no program inlines (the
  rare paths of the allocator, of the texts and of the readings of floats)
  are compiled once for a compiler and a target, at its first `build`
  (about a second), into `$ISC_CACHE_DIR` (by default
  `$XDG_CACHE_HOME/isocron`, or `~/.cache/isocron`;
  `%LOCALAPPDATA%\isocron\cache` on Windows), and linked with each program
  after; `ISC_PRE=inline`, or no place to write, compiles them in each
  program (D611, D612).
- Under `iscc run`, the readings of numbers, `trim`, `indexOf` and
  `includes`, now written in Isocron, keep a native form in the
  interpreter: as fast as before (D616).
- For Windows, the functions of a program use the calling convention
  `fastcc` instead of `tailcc`: a mutual tail call is made where the
  signatures allow it, an ordinary call otherwise (LLVM could not build
  for Windows a program that used `indexOf`) (D620).
- `iscc ir` does not show the functions of the allocator of the runtime,
  present in every program (D605).
- `@requireTail`, `@requireNoAlloc` and `@cold` are accepted before an
  `action` (D605).
- `sort` and `sortBy` of texts whose source is read again after them, and the
  other arrays of texts made of texts that live longer, no longer copy their
  texts: `sortBy` of short texts 2.6 times faster, `sort` of texts 17 %
  faster; the building of a `Map` with texts as keys copies each key twice
  instead of four times (D555).
- `lines`, `split` and `readStdinLines()` make views of their text when it
  outlives them: no byte copied (k-nucleotide 6 % faster, 24 % less memory)
  (D556).
- A large array of texts freed out of the order of their places (the texts of
  a sorted array) frees them in that order, so that the texts made after it
  lie in order: after a sort of 300000 texts, making texts 2 to 3 times
  faster (D557).
- `sha256.digest` 17 % faster on large messages: its schedule made first, its
  rounds eight at a time (D560).
- The body of an HTTP response read in many pieces is joined with each byte
  copied about three times instead of log2(n) times: a chunked body of 64 KiB
  26 % faster. A tail call that passes a part of a borrowed parameter (the
  tail of a list) is now a jump even when values are freed after it (D561).
- `mapParallel` takes the rows of an array of arrays and may return arrays
  (the rows of an array of arrays), as `map` does (D562).
- A recursive function may receive a lambda that reads functions of its
  context which read values of their own (D563).
- The `unsafe` code of the runtime is justified operation by operation and
  checked by the compiler on every target (Linux, Windows, WASI): every unsafe
  operation in a block with its reason, every unsafe function with its
  contract, both lints denied (D564 to D569).
- `readWord(b, at, n)`: the `n` bytes (1 to 8) of an array of bytes from
  `at` as one `u64`, little-endian, checked once and compiled to one or two
  loads (D580).
- A function of a table element computed once per element (D230) is no
  longer computed at elements the program never reads when it can panic
  there (`readWord`, `repeat`, `toFixed` and other operations of strings):
  such a program panicked wrongly (D581).
- `parseI64` is written in Isocron (the prelude), the first function of the
  runtime moved out of Rust: the same answers and panics, 6 to 17 % faster
  than the Rust version on its micro-benchmarks and up to 16 digits, equal
  for 19 digits (D582).
- `tryParseI64` is written in Isocron too, on the reading of `parseI64`:
  20 to 34 % faster than its Rust version up to 16 digits (D586).
- The text of an integer (`toString`) is written in Isocron: 10 to 21 %
  faster than its Rust version; `leadingZeros(x)` for every integer type
  (D588).
- `trim`, `trimStart` and `trimEnd` are written in Isocron (45 % faster), and
  `slice` of a string is made by the generated code (D590).
- `repeat` is made by the generated code in a block of its final size (63
  to 93 % faster; a size past memory is a panic at once), as the text of a
  boolean; the Rust functions that the prelude replaced are removed (D591).
- The copy of a text, the concatenation of texts, their equality, their
  order, `startsWith` and `endsWith` are made by the generated code:
  concatenations 12 to 46 % faster, equal short texts 35 % faster,
  `startsWith` and `endsWith` of a text that is not a literal 15 to 18 %
  faster, copies 17 to 24 % faster. The buffer on the stack of a text only
  read is never across two pages (a text copied into it could take 11
  cycles more, by the place of the stack) (D592).
- Fixed: a `map` whose rows are borrowed by an `if` or a `match` between two
  arrays, or are the bytes of a text (`map(xs, (s) => bytes(s))`), freed
  their memory twice (a panic of the allocator at the end of the program,
  or corrupted memory); a `map` of rows computed, read by another `map`, a
  `fold` or a `count` without being named, lost every row. A row of another
  length panics at the same place compiled and interpreted. A `scan` of
  rows and a `filter` of rows kept as an array are refused by the compiler
  with their name instead of an internal error (D593).
- `findIndex` among bytes tests an array of 16 to 63 bytes, and the end of
  a longer one, by vectors of 16 bytes where it tested one byte at a time:
  a byte sought in a line of 60 bytes 6 times faster, `trim` and
  `json.quote` of escaped texts 8 % faster. A search over `iota(n)` whose
  predicate reads an array at its index (`b[j] == x && b[j + 2] == y`) is
  made by vectors too (D595).
- `indexOf` and `includes` are written in Isocron: 12 to 76 % faster in a
  line of 60 bytes, 25 to 83 % faster in a long text, in linear time
  whatever the texts (D596).
- The text of a float (`toString` of a `f64` or a `f32`, templates, the
  numbers of `json`) is written in Isocron: the same texts with 48 to 87 %
  fewer instructions (D597).
- Fixed: the memory report listed the inside of functions of the prelude
  at the line of their call (`bounds b[0]` and a call of `$parseRest` for
  `parseI64("12")`); it lists again only what the program does (D598).
- `@cold`: a decorator for a function rarely called, compiled once and
  called, its calls unlikely (D584).
- A recursive or called function tests its stack without calling
  `__tls_get_addr` nor setting a frame pointer (D583).
- `[a, b]` first in a choice is a tuple where the other branch is one, as it
  is second: `const r = c ? [0u64, 1u64] : f();` with `f` returning a tuple
  is no longer refused (D585).

## 0.5.0 — 2026-11-09

The targets without a C library: a program for Windows imports only
`kernel32` (its arguments in UTF-16, the DLLs of the network and of TLS
loaded at their first use), a target with Microsoft's ABI that links the
static libraries of Visual Studio, WebAssembly without wasi-libc (the
runtime's own heap and threads), the relocations of static programs for
Linux checked at their build, and an allocator that checks the blocks of a
program (`ISC_ALLOC=check`). ARM64 set aside. The same results.

### The targets

* Windows: programs without a C library, importing only `kernel32` (132 functions of 7 DLLs before); their arguments read in UTF-16, any character; the DLLs of the network and of TLS loaded at their first use; a start about 35 % faster (D541).
* `--target x86_64-windows-msvc`: Windows programs with Microsoft's ABI, linked by LLD as `link`; static libraries of Visual Studio linked with Microsoft's C runtime, static, found in `LIB` (D542).
* `wasm32-wasi`: programs without wasi-libc, the functions of WASI called by the runtime, its own heap: binary-trees 44 % faster under wasmtime (D543).
* `wasm32-wasi-threads`: the threads started by the runtime through `wasi.thread-spawn`, without wasi-libc's pthread (D544).
* Static programs for Linux: their relocations checked at their build (D545).
* ARM64 set aside (D540).

### The runtime

* `ISC_ALLOC=check`: the allocator checks the blocks of a program (freed twice, written past their end or after their free, not freed at the end of `main`); the tests of the allocator without C (D546).
* `parseI64` reads a sign and up to 8 digits at once, without a loop: -40 % for numbers of 7 digits; up to 16 digits without `str::parse` (D539).
* A program that added a text to a standard input of 8 MiB or more read from a file (mapped, D257) ended on "invalid free" when the allocator had served a block before: the mapped input has no room, it is copied (D529).

### The compiler

* `sort` and `sortBy` of an array read for the last time move its elements instead of copying them: `sortBy` of 4096 texts 31 % faster (D548).
* `concat(a, b)` grows the block of `a` when `a` is read there for the last time: an array accumulated by `concat` no longer copied whole at each step (100000 steps 3777 -> 432 ms, D533).
* Texts compared by their first 8 (or 4) bytes before a call: `==` and `<` of texts -45 to -55 %, `sort` of texts -28 %, a key of text in a map -29 % (D532).

### The standard library

* `serve`: the head of each response made as one text continued in its block, the headers of a request read in one pass, the head of a request checked as UTF-8 once: -4 %, -4.5 % and -3.5 % of the work of the program a request (D534, D536, D537); 112 to 125 % of nginx on 2 cores (D535).

### The measurements

* The hypotheses behind choices measured: the reason of V = 32 (D549), the alignment of the runtime (D550), the faults of a file in a tmpfs (D551), the prefetcher of pairs of lines and the aliasing of 4 KiB (D552), a core whose sibling sleeps (D553); the lock of `print` (D538) and the place of code (D539).

## 0.4.9 — 2026-11-08

Every function of the standard library at most 3 times its floor but two
bound by the representation of texts: `json.parse` 4.04 -> 3.00 and
`json.decode` 3.58 -> 2.80 times their floors. The functions too large to
be inlined decided one at a time, no literal given to the allocator, the
maps of a few heavy elements made where they are. The same results.

### The compiler

* A `map` of at most 4 elements that are loops of their own is made where
  it is when the loops run one task after the other (one thread, or inside
  a parallel loop), without a task: `json.parse` 599 -> 510 ns a record
  (below 3 times its floor), `json.stringify` -13.7 %, `json.encode`
  -7.2 % (D520).

* A text taken out of a tuple, or freed as a part of one, that is a
  literal of the program is not given to the runtime, wherever it is
  freed: `json.decode` 285 -> 263 ns a record (2.87 times its floor),
  `sys.normalize` -3.6 % (D518, D519).

* The functions too large to be inlined are decided one at a time, the
  smallest first: a function no longer counts those it calls that are
  called rather than inlined. The comparison of keys of a decoder of
  `json` inlined: `json.decode` 325 -> 287 ns a record, `json.parse`
  -3.5 %, `sha256.digest` of 55 bytes 425 -> 379 ns (D517).

## 0.4.8 — 2026-11-08

`findIndex`, a search that stops at the first element found, by vectors;
texts appended by the compiled code; a tuple of an `if` taken apart; a
`scan` reading several arrays by vectors. `json.quote` of escaped texts
below 3 times its floor, `json.parse` and `json.decode` faster. The same
results.

### The language

* `findIndex(x, p)`: the first index whose element satisfies `p`, or -1,
  `p` not called past it; by vectors of 64 bytes when `p` cannot fail
  (D505), the first 8 bytes one at a time (D512). The searches of `json`
  by it: `json.decode` 396 -> 346 ns a record, `json.parse` 789 -> 726
  then -4 to -7 %, `json.quote` of a text of 300 bytes 330 -> 93.

### The runtime

* A part of at most 16 bytes appended to a text by one move of 16 when the
  block has room: `json.quote` of an escaped text 81.6 -> 74.2 ns, with
  its closing quote written with its last part (D508).

### The standard library

* The index of a JSON text without a backslash by two sums by prefix, by
  vectors: `json.decode` 346 -> 324 ns a record, `json.parse` 734 -> 698
  (D506).

### The compiler

* The room of the block of an accumulator of text read by the compiled
  code, no call when it holds the parts: `json.quote` of an escaped text
  66.5 -> 56.6 ns (2.86 times its floor), `time.format` 115.7 -> 102.0
  (D511).
* A chain of texts after an accumulator (`acc + a + b`) is written by the
  compiled code, a long part by one call of `memcpy`: `json.quote` of an
  escaped text 73.6 -> 66.6 ns, of a text of 300 bytes 89.6 -> 77.6
  (D509).
* A `scan` whose source reads several arrays by the index (several places
  that can fail) is read by vectors, a vector whose check fails computed
  again one element at a time (the same panics): 1.29 -> 0.24 ns an
  element (D507).
* A tuple made by an `if` whose branches make new tuples is taken apart
  where it is destructured: its parts moved, not copied. `json.decode`
  442 -> 395 ns a record (D504).

## 0.4.7 — 2026-11-08

Maps found by hashes, numbers sorted by their bytes, `toFixed` and `print`
of integers faster, a `map` of a zip made one loop; the audit of every
group of forms against its floor done. The same results.

### The language

* A map keeps an index of hashes of its keys (fixed hashes, the same bits
  everywhere): `get` of an integer 56.1 -> 4.1 ns, of a text 167.7 -> 20.1
  ns; built in O(n) (D492).

### The compiler

* `map(zip(a, b), (p) => ...)` reading its pairs by their components is
  one `map` over `a` and `b`: its sum 0.56 -> 0.11 ns an element (D495).
* `print` of an integer writes its digits and its newline in one call:
  26.7 -> 24.9 ns a line (D498).
* The tasks of a fill that reads a `filter` by windows write 16 KiB too:
  reverse-complement 27.5 -> 23.6 ms (D490).

### The runtime

* `toFixed` from the integer and the power of two of the double, up to 18
  decimals: 1609 -> 49 ns (D487).
* `sort` and `sortBy` of numbers and booleans by their bytes (radix) from
  64 elements: integers -70 %, a key of a few values -63 % (D488).
* `countBy` counts by value the keys below the number of keys, its table
  sized from the start: 9.7 -> 3.5 ns an element (D492, D494).

### The measurements

* New groups of microbenchmarks with their floors in C: numbers, sorts,
  maps, arrays, control and calls, the standard streams (`run.py` gives
  the last its input and output) (D487, D488, D492, D495, D497, D498).
  Every form of them at most 3 times its floor but `sortBy` of texts, bound
  by the representation of texts (1.24 times C with it, D488).
* Floors beaten by Isocron found wrong and made faster (loops of GCC with
  one accumulator, a shift for an addition, scalar Collatz and others).
* A measure of the Benchmarks Game during the maintenance of Plex found
  slower for every language, measured again on a quiet machine (D488,
  D489).

## 0.4.6 — 2026-11-08

A search from the end for texts, the short texts of templates copied in
their code, integers padded by zeros from the table of pairs; the same
results.

### The language

* `s.lastIndexOf(t)`: the byte index of the last `t` in `s`, -1 if none,
  the length of `s` for an empty `t` (as TypeScript); a byte in a short
  text by windows of 16 from the end (D482).

### The compiler

* A text of at most 64 bytes in a template is copied in its code by moves
  that overlap, without a call: `strings.concat` -17.6 %, `time.format`
  125.6 -> 112.1 ns, `json.message` -13 % (D478).
* Integers padded to 3 and 4 digits by zeros are written from the table
  of digit pairs: `time.formatDateTime` -5 % (D477).

### The library

* An HTTPS server on Windows keeps its key in the store of the machine
  when it may: started before a session of its user opened with a
  password (by `ssh` with a key, a task, the first seconds after a start),
  SChannel refused the key of the user, `0x8009030d` (D485).
* `path.basename` -20 %, `path.extension` -14 %: the last `/` found by
  `lastIndexOf` (D482).
* `http.parseUrl` tells its scheme by its bytes, without a text in lower
  case: -4 % (D472).

### The measurements

* `json.parse` and `json.decode` measured against C with the
  representation of Isocron (D471); the waiting of reverse-complement and
  the 17 cycles of n-body measured again on the code of 0.4.5 (D475).
* Rejected after measure, their guards kept as tests: the decoder of
  `json` in one pass (D474), the parts of a path searched from the end
  one byte at a time (D479), the escapes of `json.quote` found by
  `filter` (D481).
* The checks of `publish.sh` read the whole file (D469).

## 0.4.5 — 2026-11-07

Faster texts, dates, paths and numbers of the library, by general changes
of the compiler, the runtime and the modules; the same results.

### The runtime

* A double is written by Schubfach, the text of Rust's `Display` kept
  (`print`, templates, `toString`, `json`): `json.stringify` 368 -> 284
  ns, `json.encode` 115.7 -> 88.4 ns (D467).
* A byte is searched in a text of at most 64 bytes by windows of 16:
  `includes` -19 %, `indexOf` -11 % (D466).
* Texts added to a text are copied by moves, the room of its block read
  inline: `json.quote` of escaped texts -19 %, `time.format` -16 % (D459).
* A parallel loop on one thread runs at once (D460).

### The compiler

* `padStart` and `padEnd` of a text only read write it on the stack:
  10.2 -> 5.7 ns (D458).

### The library

* `http.httpDate` 56.9 -> 37.7 ns: its fields from the table of digit
  pairs, its day of the week from the days (D461).
* `time.format` adds each field with its text in one template (D462).
* `sys.readText` checks ASCII by vectors before its decoder: 6.4 -> 3.2
  µs for 4 KiB (D463).
* `path.normalize` reads its parts by their places: 165 -> 90 ns (D464).

### The measurements

* Floors that did less than their programs, corrected: two that GCC had
  emptied of their blocks (D455), `http.message` and `time.format` that
  wrote constants the programs read at run time (D457, D462); the writes
  of the others kept from the compiler (D456). `sys.isAbsolute` explained:
  Isocron equals C on the layout of an array of strings (D465).

## 0.4.4 — 2026-11-07

A fix of the checks of UTF-8 of the library: one request could end a
server of `http`. Upgrading is advised for every program that serves
HTTP or HTTPS, or reads texts from the network or from files.

### Fixed

* The modules `http`, `sys` and `json` checked bytes as UTF-8 by the
  classes of their bytes only: they took an encoded surrogate (`ED A0 80`),
  the overlong forms of three and four bytes and the characters above
  U+10FFFF, which `stringOf` refuses, and it panicked (D451):
  * the server (`serve`, `serveOn`, `serveAction`, and over TLS): one
    request with such bytes in its head ended the program; it is now
    answered 400;
  * the client: such bytes in the head of a response panicked; now
    `Malformed("the head is not text")`; `text` of such a body panicked;
    now `?` for each byte from 0x80;
  * `sys.readText` of such a file panicked; now the error `not UTF-8`.

### The compiler

* Bytes whose largest value is known below 0x80 (a table of ASCII, `&`,
  `>>`, the branches of an `if`) are given to a text without checking
  them: `sha256.hex` 14.3 -> 7.2 ns (D450).
* A count of bytes takes 64 of them at a time on AVX-512 BW, from a
  boundary of 64 bytes over 1 KiB: `http.text` of 1 KiB 63.2 -> 53.3 ns,
  `json.quote` of a name 6.8 -> 5.0 ns (D452).

## 0.4.3 — 2026-11-07

A fix of the memory of the texts on the stack, and faster texts, dates,
addresses and errors by general changes of the compiler and the runtime.
The Benchmarks Game measured again: the fastest on 10 of 10 (D447).

### Fixed

* A text written into a buffer on the stack (D404) could be freed as a
  block of the heap: the table of these texts was keyed by the names of
  registers, which a task emitted inside the function numbers again; a
  text of the task under the same name took the function's out (D442).

### The compiler

* A component of a new tuple that dies with it is moved out, not copied:
  `http.textResponse` 22.5 -> 13.9 ns (D434).
* The integers of one or two digits of a template, and those padded to two
  digits by zeros, written by their bytes: `http.httpDate` 82.4 -> 57.1
  ns, `time.formatDateTime` 73.8 -> 51.7 ns (D441, D446).
* A count of bytes ends in one masked vector on AVX-512, a short one too:
  `json.quote` of a name 9.7 -> 6.7 ns, `json.message` 13.0 -> 8.4 ns
  (D437, D443).
* A value of a sum type frees the fields of its variant only:
  `http.parseUrl` 108.2 -> 63.2 ns with D445, `sys.ioError.message` 45.6
  -> 12.6 ns (D448).

### The runtime

* The ASCII prefix of a text checked 64 bytes at a time, a short text
  without `from_utf8`: `http.text` of 1 KiB 90.4 -> 74.8 ns, the server
  -1.8 % a request (D436, D440).
* A null pointer freed at once (the fields of the other variants of a sum
  type, D445).
* `sys.envAll` sorts its names measured once (D435).

### The measurements and the tests

* A microbenchmark and a floor for each of the 91 functions of the library,
  by its name: `http.serve`, `https.serveTls` measured by a client, the
  authorities of the system by `SSL_CERT_FILE` (D431).
* `net.lookup` tested on Windows against a server of DNS of the machine
  (D439).
* The waiting of the threads of reverse-complement and the cycles of
  n-body measured again (D432, D433).

## 0.4.2 — 2026-11-07

Faster pidigits, reverse-complement and k-nucleotide by general changes of
the compiler and the runtime, a Windows console in UTF-8, and each
function of the library with a tested example, run on Windows too, and a
microbenchmark against its floor. The Benchmarks Game measured again:
the fastest on 10 of 10, reverse-complement 32 -> 27 ms, k-nucleotide 677 -> 622 ms (D429).

### The compiler

* `z + x * y` and `z - x * y` of bigints in one pass with ADX: pidigits
  337.2 -> 298.3 ms (D406).
* The keys of a count hashed once, in their own vector loop, and only the
  first line of a key probed in the fast loop: k-nucleotide 682.7 ->
  638.8 ms (D417, D418).
* The counts of a later `filter` over the ranges of an array made by
  blocks in the pass of an earlier one over that array, given to a
  variant of the function that filters: reverse-complement reads its
  input twice, 31.9 -> 27.7 ms (D426).
* A join read once in order by a `map` of its bytes is never made: its
  bytes gathered 16 KiB at a time and mapped; k-nucleotide 632.1 -> 615.0
  ms (D428).
* A loop inside a task writes no line that the other threads read: the
  server -3.9 % of user cycles a request (D410).

### The runtime

* A join of 1 MiB or more made by ranges of its strings in parallel
  (D427).
* The output to a Windows console and the input from it in UTF-8
  (`WriteConsoleW`, `ReadConsoleW`, D408, D409).

### The library

* `sys.envAll` in the order of the bytes of the names, as documented: a
  name followed by a byte below `=` came before its own prefix
  (`ProgramFiles(x86)` before `ProgramFiles`, D423).
* `net.resolve` cuts into words only the lines of `/etc/hosts` that hold
  the name: 5609.7 -> 4431.3 ns (D413).

### Windows

* The MSVC ABI at the boundary of a DLL, tested on Windows: functions of
  DLLs built by Microsoft, and import libraries in the format of
  `lib.exe` given by `--link` (D425).

### The documentation

* A tested example in the guide for each of the 91 functions of the
  library (D421); the programs of the guide also run on Windows, with the
  same output (D422).

### The measurements

* A microbenchmark and a floor for each function of the library, by its
  name or through the one that is it: the client of `http` and the
  functions of `net` (D412 to D414), the numbers of `json` (D415), the
  server of `https` (D416), the server API of `net`, `setTimeout`,
  `closeWrite`, `startTls`, `requestWith` (D424); `results/primitives.md`.

## 0.4.1 — 2026-11-07

Faster texts, in the library and in the compiled code: a text that its
scope only reads written on the stack, tables of names kept as data of
the program, and each pure function of `json`, `sha256` and `http`
measured against its floor.

### The compiler

* A text that its scope only reads, made by a concatenation or a
  template, is written into a buffer of 128 bytes on the stack when it
  fits: `http.message` 13.1 -> 6.5 ns, a concatenation 6.2 -> 3.1 ns
  (D404).
* An array literal of string literals is data of the program, read
  without an allocation: `http.httpDate` 138.2 -> 98.8 ns (D401).
* `stringOf` takes the block of its bytes at their last use:
  `sha256.hex` 27.1 -> 20.9 ns (D399).
* A count of bytes by the masks of its condition, 32 bytes at a time:
  `http.text` 151.1 -> 89.9 ns (D396).

### The library

* `http.headerOf` and `http.header` compare the names of headers byte by
  byte, the case of ASCII ignored (RFC 9110): 378.8 -> 19.1 ns (D395).
* `json.quote` in one pass: a text to escape 273.4 -> 96.3 ns (D397).
* `time.format` in one pass, each field written into the text: 455.2 ->
  203.3 ns (D398, D403); `http.httpDate` writes its fields by their
  digits (D402).
* `sys.envAll` 4634 -> 1882 ns: its entries measured by vectors, checked
  as UTF-8 by words, copied once (D400).

### The runtime

* `strlen` one aligned vector at a time (D400).

### The measurements

* A microbenchmark and a floor for each pure function of `json`, `sha256`
  and `http` (`results/primitives.md`, D394); the floor of `envAll` sorts
  its entries as `envAll` does (D400).

## 0.4.0 — 2026-11-06

One `serve` and one `map` for a pure function or an action, a loop of
events on each core, and faster code. The Benchmarks Game measured again:
the fastest on 10 of 10, each program below three times its floor, against
floors closer to the machine (D390, D391). A version 0.4.0 (as Cargo
counts): names of 0.3 are removed.

### The language

* `mapParallel(x, f)`: an action applied to each element at the same time
  on the threads of the pool, the effects of one application in its order,
  none between two (D373).
* The purity of a lambda is inferred: written where an action is expected,
  it is an action only when its body has an effect (D386).
* `isPure(f)`: whether the function received is pure, a constant of each
  compiled call; in the first branch of `if (isPure(h))`, `h` is a pure
  function (D386).
* `map(x, f)` takes an action in an action: applied to each element in
  order, once each; a pure function still in parallel (D387).
* A lambda that reads a function of its context can be given to a
  recursive function (D387).
* **Removed**: `mapAction` (use `map`).

### The library

* `http.serve`, `serveOn`, `serveServer`, `https.serveTls`, `serveTlsOn`
  take a pure function or an action (D386); under Linux `serve` runs a
  loop of events on each thread of the pool (`SO_REUSEPORT`, D374), with
  either handler (D385). On 2 cores, 104.9 to 116.6 % of nginx from 16
  connections on, a handler that is an action as fast as a pure one
  (`results/http_servers.md`).
* **Removed**: `http.serveAction`, `serveActionOn`, `serveActionServer`,
  `https.serveTlsAction`, `serveTlsActionOn` (use `serve`, `serveOn`,
  `serveServer`, `serveTls`, `serveTlsOn`).
* `time.now` by the vDSO, 149.7 -> 20.7 ns (D360); `sys.env` without a
  block of the heap, -47.8 % (D370).

### The compiler

* Templates written in their one block, their integers never made as
  texts, their literals constants: `formatIso` 215 -> 82 ns (D359, D363).
* Literals kept as strings without a copy (D361); a filter whose predicate
  may panic is vector code (D362); a concatenation with a literal and short
  copies by moves (D368, D369); the payload of a match on a temporary taken
  out of it (D367).
* A row of bytes that reads a table in registers in one vector of 64
  lanes: reverse-complement 40 -> 31 ms (D388).
* The quotient `(a * k + b) / c` of bigints from the leading words:
  pidigits 490 -> 338 ms (D389).
* An `iscc` on Windows links the runtime of the level of its processor:
  regex-redux 158.0 -> 113.4 ms on Windows (D382).
* The memory report names the arrays made by blocks and by windows (D383).

### The runtime

* Each parallel loop chooses the pool or the calling thread by its
  measured runs, the pool asleep sooner (D357).
* Small blocks moved between the caches of the threads by whole lists
  (D371, D372); no block for an allocation of 0 bytes (D379).

### The measurements

* The floors closer to the machine: tables of k-mers of 4 to 256
  counters, trees in the L3 cache, the next permutation of fannkuch-redux
  without a branch, its flips by eight chains (D390).
* A microbenchmark and a floor for every function of `sys`, `path` and
  `time` (`results/primitives.md`, D392).

## 0.3.2 — 2026-11-06

Actions as values, a server whose handler can act, and a server that
holds many connections. The Benchmarks Game measured again: still the
fastest on 10 of 10, each program below three times its floor (D356).

### The language

* An action can be given as an argument: its type is `action (T) => U`; a
  pure function goes where one is expected, a lambda written there may
  print, read or write; actions can have type parameters; the call of such
  a value is an effect, only in an action; each call compiled for the
  action it receives, no closure at run time (D352).
* The prelude: `forEach(x, f)` and `mapAction(x, f)`, an action applied to
  each element in order (D352).
* The message of an effect where none is allowed names the action and
  says why (a pure lambda, a `function`) (D352).

### The library

* `http.serveAction`, `serveActionOn`, `https.serveTlsAction`,
  `serveTlsActionOn`: a handler that is an action (it may print, read
  files, call other services), the requests answered one at a time in
  their order (D352).
* The server with many connections: a table of the connections by their
  numbers, only those that received bytes read: 1024 connections kept
  alive 67277 -> 158735 requests a second, as lighttpd; measured against
  the ceiling of the machine (the cheapest server known for the same work)
  under wrk: 57 to 85 % of the ceiling of one loop of events
  (`results/http_servers.md`, D353 to D355).

### The compiler

* Rule A: the accumulator of a tail recursion and the state of a loop
  owned, the left text of a concatenation written after it in its block: a
  string built piece by piece in linear time (100000 pieces 122.2 -> 3.7
  ms), `path.normalize` 229.85 -> 208.28 ns (D351, D354).

## 0.3.1 — 2026-11-06

A correction of 0.3.0: the example of the server in the README, and a
port listened to twice.

### Fixes

* The server of the README says where it listens and why it cannot
  serve, and returns 0 or 1 (it printed nothing: `serve` answers without
  end, its `done` could never show). Every example of the README is now
  run by the tests (D349).
* A port already listened to is `AlreadyExists` on Linux, on Windows and
  in the interpreter; under Windows a second server took the same port
  (`SO_REUSEADDR`, now `SO_EXCLUSIVEADDRUSE`) (D349).

### Faster

* `==` against a short literal compiled in place; the last index of a
  `fold` found from the end; `getenv` without a block of the heap:
  `path.basename` 25.64 -> 9.07 ns, `path.normalize` 335.43 -> 228.61 ns
  (D346).
* `toString(x).padStart(n, c)` of an integer written in one block:
  `time.formatIso` 314.00 -> 216.46 ns (D348).

## 0.3.0 — 2026-11-05

A standard library, to take programs of computation out of their input
file: modules shipped inside `iscc`, written in Isocron over a closed list
of primitives of the runtime, the same results in the interpreter and in
the compiled program, on Linux and Windows, refused at compile time for
WebAssembly where the target lacks what they reach (D322 to D343).
The Benchmarks Game measured again with them: still the fastest on 10
of 10, each program below three times its floor (D344).

### The library

* `sys`: the environment, the current folder, folders and files (exists,
  made, removed, renamed, listed, read and written), the errors as values
  (`IoError`); `path` (D323, D330 to D333).
* `time`: instants, dates and times of the calendar, ISO 8601, offsets
  (D334).
* `json`: read and written, `json.decode<T>` straight into a type of the
  program (its fields checked at compile time) and `json.encode` (D335 to
  D337).
* `sha256`: FIPS 180-4, the vectors of the NIST (D338).
* `net`: TCP, client and server; connections and listeners linear values,
  closed exactly once on every path, checked at compile time; names
  resolved (`/etc/hosts`, DNS) (D339).
* `http`: a client of HTTP/1.1 and a server `serve(port, handler)` whose
  handler is a pure function, the requests ready at once given to it by
  `map` in parallel (D340, D342).
* `https`: TLS by the library of the system, OpenSSL loaded at run time
  under Linux (only by the programs that use it, never among their
  libraries), SChannel under Windows; the client checks the certificate
  and the name, `ca` names a private authority (D343).

### The language

* A payload of a sum type holds an array of its own size; arrays of
  their own size, `T[]`, in records, tuples and function types (D335,
  D341).
* Type arguments of a call (`decode<Point[]>(text)`); sizes bound by the
  arrays of records and tuples of a parameter; branches of arrays of two
  sizes (D336, D337).

### The compiler

* `concat` of arrays made into memory by two copies; chains of strings
  and template literals in one block (D340, D342).
* Fixes found by the library: a slice of an array of tuples that own
  memory freed them twice (each element now copied); `count(rows, (r) =>
  r.id ...)` of records; `r.length` of a record with a field `length`
  (D342).

## 0.2.2 — 2026-11-05

Every program of the Benchmarks Game below three times its floor, the
cost of the machine (`results/floors.md`), and the fastest on 10 of 10:
regex-redux 129 -> 83 ms, fasta 11 -> 6 ms, k-nucleotide 863 -> 680 ms,
reverse-complement 42 -> 41 ms (D319: the lowest of 12 runs now).

### The compiler

* Rows of a `map` (lines of fasta): the whole rows at constant places, in
  one vector of 64 lanes when they are 33 to 64 bytes wide, an equality
  with the index and the remainders of their tables taken out of their
  loop; a table read at `x % c` copied with its period (D272 to D274,
  D318).
* An affine recurrence modulo a constant (`v.with(t + 1, (v[t] * a + c) %
  m)`) computed in parts from powers of its step (D292).
* A `filter` read only by arrays written by blocks made by windows; the
  index of a `fold` in vector code checked before its loop (D293, D297).
* String literals and the parts and bytes of strings read where they are;
  reductions of integers in one accumulator (D301, D303, D304).
* The text of a replacement by a regular expression given to it at its
  last use, written where it is when each match is replaced by as many
  bytes (D315).

### The runtime

* No C called by the runtime under Linux: the system called directly, the
  functions of memory in Rust (`isc-mem`), static programs without a C
  library, their start, threads and thread-local storage (D287 to D289).
* Regular expressions: fixed alternatives searched by lanes and groups of
  blocks of AVX-512, the parts of a search stopped at the next part,
  several parts per thread, each thread its range first, the sizes of a
  replacement from its search (D275 to D284, D306 to D314).
* `countBy` by tables of counts only, each key with its count in one word,
  looked for by lines of 8 slots (D317); the blocks of small keys counted
  in one loop (D296).
* The standard output by blocks into files; the decimal text of integers
  written directly; case, padding and replacement written once; the lines
  and parts of a text in one block (D298 to D305).
* The allocator: small blocks carved from spans of huge pages; the last
  2 MiB of a region without huge pages (0.25 ms less at the start of a
  program, D294, D316).

### The repository

* `bench/primitives/`: every form of the language against its floor in C,
  `results/primitives.md` (D301).
* The Benchmarks Game measured with the lowest of 12 runs (D319).

## 0.2.1 — 2026-11-04

The editors: `isc-lsp`, the language server, beside the compiler. The
compiler and the programs it makes are those of 0.2.0.

### The language server

* `isc-lsp`, beside `iscc` in the archives: the language server of
  Isocron, for every editor that speaks the Language Server Protocol. On
  the text as it is typed: the errors of the checker at their place, on
  hover the type of a name and the signature of a function with the
  comments above its declaration, the documentation of the functions of
  the standard library with a link to it, the definitions (also in an
  imported module), the outline (`docs/language.md`, "Editors").
* VS Code: the extension of `tools/vscode` (colors, the errors of `iscc
  check`, run, build, the IR, outline, definitions, the hover of
  `isc-lsp`): `isocron-0.2.1.vsix`, beside the archives
  (`code --install-extension isocron-0.2.1.vsix`, or **Install from
  VSIX...**).
* Neovim 0.10: `tools/neovim/isocron.lua`.

### The repository

* The README laid out again, with the logo and the icons of the project.
* `tools/release/publish.sh`: a release pushed, tagged and published on
  GitHub by one command, checked first.

## 0.2.0 — 2026-11-04

Isocron is the fastest on the 10 programs of the Benchmarks Game, measured
in Docker against the fastest programs in C, C++, Rust and Go on an Intel
Xeon E-2388G (`results/benchmarks_game.md`): n-body 1.897 s against C's
1.945 s, k-nucleotide 1.070 s against C++'s 1.176 s, reverse-complement
0.061 s against Rust's 0.067 s (they were behind in 0.1.0: 2.021 s, 1.603 s
and 0.104 s). The time each program still spends above the floor of the
machine is attributed in `results/floors.md`.

### Faster programs

* A `fold` over a small constant range whose body computes roots and
  divisions that do not read its accumulator computes them first, two
  elements at a time (n-body 1.979 -> 1.861 s on one core).
* `countBy` with many keys counts them by rounds scattered by their hash;
  the lines of a text are made by parts in parallel; the small blocks of
  the allocator are refilled by batches (k-nucleotide 1.607 -> 1.075 s).
* A large regular file given as the standard input is mapped, not copied,
  under a read lease: a program that writes the file meanwhile does not
  change what the reader sees (`docs/language.md`); the loops that fill an
  array give each thread a contiguous range; a `filter` skips the blocks
  that keep nothing (reverse-complement 0.104 -> 0.061 s).
* The functions and loops of the runtime are aligned, so that its speed no
  longer depends on the code placed before them.

The same results, to the bit, as with 0.1.x.

## 0.1.1 — 2026-11-04

* Programs for Windows keep only the functions of the runtime they use: a
  hello was 1.5 MB, it is 54 KB (regex-redux, which uses the engine of
  regular expressions: 1.52 MB -> 1.23 MB). The runtime for Windows is now
  built with one section per function, which the linker can drop one by
  one, as on Linux.
* `iscc --version`.
* Programs for Linux and WebAssembly are the same as with 0.1.0: the
  measurements of 0.1.0 stand.

## 0.1.0 — 2026-11-04

The first release of Isocron: a purely functional, strict array language for
raw CPU speed, with deterministic, bit-reproducible results.

### The compiler

* `iscc` for Linux (x86-64, any glibc from 2.28 on) and `iscc.exe` for
  Windows (10 and 11, x86-64), each self-contained: LLVM 21.1.8 and its
  linker are inside, with what they link programs with. Nothing to install.
* `iscc check`, `iscc ir`, `iscc run` (the reference interpreter) and
  `iscc build`, for the native system, `--target x86_64-windows`,
  `wasm32-wasi` and `wasm32-wasi-threads` (WebAssembly with WASI, with or
  without threads); `--isa` chooses the instruction set (SSE4.2, AVX, AVX2,
  AVX-512; by default, the CPU of the machine).
* Messages in colors with the line of the source; completion for bash, zsh
  and fish (`iscc completions`).

### The language

* Arrays, element-wise operations and reductions in a fixed order: the same
  bits for any number of threads, on every machine, and between the
  interpreter, native code and WebAssembly. No fast-math.
* Maps, strings in UTF-8, regular expressions, big integers, records, sum
  types and `match`, recursive types, modules, functions as values,
  generics, `Result`, C functions (`declare function`), actions for
  input and output. See [`docs/language.md`](docs/language.md).

### Performance

The ten programs of the Benchmarks Game against the fastest programs in C,
C++, Rust and Go, measured together in Docker (4 threads, Intel Xeon
E-2388G at fixed frequency): Isocron is the fastest on 7 of the 10
(binary-trees, fannkuch-redux, fasta, mandelbrot, pidigits, regex-redux,
spectral-norm), within 5 % of C on n-body, behind on k-nucleotide (1.36
times C++) and reverse-complement (1.58 times Rust). The results, and the
floor of each program (what its result requires at the cost of the
cheapest way the machine has to do it): [`results/benchmarks_game.md`](results/benchmarks_game.md),
[`results/floors.md`](results/floors.md).

### Known limits

* x86-64 only (Linux and Windows); WebAssembly for any WASI engine.
* Windows: programs use the base x86-64 runtime (the AVX2 and AVX-512
  versions of the runtime, which speed up the searches of texts and of
  regular expressions, are for Linux for now); no measurements on Windows
  yet; the GNU ABI (MinGW-w64), not MSVC's.
* The compilers are large (about 125 MB for Linux, 110 MB for Windows):
  LLVM, its linker and six runtimes are inside.
