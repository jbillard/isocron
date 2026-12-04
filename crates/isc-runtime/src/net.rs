//! The primitives of the network of the module `net` (SPEC section 18,
//! D339): connections and listeners of TCP, a datagram of UDP for the
//! resolver of names, each returning its value and the code of its error as
//! the other primitives of the system (`system.rs`): 0 none, 5 refused, 6
//! timed out, otherwise the error of the system negated (-22 an address that
//! is not numeric). A connection or a listener is the number of its socket,
//! closed exactly once by `sysClose` or `sysCloseListener` (the checker
//! proves it: linear values).
//! Under Linux, the system called directly (D287); under Windows, Winsock;
//! WASI has no sockets (the compiler refuses the programs that reach them,
//! D324), only `sysPlatform`.

use super::*;
#[cfg(not(target_os = "wasi"))]
use crate::system::IscArrayCode;

/// `[resource, code]`.
#[repr(C)]
pub struct HandleCode {
    pub h: i64,
    pub code: i64,
}

/// `[conn, peer, code]`.
#[repr(C)]
pub struct AcceptOut {
    pub h: i64,
    pub peer: IscStr,
    pub code: i64,
}

/// `sysThreads()`: the threads of the pool (D373), 1 under WASI.
///
/// # Safety
/// `out` the place of the result, the generated code's.
#[no_mangle]
#[deny(unsafe_op_in_unsafe_fn)]
pub unsafe extern "C" fn isc_sys_threads(out: *mut i64) {
    // SAFETY: the contract of this function
    unsafe { out.write(crate::isc_thread_count()) };
}

/// `sysPlatform()`: 0 Linux, 1 Windows, 2 WASI.
///
/// # Safety
/// `out` the place of the result, the generated code's.
#[no_mangle]
#[deny(unsafe_op_in_unsafe_fn)]
pub unsafe extern "C" fn isc_sys_platform(out: *mut i64) {
    let r = if cfg!(target_os = "wasi") {
        2
    } else if cfg!(windows) {
        1
    } else {
        0
    };
    // SAFETY: the contract of this function
    unsafe { out.write(r) };
}

/// The numeric address `a` and the port: the bytes of its `sockaddr_in` or
/// `sockaddr_in6`, and its family.
#[cfg(not(target_os = "wasi"))]
fn sockaddr(a: &[u8], port: i64, inet6: u16) -> Option<([u8; 28], usize, u16)> {
    let text = core::str::from_utf8(a).ok()?;
    let ip: core::net::IpAddr = text.parse().ok()?;
    let port = u16::try_from(port).ok()?;
    let mut b = [0u8; 28];
    match ip {
        core::net::IpAddr::V4(v) => {
            b[0..2].copy_from_slice(&2u16.to_ne_bytes());
            b[2..4].copy_from_slice(&port.to_be_bytes());
            b[4..8].copy_from_slice(&v.octets());
            Some((b, 16, 2))
        }
        core::net::IpAddr::V6(v) => {
            b[0..2].copy_from_slice(&inet6.to_ne_bytes());
            b[2..4].copy_from_slice(&port.to_be_bytes());
            b[8..24].copy_from_slice(&v.octets());
            Some((b, 28, inet6))
        }
    }
}

/// The address of a `sockaddr` as text: `a.b.c.d:port`, `[v6]:port`.
#[cfg(not(target_os = "wasi"))]
fn address_text(b: &[u8; 28], inet6: u16) -> alloc::string::String {
    let family = u16::from_ne_bytes([b[0], b[1]]);
    let port = u16::from_be_bytes([b[2], b[3]]);
    if family == inet6 {
        let mut o = [0u8; 16];
        o.copy_from_slice(&b[8..24]);
        alloc::format!("{}", core::net::SocketAddr::new(core::net::IpAddr::V6(core::net::Ipv6Addr::from(o)), port))
    } else {
        alloc::format!("{}", core::net::SocketAddr::new(core::net::IpAddr::V4(core::net::Ipv4Addr::new(b[4], b[5], b[6], b[7])), port))
    }
}

/// An array of bytes holding the first `n` bytes of `buf` (of `max`
/// allocated): `buf` itself when they fill most of it, else a copy.
///
/// # Safety
/// `buf` a block of the runtime of `max` bytes, its first `n` written,
/// given to this function (freed or kept by the array).
#[cfg(not(target_os = "wasi"))]
#[deny(unsafe_op_in_unsafe_fn)]
unsafe fn bytes_read(buf: *mut u8, n: usize, max: usize) -> IscArray {
    if n * 2 >= max {
        return IscArray { ptr: buf, len: n as i64 };
    }
    let q = isc_alloc(n.max(1) as i64);
    // SAFETY: `n` bytes written at `buf` (the contract), `q` a new block of
    // at least `n`
    unsafe { core::ptr::copy_nonoverlapping(buf, q, n) };
    // SAFETY: `buf` a block of the runtime given (the contract), copied
    unsafe { isc_free(buf) };
    IscArray { ptr: q, len: n as i64 }
}

/// A text and a code (`[string, i64]`).
#[repr(C)]
pub struct TextCode {
    pub text: IscStr,
    pub code: i64,
}

/// A handle, a text and a code (`[Server, string, i64]`).
#[repr(C)]
pub struct HandleTextCode {
    pub h: i64,
    pub text: IscStr,
    pub code: i64,
}

/// The result of `sysServerWait` (D342): the numbers of the connections
/// read, the bytes read from each (0: the end of its stream, or an error
/// that ends it), and those bytes one after the other.
#[repr(C)]
pub struct WaitOut {
    pub ids: IscArray,
    pub lens: IscArray,
    pub data: IscArray,
    pub code: i64,
}

/// An array of the program holding a copy of `xs`.
#[cfg(not(target_os = "wasi"))]
fn array_of<T: Copy>(xs: &[T]) -> IscArray {
    if xs.is_empty() {
        return IscArray { ptr: empty_bytes(), len: 0 };
    }
    let bytes = core::mem::size_of_val(xs);
    let p = isc_alloc(bytes as i64);
    // SAFETY: `p` a new block of `bytes` bytes, `xs` as many, apart
    unsafe { core::ptr::copy_nonoverlapping(xs.as_ptr() as *const u8, p, bytes) };
    IscArray { ptr: p, len: xs.len() as i64 }
}

/// The state of a server behind its handle (D342): its listener, its
/// connections by number (given in order, never twice: a number dropped
/// stays unknown, so a stale number never reaches another connection), and
/// what the system needs to wait on them. `F` is a socket of the system.
#[cfg(not(target_os = "wasi"))]
struct ServerState<F: Copy> {
    listener: F,
    next: i64,
    conns: alloc::vec::Vec<(i64, F)>,
    /// The set of `epoll` under Linux (unused under Windows).
    ep: F,
    /// The context of TLS of the server (0: none, D343), and the session of
    /// each connection with whether its handshake is done.
    tls: usize,
    sessions: alloc::vec::Vec<(i64, usize, bool)>,
    /// The vectors of a wait (the numbers, the lengths and the bytes read),
    /// kept from one wait to the next with their room (D376): a wait reads
    /// into the room it reserved for each connection, then copies.
    scratch: (alloc::vec::Vec<i64>, alloc::vec::Vec<i64>, alloc::vec::Vec<u8>),
    /// The connections whose last read may have left bytes or an end in
    /// their socket (as many bytes as asked, or an end told with them),
    /// read again at the next wait: edge-triggered, `epoll` does not tell
    /// them again (D758; under Linux only).
    more: alloc::vec::Vec<i64>,

    /// Whether its listener is one of `sysListenShared` that other servers
    /// share (D739): each connection it accepts given to the server that
    /// has the fewest.
    shared: bool,
    /// Its connections, and those given to it not yet adopted (D739): read
    /// by the servers that share its listener (none for a server whose
    /// listener is its own: nothing reads them, D774).
    load: Option<alloc::boxed::Box<core::sync::atomic::AtomicUsize>>,
    /// The tries of its waits before they sleep.
    wake: Wake,
}

/// The tries of the waits of a server before they sleep: the counter of
/// the processor when its last wait ended, the mean of its work between two
/// waits (counts of the processor), the waits left without a try and the
/// tries that found nothing in a row, whether the current wait was left
/// without one (D755), whether its loops are no more than
/// its processors (0: not yet known, 1: yes, 2: no) and its waits since it
/// was counted, whether its thread asked for a short slice of time
/// (`CROWDED_SLICE`), the counter of the processor when its last wait began
/// (D760).
#[derive(Default)]
struct Wake {
    seen: u64,
    last: u64,
    busy: u64,
    skip: u32,
    fails: u32,
    skipped: bool,
    allowed: u8,
    checks: u32,
    sliced: bool,
}

/// The room of the bytes of a wait kept for the next one, at most.
#[cfg(not(target_os = "wasi"))]
const SCRATCH_KEPT: usize = 1 << 20;

#[cfg(not(target_os = "wasi"))]
impl<F: Copy> ServerState<F> {
    /// The socket of the connection `id`.
    fn fd(&self, id: i64) -> Option<F> {
        self.conns.binary_search_by_key(&id, |c| c.0).ok().map(|i| self.conns[i].1)
    }

    /// A connection added: its number.
    fn add(&mut self, fd: F) -> i64 {
        if let Some(load) = &self.load {
            load.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
        self.adopt(fd)
    }

    /// A connection added that another server accepted and counted for this
    /// one (D739): its number.
    fn adopt(&mut self, fd: F) -> i64 {
        let id = self.next;
        self.next += 1;
        self.conns.push((id, fd));
        id
    }

    /// The vectors of a wait, empty, with the room of the waits before.
    fn take_scratch(&mut self) -> (alloc::vec::Vec<i64>, alloc::vec::Vec<i64>, alloc::vec::Vec<u8>) {
        let (mut a, mut b, mut c) = core::mem::take(&mut self.scratch);
        a.clear();
        b.clear();
        c.clear();
        (a, b, c)
    }

    /// The vectors of a wait kept for the next one (the bytes not, past
    /// SCRATCH_KEPT of room: a large body read once).
    fn keep_scratch(&mut self, v: (alloc::vec::Vec<i64>, alloc::vec::Vec<i64>, alloc::vec::Vec<u8>)) {
        let (a, b, c) = v;
        self.scratch = (a, b, if c.capacity() > SCRATCH_KEPT { alloc::vec::Vec::new() } else { c });
    }

    /// The connection `id` taken out: its socket.
    fn take(&mut self, id: i64) -> Option<F> {
        let i = self.conns.binary_search_by_key(&id, |c| c.0).ok()?;
        if let Some(load) = &self.load {
            load.fetch_sub(1, core::sync::atomic::Ordering::Relaxed);
        }
        Some(self.conns.remove(i).1)
    }
}

/// The state behind the handle `s` of a server (none for the handle of a
/// failure, -1).
///
/// # Safety
/// `s` is a handle that `sysServerOpen` made and `sysServerClose` has not
/// freed: the linear check of the program makes sure of it (D339).
#[cfg(not(target_os = "wasi"))]
unsafe fn server<'a, F: Copy>(s: i64) -> Option<&'a mut ServerState<F>> {
    if s <= 0 {
        None
    } else {
        // SAFETY: see above
        Some(unsafe { &mut *(s as *mut ServerState<F>) })
    }
}

/// The sessions of TLS of the connections, by socket: few, behind a lock
/// that spins (the actions run on one thread; the lock keeps it sound).
#[cfg(not(target_os = "wasi"))]
struct Sessions {
    lock: core::sync::atomic::AtomicBool,
    count: core::sync::atomic::AtomicUsize,
    list: core::cell::UnsafeCell<alloc::vec::Vec<(i64, isc_runtime_core::tls::Session)>>,
}

// SAFETY: `list` is read and written only while `lock` is held
#[cfg(not(target_os = "wasi"))]
unsafe impl Sync for Sessions {}

#[cfg(not(target_os = "wasi"))]
static SESSIONS: Sessions = Sessions { lock: core::sync::atomic::AtomicBool::new(false), count: core::sync::atomic::AtomicUsize::new(0), list: core::cell::UnsafeCell::new(alloc::vec::Vec::new()) };

#[cfg(not(target_os = "wasi"))]
fn with_sessions<T>(f: impl FnOnce(&mut alloc::vec::Vec<(i64, isc_runtime_core::tls::Session)>) -> T) -> T {
    while SESSIONS.lock.compare_exchange_weak(false, true, core::sync::atomic::Ordering::Acquire, core::sync::atomic::Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    // SAFETY: the lock is held
    let r = f(unsafe { &mut *SESSIONS.list.get() });
    // SAFETY: the lock is still held
    SESSIONS.count.store(unsafe { (*SESSIONS.list.get()).len() }, core::sync::atomic::Ordering::Release);
    SESSIONS.lock.store(false, core::sync::atomic::Ordering::Release);
    r
}

/// The session of TLS of the socket `fd`, if it has one.
#[cfg(not(target_os = "wasi"))]
fn session(fd: i64) -> Option<isc_runtime_core::tls::Session> {
    if SESSIONS.count.load(core::sync::atomic::Ordering::Acquire) == 0 {
        return None;
    }
    with_sessions(|v| v.iter().find(|x| x.0 == fd).map(|x| x.1))
}

#[cfg(not(target_os = "wasi"))]
fn take_session(fd: i64) -> Option<isc_runtime_core::tls::Session> {
    if SESSIONS.count.load(core::sync::atomic::Ordering::Acquire) == 0 {
        return None;
    }
    with_sessions(|v| v.iter().position(|x| x.0 == fd).map(|i| v.remove(i).1))
}


#[cfg(target_os = "linux")]
mod imp {
    // every unsafe operation in a block of its own, each justified (D566):
    // the pointers of the generated code read once at each entry, the
    // system's calls on sockets behind safe functions of slices
    #![deny(unsafe_op_in_unsafe_fn)]
    #![deny(clippy::undocumented_unsafe_blocks)]
    use super::*;
    use crate::linux::syscall6;

    const SYS_SOCKET: usize = 41;
    const SYS_CONNECT: usize = 42;
    const SYS_SENDTO: usize = 44;
    const SYS_RECVFROM: usize = 45;
    const SYS_BIND: usize = 49;
    const SYS_LISTEN: usize = 50;
    const SYS_GETSOCKNAME: usize = 51;
    const SYS_SETSOCKOPT: usize = 54;
    const SYS_ACCEPT4: usize = 288;
    const AF_INET6: u16 = 10;
    const SOCK_STREAM: usize = 1;
    const SOCK_DGRAM: usize = 2;
    const SOCK_CLOEXEC: usize = 0o2000000;
    const SOL_SOCKET: usize = 1;
    const SO_REUSEADDR: usize = 2;
    const SO_RCVTIMEO: usize = 20;
    const SO_SNDTIMEO: usize = 21;
    const MSG_NOSIGNAL: usize = 0x4000;
    const EINTR: isize = -4;

    /// The code of the result of a call on a socket: a timeout (`EAGAIN`
    /// past `SO_RCVTIMEO`) as one.
    fn net_code(r: isize) -> i64 {
        if r == -11 {
            6
        } else {
            crate::system::code_of_call(r)
        }
    }

    /// A socket of `kind` for the family `family`, or a negative code.
    fn socket(family: u16, kind: usize) -> isize {
        // SAFETY: integers only
        unsafe { syscall6(SYS_SOCKET, family as usize, kind | SOCK_CLOEXEC, 0, 0, 0, 0) }
    }

    /// `connect` of `fd` to the address `addr` (the bytes of a `sockaddr`).
    fn connect(fd: isize, addr: &[u8]) -> isize {
        // SAFETY: the address read by the kernel, its length given
        unsafe { syscall6(SYS_CONNECT, fd as usize, addr.as_ptr() as usize, addr.len(), 0, 0, 0) }
    }

    /// `bind` of `fd` to the address `addr`.
    fn bind(fd: isize, addr: &[u8]) -> isize {
        // SAFETY: as `connect`
        unsafe { syscall6(SYS_BIND, fd as usize, addr.as_ptr() as usize, addr.len(), 0, 0, 0) }
    }

    /// The option `opt` of the level `level` of `fd` set to `v`.
    fn set_option(fd: isize, level: usize, opt: usize, v: c_int) -> isize {
        // SAFETY: an integer of this frame, its 4 bytes read by the kernel
        unsafe { syscall6(SYS_SETSOCKOPT, fd as usize, level, opt, &v as *const c_int as usize, 4, 0) }
    }

    /// A call of the system of integers only (`listen`, `shutdown`, ...).
    fn call_ints(n: usize, a: usize, b: usize, c: usize) -> isize {
        // SAFETY: the calls given here read and write no memory of the
        // program (their arguments are numbers)
        unsafe { syscall6(n, a, b, c, 0, 0, 0) }
    }

    /// `send` of the bytes `b` on `fd` (never `SIGPIPE`).
    fn send(fd: i64, b: &[u8]) -> isize {
        // SAFETY: the bytes read by the kernel, their length given
        unsafe { syscall6(SYS_SENDTO, fd as usize, b.as_ptr() as usize, b.len(), MSG_NOSIGNAL, 0, 0) }
    }

    /// `read` of `fd` into `b`.
    fn recv(fd: i64, b: &mut [u8]) -> isize {
        // SAFETY: `b` writable for its length
        unsafe { linux::read(fd as c_int, b.as_mut_ptr() as *mut c_void, b.len()) }
    }

    /// The call `f` again while a signal interrupts it.
    fn again(mut f: impl FnMut() -> isize) -> isize {
        loop {
            let r = f();
            if r != EINTR {
                return r;
            }
        }
    }

    /// The socket `h` closed (none: -1).
    fn close_socket(h: i64) {
        if h >= 0 {
            linux::close(h as c_int);
        }
    }

    /// `sysConnect(address, port)`.
    ///
    /// # Safety
    /// `out` the place of the result, `p` and `n` a string, the generated
    /// code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_connect(out: *mut HandleCode, p: *const u8, n: i64, port: i64) {
        // SAFETY: the contract of this function
        let a = unsafe { bytes_of(p, n) };
        let r = connect_to(a, port);
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    fn connect_to(a: &[u8], port: i64) -> HandleCode {
        let Some((addr, len, family)) = sockaddr(a, port, AF_INET6) else {
            return HandleCode { h: -1, code: -22 };
        };
        let fd = socket(family, SOCK_STREAM);
        if fd < 0 {
            return HandleCode { h: -1, code: net_code(fd) };
        }
        let r = again(|| connect(fd, &addr[..len]));
        if r < 0 {
            linux::close(fd as c_int);
            return HandleCode { h: -1, code: net_code(r) };
        }
        HandleCode { h: fd as i64, code: 0 }
    }

    /// `sysListen(address, port)`: the address reusable at once.
    ///
    /// # Safety
    /// As `isc_sys_connect`.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_listen(out: *mut HandleCode, p: *const u8, n: i64, port: i64) {
        // SAFETY: the contract of this function
        let a = unsafe { bytes_of(p, n) };
        let r = listen_on(a, port, false);
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    /// `sysListenShared(address, port)` (D374, D739): a listener whose
    /// connections the other listeners of the program on this address with
    /// this option share: each a handle of one socket (its queue of
    /// connections); the server woken accepts them, each given to the server
    /// on the socket that has the fewest (`SharedListener`).
    ///
    /// # Safety
    /// As `isc_sys_connect`.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_listenshared(out: *mut HandleCode, p: *const u8, n: i64, port: i64) {
        // SAFETY: the contract of this function
        let a = unsafe { bytes_of(p, n) };
        let r = listen_on(a, port, true);
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    /// The connections a listener keeps before they are accepted (D739: 128
    /// before; wrk opening 1024 at once on the shared listener of 2 or 4
    /// loops saw 0 to 484 of them refused, `ListenOverflows`, each trying
    /// again a second later; none with 4096); the kernel bounds it by
    /// `net.core.somaxconn`.
    const BACKLOG: usize = 4096;

    /// The listeners of `sysListenShared` (D739): for each address, one
    /// socket, kept here, and the handles given to the program, each a
    /// duplicate of it (`F_DUPFD_CLOEXEC`: the same queue of connections),
    /// the socket closed with the last of them. The loops of `http.serve`
    /// took a listener each (`SO_REUSEPORT`, D374), the kernel giving each
    /// connection to one by a hash of its addresses: 12 connections on 2
    /// loops were 6 and 6, 7 and 5, 8 and 4, even 2 and 10 (the latency of
    /// 99 % of the requests 52, 57 to 60, 64 to 66 and 83 us, nginx's 45 to
    /// 63 as its workers had 6 and 6 or 7 and 5). Now the loops share one
    /// queue, the loop woken (`EPOLLEXCLUSIVE`) giving each connection it
    /// accepts to the loop that has the fewest (`give`): 6 and 6 each time.
    /// (Each loop accepting one connection at a time and the loop free first
    /// taking the next, as nginx, was tried: the kernel wakes the set that
    /// watched the listener first, 7 and 5 or 8 and 4 again, and 1024
    /// connections waited for a turn each, 30 to 77 ms for 1 % of the
    /// requests.)
    struct SharedListener {
        addr: [u8; 28],
        len: usize,
        socket: c_int,
        handles: alloc::vec::Vec<c_int>,
        servers: alloc::vec::Vec<SharedServer>,
    }

    /// A server on a handle of a shared listener: its set of `epoll`, its
    /// load (`ServerState::load`, in its own block, freed after the server
    /// leaves this list), the connections given to it not yet adopted, the
    /// processor its loop was last seen on (`leave_shared_cpu`;
    /// `usize::MAX`: not known).
    struct SharedServer {
        handle: c_int,
        ep: c_int,
        load: *const core::sync::atomic::AtomicUsize,
        given: alloc::vec::Vec<c_int>,
        cpu: usize,
    }

    /// The number in a set of `epoll` of a connection given to its server by
    /// another (D739): this bit and its socket.
    const GIVEN: u64 = 1 << 62;

    /// The connection `c` that the server of the handle `l` accepted, given
    /// to the server of its listener that has the fewest connections: true
    /// when it went to another (watched by its set, `GIVEN`), false when it
    /// stays (none has fewer, or the other's set refused it).
    fn give(l: c_int, c: c_int) -> bool {
        with_shared(|list| {
            let Some(e) = list.iter_mut().find(|e| e.handles.contains(&l)) else { return false };
            // SAFETY: each `load` is the block of a server in this list (it
            // leaves the list, under this lock, before its block is freed)
            let load = |s: &SharedServer| unsafe { (*s.load).load(core::sync::atomic::Ordering::Relaxed) };
            let Some(mine) = e.servers.iter().find(|s| s.handle == l).map(|s| load(s)) else { return false };
            let Some(at) = (0..e.servers.len()).filter(|&i| e.servers[i].handle != l).min_by_key(|&i| load(&e.servers[i])) else { return false };
            if load(&e.servers[at]) >= mine {
                return false;
            }
            let to = &mut e.servers[at];
            // (a connection of a server without TLS: `CONN_EVENTS`)
            let ev = EpollEvent { events: CONN_EVENTS, data: GIVEN | c as u64 };
            // SAFETY: as `watch`; the set of a server in this list, open
            if unsafe { syscall6(SYS_EPOLL_CTL, to.ep as usize, EPOLL_CTL_ADD, c as usize, &ev as *const EpollEvent as usize, 0, 0) } < 0 {
                return false;
            }
            // SAFETY: as above
            unsafe { (*to.load).fetch_add(1, core::sync::atomic::Ordering::Relaxed) };
            to.given.push(c);
            true
        })
    }

    /// The connection `c` given to the server `st` by another (`give`):
    /// its own, its number in its set of `epoll`.
    fn adopt(st: &mut ServerState<c_int>, c: c_int) -> i64 {
        let l = st.listener;
        with_shared(|list| {
            if let Some(s) = list.iter_mut().find(|e| e.handles.contains(&l)).and_then(|e| e.servers.iter_mut().find(|s| s.handle == l)) {
                s.given.retain(|&g| g != c);
            }
        });
        let id = st.adopt(c);
        let ev = EpollEvent { events: conn_events(st), data: id as u64 };
        // SAFETY: as `watch`
        unsafe { syscall6(SYS_EPOLL_CTL, st.ep as usize, EPOLL_CTL_MOD, c as usize, &ev as *const EpollEvent as usize, 0, 0) };
        id
    }

    /// The server `st` on the shared listener of its handle (`give`).
    fn join(st: &ServerState<c_int>) {
        let Some(load) = st.load.as_deref() else { return };
        let (l, ep, load) = (st.listener, st.ep, load as *const core::sync::atomic::AtomicUsize);
        with_shared(|list| {
            if let Some(e) = list.iter_mut().find(|e| e.handles.contains(&l)) {
                e.servers.push(SharedServer { handle: l, ep, load, given: alloc::vec::Vec::new(), cpu: usize::MAX });
            }
        });
    }

    struct SharedListeners {
        lock: core::sync::atomic::AtomicBool,
        list: core::cell::UnsafeCell<alloc::vec::Vec<SharedListener>>,
        /// How many listeners the list has, written before the lock is
        /// given back: a listener that is not shared is told without the
        /// lock while there is none (`no_shared`, D774).
        count: core::sync::atomic::AtomicUsize,
    }

    // SAFETY: `list` is read and written only while `lock` is held
    unsafe impl Sync for SharedListeners {}

    static SHARED: SharedListeners = SharedListeners { lock: core::sync::atomic::AtomicBool::new(false), list: core::cell::UnsafeCell::new(alloc::vec::Vec::new()), count: core::sync::atomic::AtomicUsize::new(0) };

    fn with_shared<T>(f: impl FnOnce(&mut alloc::vec::Vec<SharedListener>) -> T) -> T {
        while SHARED.lock.compare_exchange_weak(false, true, core::sync::atomic::Ordering::Acquire, core::sync::atomic::Ordering::Relaxed).is_err() {
            core::hint::spin_loop();
        }
        // SAFETY: the lock is held
        let list = unsafe { &mut *SHARED.list.get() };
        let r = f(list);
        SHARED.count.store(list.len(), core::sync::atomic::Ordering::Release);
        SHARED.lock.store(false, core::sync::atomic::Ordering::Release);
        r
    }

    /// Whether no listener is shared: none of the handles of the program
    /// is one of a shared listener then (a handle of one is in the list
    /// from its `listen_on` to its `close_listener`). A listener of its
    /// own opened, given to a server and closed took the lock twice (D774:
    /// `net server.open.close`, 178 instructions of the program more than
    /// with b035583, 34 of them here).
    fn no_shared() -> bool {
        SHARED.count.load(core::sync::atomic::Ordering::Acquire) == 0
    }

    const F_DUPFD_CLOEXEC: usize = 1030;

    fn listen_on(a: &[u8], port: i64, shared: bool) -> HandleCode {
        let Some((addr, len, family)) = sockaddr(a, port, AF_INET6) else {
            return HandleCode { h: -1, code: -22 };
        };
        if !shared {
            return match open_listener(&addr[..len], family) {
                Ok(fd) => HandleCode { h: fd as i64, code: 0 },
                Err(code) => HandleCode { h: -1, code },
            };
        }
        listen_shared(addr, len, family)
    }

    /// A handle of the listener shared on the address `addr` (its first
    /// `len` bytes), the listener opened with the first: out of
    /// `listen_on`, whose listener of its own is then as short as before
    /// D739 (D774).
    #[inline(never)]
    fn listen_shared(addr: [u8; 28], len: usize, family: u16) -> HandleCode {
        with_shared(|list| {
            let at = match list.iter().position(|e| e.len == len && e.addr[..len] == addr[..len]) {
                Some(i) => i,
                None => match open_listener(&addr[..len], family) {
                    Ok(fd) => {
                        list.push(SharedListener { addr, len, socket: fd, handles: alloc::vec::Vec::new(), servers: alloc::vec::Vec::new() });
                        list.len() - 1
                    }
                    Err(code) => return HandleCode { h: -1, code },
                },
            };
            let d = call_ints(SYS_FCNTL, list[at].socket as usize, F_DUPFD_CLOEXEC, 0);
            if d < 0 {
                if list[at].handles.is_empty() {
                    linux::close(list[at].socket);
                    list.swap_remove(at);
                }
                return HandleCode { h: -1, code: net_code(d) };
            }
            list[at].handles.push(d as c_int);
            HandleCode { h: d as i64, code: 0 }
        })
    }

    // ----- the table of descriptors of the process (D759)

    const SYS_PRLIMIT64: usize = 302;
    const RLIMIT_NOFILE: usize = 7;
    const SYS_EVENTFD2: usize = 290;
    const EFD_CLOEXEC: usize = 0o2000000;

    /// The descriptors the table of the process has room for once it
    /// listens (D759). The kernel starts a table at 64 and doubles it when a
    /// descriptor past its end is asked; in a process of several threads it
    /// waits each time for a grace period of RCU (`expand_fdtable`,
    /// `synchronize_rcu`), and every thread asking for a descriptor past
    /// the end waits with it: the 4 loops of a server given 64 connections
    /// at once stayed 54 ms in `accept4` (the descriptors 64 to 67), again
    /// at 128 and 256; the first request of each of 256 connections opened
    /// at once was answered 26 to 109 ms late (0.9.0 the same), 0.4 to 4.9
    /// ms with the table grown before the program started. (nginx: a
    /// process a worker, a table each, no wait.) A table of 4096: 33 KiB of
    /// the kernel.
    const FD_TABLE_FIRST: usize = 4096;

    /// The room of the table of descriptors as this runtime knows it (0:
    /// the process has no listener yet; `FD_TABLE_START`: the kernel's;
    /// `usize::MAX`: not to be grown). A compiled program that can listen
    /// grows its table itself at its start, on its first thread, before it
    /// has another (the code of its `main`, emit.rs, D774: the kernel then
    /// grows it without a wait), and writes the room here (`isc_fd_table`,
    /// as it reads `isc_heap_mode`): its first listener starts no thread
    /// for it (about 30 us of a processor, once: 200 exchanges through a
    /// server were 2 % longer by it, D772).
    #[export_name = "isc_fd_table"]
    pub static FD_TABLE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    const FD_TABLE_START: usize = 64;
    /// Whether a thread is growing the table (`grow_fd_room`).
    static FD_GROWING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    /// The last thread that grew it, joined before the next.
    static FD_GROWER: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

    /// The descriptors the process may have open (`RLIMIT_NOFILE`; 0 when
    /// not known).
    fn fd_limit() -> usize {
        let mut lim = [0u64; 2];
        // SAFETY: `prlimit64(0, RLIMIT_NOFILE, null, lim)` writes 16 bytes
        // at `lim`, of this frame
        if unsafe { syscall6(SYS_PRLIMIT64, 0, RLIMIT_NOFILE, 0, lim.as_mut_ptr() as usize, 0, 0) } < 0 {
            return 0;
        }
        lim[0].min(1 << 30) as usize
    }

    /// The table of descriptors grown to hold `n`: a descriptor made at
    /// `n - 1` and closed (the kernel grows the table for it, and never
    /// shrinks it), a duplicate of an `eventfd` made for it (the smallest
    /// object a descriptor names); false when it could not be.
    fn grow_fd_table(n: usize) -> bool {
        let e = call_ints(SYS_EVENTFD2, 0, EFD_CLOEXEC, 0);
        if e < 0 {
            return false;
        }
        let d = call_ints(SYS_FCNTL, e as usize, F_DUPFD_CLOEXEC, n - 1);
        if d >= 0 {
            linux::close(d as c_int);
        }
        linux::close(e as c_int);
        d >= 0
    }

    /// Room for the connections of a listener in the table of descriptors,
    /// asked with the first listener of the process (`FD_TABLE_FIRST`, at
    /// most the descriptors it may have), before any connection waits.
    fn first_fd_room() {
        use core::sync::atomic::Ordering::Relaxed;
        // (read first: every listener after the first, and the first of a
        // program that grew its table at its start, pays no locked
        // instruction, D774)
        if FD_TABLE.load(Relaxed) == 0 && FD_TABLE.compare_exchange(0, FD_TABLE_START, Relaxed, Relaxed).is_ok() {
            grow_fd_room();
        }
    }

    /// After the connection `c` was accepted: more room asked once half the
    /// table of descriptors is taken.
    fn keep_fd_room(c: isize) {
        reap_fd_grower();
        let table = FD_TABLE.load(core::sync::atomic::Ordering::Relaxed);
        if table != 0 && c as usize >= table / 2 {
            grow_fd_room();
        }
    }

    /// A thread started that grows the table of descriptors, to
    /// `FD_TABLE_FIRST` then to twice its room, unless one is at it. The
    /// wait of the kernel is that thread's alone (40 to 48 ms for the
    /// thread of a first `listen` otherwise): the others take descriptors
    /// in the room there is.
    #[cold]
    #[inline(never)]
    fn grow_fd_room() {
        use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        if FD_GROWING.swap(true, Acquire) {
            return;
        }
        let table = FD_TABLE.load(Relaxed);
        let n = if table < FD_TABLE_FIRST { FD_TABLE_FIRST } else { table.saturating_mul(2) }.min(fd_limit());
        let prev = FD_GROWER.swap(0, Relaxed);
        if prev != 0 {
            (crate::process::os().join)(prev);
        }
        // (nothing more to have, or no thread: never asked again)
        let h = if n > table { (crate::process::os().spawn)(64 << 10, fd_grower, n as *mut c_void) } else { 0 };
        if h == 0 {
            FD_TABLE.store(usize::MAX, Relaxed);
            FD_GROWING.store(false, Release);
            return;
        }
        FD_GROWER.store(h, Release);
    }

    /// How long a wait without an end sleeps at most while the thread that
    /// grew the table of descriptors is to be joined (ms).
    const REAP_MS: isize = 100;

    /// The thread that grew the table of descriptors joined once it has
    /// ended, its stack given back (a server at rest kept 16 KiB of it
    /// until its next growth: 344 to 356 KiB against 328 to 340 with 2
    /// threads): by the first wait of a server or connection accepted
    /// after it (`REAP_MS`).
    fn reap_fd_grower() {
        use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        // (not while it grows the table, nor while another thread joins it
        // or starts one)
        if FD_GROWER.load(Relaxed) == 0 || FD_GROWING.swap(true, Acquire) {
            return;
        }
        let h = FD_GROWER.swap(0, Relaxed);
        if h != 0 {
            (crate::process::os().join)(h);
        }
        FD_GROWING.store(false, Release);
    }

    /// The thread of `grow_fd_room`: the table grown to hold `n`.
    extern "C" fn fd_grower(n: *mut c_void) -> *mut c_void {
        use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
        let n = n as usize;
        FD_TABLE.store(if grow_fd_table(n) { n } else { usize::MAX }, Relaxed);
        // (its handle stored by the thread that made it, for the next
        // growth to join this thread)
        while FD_GROWER.load(Acquire) == 0 {
            core::hint::spin_loop();
        }
        FD_GROWING.store(false, Release);
        core::ptr::null_mut()
    }

    /// A socket listening on the address `addr` (the bytes of a
    /// `sockaddr`), reusable at once, or a code.
    #[inline(always)]
    fn open_listener(addr: &[u8], family: u16) -> Result<c_int, i64> {
        let fd = socket(family, SOCK_STREAM);
        if fd < 0 {
            return Err(net_code(fd));
        }
        set_option(fd, SOL_SOCKET, SO_REUSEADDR, 1);
        let mut r = bind(fd, addr);
        if r >= 0 {
            // (D767) the room for the descriptors asked before the socket
            // listens, not after: `http.serve` closes its first listener
            // at once (it only finds whether the port is free) and the
            // connections that came meanwhile are reset; the thread
            // started here kept it listening for as long as it takes to
            // start (a request sent as soon as the server answered the
            // port: reset 12 times of 300, none before D759)
            first_fd_room();
            r = call_ints(SYS_LISTEN, fd as usize, BACKLOG, 0);
        }
        if r < 0 {
            linux::close(fd as c_int);
            return Err(net_code(r));
        }
        Ok(fd as c_int)
    }

    /// Whether `l` is a handle of a listener of `sysListenShared`.
    fn is_shared(l: c_int) -> bool {
        !no_shared() && with_shared(|list| list.iter().any(|e| e.handles.contains(&l)))
    }

    /// The listener `l` closed (none: -1): a handle of a shared one given
    /// back, its socket closed with the last.
    fn close_listener(l: i64) {
        if l < 0 {
            return;
        }
        if !no_shared() {
            give_back_shared(l as c_int);
        }
        linux::close(l as c_int);
    }

    /// The handle `l` out of the list of the shared listeners, if it is
    /// one of theirs (`close_listener`, out of its line).
    #[cold]
    #[inline(never)]
    fn give_back_shared(l: c_int) {
        with_shared(|list| {
            if let Some(i) = list.iter().position(|e| e.handles.contains(&l)) {
                list[i].handles.retain(|&h| h != l);
                // (its server out of the list, the connections given to it
                // and not adopted closed)
                if let Some(j) = list[i].servers.iter().position(|s| s.handle == l) {
                    for &g in &list[i].servers[j].given {
                        linux::close(g);
                    }
                    list[i].servers.swap_remove(j);
                }
                if list[i].handles.is_empty() {
                    linux::close(list[i].socket);
                    list.swap_remove(i);
                }
            }
        });
    }

    /// `accept` on the listener `l`: the connection (or a negative code) and
    /// the bytes of the address of its peer.
    fn accept(l: i64) -> (isize, [u8; 28]) {
        let mut addr = [0u8; 28];
        let mut len: u32 = 28;
        // SAFETY: the kernel writes at most `len` bytes (28) at `addr`, and
        // their length at `len`, both of this frame
        let r = again(|| unsafe { syscall6(SYS_ACCEPT4, l as usize, addr.as_mut_ptr() as usize, &mut len as *mut u32 as usize, SOCK_CLOEXEC, 0, 0) });
        if r >= 0 {
            keep_fd_room(r);
        }
        (r, addr)
    }

    /// `sysAccept(listener)`: the connection and the address of its peer.
    ///
    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_accept(out: *mut AcceptOut, l: i64) {
        let (r, addr) = accept(l);
        let v = if r < 0 {
            AcceptOut { h: -1, peer: new_str(b""), code: net_code(r) }
        } else {
            let peer = address_text(&addr, AF_INET6);
            AcceptOut { h: r as i64, peer: new_str(peer.as_bytes()), code: 0 }
        };
        // SAFETY: the contract of this function
        unsafe { out.write(v) };
    }

    // ----- TLS of the connections (D343) --------------------------------

    use isc_runtime_core::tls;

    /// `dlopen` and `dlsym` of glibc (a static program has none: it never
    /// reaches TLS, `iscc` links the programs that do with glibc).
    fn dl() -> Option<(tls::DlOpen, tls::DlSym)> {
        crate::process::os().dl
    }

    /// `SIGPIPE` ignored: OpenSSL writes to its sockets without
    /// `MSG_NOSIGNAL`, a peer gone is then an error, not the end of the
    /// program (the runtime's own writes never raised it).
    fn ignore_sigpipe() {
        // struct sigaction of the kernel: handler SIG_IGN, flags, restorer, mask
        let act: [u64; 4] = [1, 0, 0, 0];
        // SAFETY: `rt_sigaction` reading the action of this frame (8 bytes
        // of mask); no old action written; SIG_IGN installs no code
        unsafe { syscall6(13, 13, act.as_ptr() as usize, 0, 8, 0, 0) };
    }

    fn text_of(t: &str) -> IscStr {
        new_str(t.as_bytes())
    }

    /// `sysTlsStart(conn, host, ca)`: the client of TLS on `conn`, its
    /// reads and writes encrypted from now on.
    ///
    /// # Safety
    /// `out` the place of the result, `hp` and `hn`, `cp` and `cn` two
    /// strings, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_tlsstart(out: *mut TextCode, c: i64, hp: *const u8, hn: i64, cp: *const u8, cn: i64) {
        // SAFETY: the contract of this function
        let (host, ca) = unsafe { (bytes_of(hp, hn), bytes_of(cp, cn)) };
        let r = tls_start(c, host, ca);
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    fn tls_start(c: i64, host: &[u8], ca: &[u8]) -> TextCode {
        let Some(d) = dl() else {
            return TextCode { text: text_of("TLS needs the C library of the system (the program is static)"), code: tls::NO_LIBRARY };
        };
        ignore_sigpipe();
        match tls::connect(d, c, host, ca) {
            Ok(sess) => {
                with_sessions(|v| v.push((c, sess)));
                TextCode { text: text_of(""), code: 0 }
            }
            Err((code, t)) => TextCode { text: text_of(&t), code },
        }
    }

    /// The code of a step of TLS that did not end well.
    fn tls_code(st: tls::Step) -> i64 {
        match st {
            tls::Step::WantRead | tls::Step::WantWrite => 6,
            _ => tls::TLS_FAULT,
        }
    }

    /// `sysRecv(conn, max)`: the bytes of one read, none at the end.
    ///
    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_recv(out: *mut IscArrayCode, c: i64, max: i64) {
        let max = max.clamp(1, 1 << 24) as usize;
        let buf = isc_alloc(max as i64);
        // SAFETY: `buf` a new block of `max` bytes, alive and apart; its
        // bytes not yet written, written by the read before any is read
        // (the reference to bytes not yet written: the question of
        // `uninit_vec`, D564, TODO)
        let b = unsafe { core::slice::from_raw_parts_mut(buf, max) };
        let read = match (session(c), dl()) {
            (Some(sess), Some(d)) => match tls::read(d, sess, b) {
                tls::Step::Done(n) => Ok(n),
                tls::Step::End => Ok(0),
                st => Err(tls_code(st)),
            },
            _ => {
                let r = again(|| recv(c, b));
                if r < 0 {
                    Err(net_code(r))
                } else {
                    Ok(r as usize)
                }
            }
        };
        let v = match read {
            // SAFETY: `buf` the block of `max` bytes made above, its first
            // `n` written by the read, given to the array
            Ok(n) => IscArrayCode { a: unsafe { bytes_read(buf, n, max) }, code: 0 },
            Err(code) => {
                // SAFETY: `buf` the block made above, not given to anything
                unsafe { isc_free(buf) };
                IscArrayCode { a: IscArray { ptr: empty_bytes(), len: 0 }, code }
            }
        };
        // SAFETY: the contract of this function
        unsafe { out.write(v) };
    }

    /// `sysSend(conn, bytes)`: every byte, or an error (never `SIGPIPE`).
    ///
    /// # Safety
    /// `out` the place of the result, `p` and `n` an array of bytes, the
    /// generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_send(out: *mut i64, c: i64, p: *const u8, n: i64) {
        // SAFETY: the contract of this function
        let all = unsafe { bytes_of(p, n) };
        let r = send_all(c, all);
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    fn send_all(c: i64, all: &[u8]) -> i64 {
        let mut at = 0usize;
        if let (Some(sess), Some(d)) = (session(c), dl()) {
            while at < all.len() {
                match tls::write(d, sess, &all[at..]) {
                    tls::Step::Done(k) => at += k,
                    st => return tls_code(st),
                }
            }
            return 0;
        }
        while at < all.len() {
            let r = again(|| send(c, &all[at..]));
            if r < 0 {
                return net_code(r);
            }
            at += r as usize;
        }
        0
    }

    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_close(out: *mut i64, c: i64) {
        if let (Some(sess), Some(d)) = (take_session(c), dl()) {
            tls::close(d, sess);
        }
        close_socket(c);
        // SAFETY: the contract of this function
        unsafe { out.write(0) };
    }

    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_closelistener(out: *mut i64, l: i64) {
        close_listener(l);
        // SAFETY: the contract of this function
        unsafe { out.write(0) };
    }

    /// `sysShutdown(conn)`: `shutdown(fd, SHUT_WR)` (after the end of the
    /// stream of TLS, `close_notify`, on a connection of TLS).
    ///
    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_shutdown(out: *mut i64, c: i64) {
        if let (Some(sess), Some(d)) = (session(c), dl()) {
            tls::notify_close(d, sess);
        }
        let r = net_code(call_ints(48, c as usize, 1, 0).min(0));
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    // ----- servers (D342): `epoll`; the connections of a server without TLS
    // edge-triggered (D758), its listener and those of TLS level-triggered

    const SYS_POLL: usize = 7;
    const SYS_FCNTL: usize = 72;
    const SYS_EPOLL_WAIT: usize = 232;
    const SYS_SCHED_SETATTR: usize = 314;
    const SYS_SCHED_GETATTR: usize = 315;
    const SYS_EPOLL_CTL: usize = 233;
    const SYS_EPOLL_CREATE1: usize = 291;
    const SOCK_NONBLOCK: usize = 0o4000;
    const F_GETFL: usize = 3;
    const F_SETFL: usize = 4;
    const EPOLL_CTL_ADD: usize = 1;
    const EPOLL_CTL_MOD: usize = 3;
    const EPOLLIN: u32 = 1;
    const EPOLLERR: u32 = 8;
    const EPOLLHUP: u32 = 0x10;
    const EPOLLRDHUP: u32 = 0x2000;
    const EPOLLEXCLUSIVE: u32 = 1 << 28;
    const EPOLLET: u32 = 1 << 31;
    /// The events of a connection of a server without TLS: told once each
    /// time bytes come (edge-triggered), its end with them (D758). Told as
    /// long as it has bytes (level-triggered), a connection was put back in
    /// the queue of the set as soon as a wait gave it, before it was read:
    /// its next request, come before the next wait, kept that place, ahead
    /// of the requests of other connections that came before it. A loop
    /// answered its connections out of the order of their requests: on 2
    /// cores at 16 connections the latency of 99 % 79 to 87 us against
    /// nginx's 70 to 78 (edge-triggered), 17 to 53 us for 90 % of the
    /// requests against 32 to 50. The server of `ceiling.c` the same: 60 to
    /// 80 us level-triggered, 45 to 55 edge-triggered; reading all the
    /// connections of a wait then sending, 16 events a wait (as `http`):
    /// 64 to 66, 49 to 57.
    const CONN_EVENTS: u32 = EPOLLIN | EPOLLRDHUP | EPOLLET;
    const POLLOUT: i16 = 4;
    const IPPROTO_TCP: usize = 6;
    const TCP_NODELAY: usize = 1;
    const EAGAIN: isize = -11;
    /// The number of the listener in the set (no connection has it).
    const LISTENER: u64 = u64::MAX;
    /// How long a response waits for a peer that does not read.
    const SEND_WAIT_MS: isize = 30_000;

    /// `struct epoll_event` of x86-64 (packed).
    #[repr(C, packed)]
    #[derive(Clone, Copy)]
    struct EpollEvent {
        events: u32,
        data: u64,
    }

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    /// `fd` watched by the set `ep` for `events`, with the number `data`.
    fn watch(ep: c_int, fd: c_int, data: u64, events: u32) -> isize {
        let ev = EpollEvent { events, data };
        // SAFETY: the kernel reads the event of 12 bytes of this frame
        unsafe { syscall6(SYS_EPOLL_CTL, ep as usize, EPOLL_CTL_ADD, fd as usize, &ev as *const EpollEvent as usize, 0, 0) }
    }

    /// The listener `fd` watched by the set `ep`; when it is shared (D739),
    /// the set woken alone among those that watch it (`EPOLLEXCLUSIVE`, Linux
    /// 4.5; before it, as any other).
    fn watch_listener(ep: c_int, fd: c_int, shared: bool) -> isize {
        if shared {
            let ev = EpollEvent { events: EPOLLIN | EPOLLEXCLUSIVE, data: LISTENER };
            // SAFETY: as `watch`
            let r = unsafe { syscall6(SYS_EPOLL_CTL, ep as usize, EPOLL_CTL_ADD, fd as usize, &ev as *const EpollEvent as usize, 0, 0) };
            if r != -22 {
                return r;
            }
        }
        watch(ep, fd, LISTENER, EPOLLIN)
    }

    /// The events a connection of `st` is watched for: `CONN_EVENTS`, or
    /// level-triggered for a server of TLS (its session may hold bytes
    /// read from the socket, `read_pending`).
    fn conn_events(st: &ServerState<c_int>) -> u32 {
        if st.tls == 0 { CONN_EVENTS } else { EPOLLIN }
    }

    /// `poll` of `fd` for `events`, SEND_WAIT_MS at most: 0 at the end of
    /// the delay.
    fn wait_for(fd: c_int, events: i16) -> isize {
        let mut pfd = PollFd { fd, events, revents: 0 };
        // SAFETY: one `struct pollfd` of this frame, written by the kernel
        again(|| unsafe { syscall6(SYS_POLL, &mut pfd as *mut PollFd as usize, 1, SEND_WAIT_MS as usize, 0, 0, 0) })
    }

    /// The state behind the handle `s` of a server, for a primitive called
    /// with it.
    ///
    /// # Safety
    /// As `server`: `s` a handle of the program that `sysServerOpen` made and
    /// `sysServerClose` has not freed (the linear check, D339).
    unsafe fn state<'a>(s: i64) -> Option<&'a mut ServerState<c_int>> {
        // SAFETY: the contract of this function
        unsafe { server::<c_int>(s) }
    }

    /// A server taking the listener `l` (closed with it, or now when this
    /// fails).
    fn server_open(l: i64) -> HandleCode {
        let ep = call_ints(SYS_EPOLL_CREATE1, SOCK_CLOEXEC, 0, 0);
        let flags = if ep >= 0 { call_ints(SYS_FCNTL, l as usize, F_GETFL, 0) } else { ep };
        let mut r = if flags >= 0 { call_ints(SYS_FCNTL, l as usize, F_SETFL, flags as usize | SOCK_NONBLOCK) } else { flags };
        let shared = is_shared(l as c_int);
        if r >= 0 {
            r = watch_listener(ep as c_int, l as c_int, shared);
        }
        if r < 0 {
            if ep >= 0 {
                linux::close(ep as c_int);
            }
            close_listener(l);
            return HandleCode { h: -1, code: net_code(r) };
        }
        let st = alloc::boxed::Box::new(ServerState { listener: l as c_int, next: 1, conns: alloc::vec::Vec::new(), ep: ep as c_int, tls: 0, sessions: alloc::vec::Vec::new(), scratch: Default::default(), more: alloc::vec::Vec::new(), shared, load: shared.then(|| alloc::boxed::Box::new(core::sync::atomic::AtomicUsize::new(0))), wake: Wake::default() });
        if shared {
            join(&st);
        }
        HandleCode { h: alloc::boxed::Box::into_raw(st) as i64, code: 0 }
    }

    /// `sysServerOpen(listener)`: the listener taken by a new server (closed
    /// with it, or now when this fails).
    ///
    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_serveropen(out: *mut HandleCode, l: i64) {
        let r = server_open(l);
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    /// `sysServerOpenTls(listener, cert, key)`: a server whose connections
    /// speak TLS with the certificate and the key of the PEM texts (D343).
    ///
    /// # Safety
    /// `out` the place of the result, `cp` and `cn`, `kp` and `kn` two
    /// strings, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_serveropentls(out: *mut HandleTextCode, l: i64, cp: *const u8, cn: i64, kp: *const u8, kn: i64) {
        // SAFETY: the contract of this function
        let (cert, key) = unsafe { (bytes_of(cp, cn), bytes_of(kp, kn)) };
        let r = server_open_tls(l, cert, key);
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    fn server_open_tls(l: i64, cert: &[u8], key: &[u8]) -> HandleTextCode {
        let Some(d) = dl() else {
            close_listener(l);
            return HandleTextCode { h: -1, text: text_of("TLS needs the C library of the system (the program is static)"), code: tls::NO_LIBRARY };
        };
        ignore_sigpipe();
        let ctx = match tls::server_ctx(d, cert, key) {
            Ok(c) => c,
            Err((code, t)) => {
                close_listener(l);
                return HandleTextCode { h: -1, text: text_of(&t), code };
            }
        };
        let plain = server_open(l);
        if plain.code != 0 {
            tls::free_server_ctx(d, ctx);
            return HandleTextCode { h: -1, text: text_of("the server"), code: plain.code };
        }
        // SAFETY: the state `server_open` just made, not yet given to the
        // program
        if let Some(st) = unsafe { state(plain.h) } {
            st.tls = ctx.0;
        }
        HandleTextCode { h: plain.h, text: text_of(""), code: 0 }
    }

    /// The session of TLS of the connection `id` of a server, and whether
    /// its handshake is done.
    fn server_session(st: &ServerState<c_int>, id: i64) -> Option<(tls::Session, bool)> {
        st.sessions.iter().find(|x| x.0 == id).map(|x| (tls::Session(x.1), x.2))
    }

    /// `sysServerWait(server, max, ms)`: the connections waiting accepted,
    /// then at most `max` bytes read from each connection that has some
    /// (or has ended), waiting at most `ms` milliseconds (-1: no limit).
    ///
    /// # Safety
    /// `out` the place of the result, the generated code's; `s` as `state`.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_serverwait(out: *mut WaitOut, s: i64, max: i64, ms: i64) {
        let empty = || IscArray { ptr: empty_bytes(), len: 0 };
        // SAFETY: the contract of this function
        let r = match unsafe { state(s) } {
            None => WaitOut { ids: empty(), lens: empty(), data: empty(), code: -9 },
            Some(st) => server_wait(st, max, ms),
        };
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    /// The events of one wait of a server at most: the connections a turn of
    /// `http.serve` reads and answers at once (D741: 64 before; a turn of 64
    /// requests kept about 2 KB of small blocks for each until its end, which
    /// the allocator then kept: on 4 loops at 1024 connections the arena and
    /// the chunk of the runtime held 550 and 356 KiB more than at 16; with
    /// 16, the server 1272 KiB against 1972 to 1992, as many requests a
    /// second on 4 cores, 2 to 6 % more on 2).
    const WAIT_EVENTS: usize = 16;

    /// The slice of time a loop asks for while the loops of its listener
    /// outnumber the processors (`sched_setattr`, the slice of SCHED_OTHER
    /// since Linux 6.12; ignored before), in nanoseconds: they take the
    /// processors from each other every 100 us, not at the ticks of the
    /// system (D743: 4 loops on 2 processors, 16 connections, the latency of
    /// 99 % 5.7 ms against 7.7 with the slice of the system, 5.75 for 0.9.0,
    /// whose loops were given connections by a hash that could leave one
    /// without any; 300 us 5.8 ms).
    const CROWDED_SLICE: u64 = 100_000;

    /// The thread of `st` asks for `CROWDED_SLICE` (once): its policy, its
    /// priority and its nice read first and kept.
    fn ask_short_slice(st: &mut ServerState<c_int>) {
        st.wake.sliced = true;
        // struct sched_attr, version 0 (48 bytes): size, policy, flags,
        // nice, priority, runtime (the slice), deadline, period
        let mut attr = [0u64; 6];
        // SAFETY: `sched_getattr(0, attr, 48, 0)` writes 48 bytes at `attr`
        if unsafe { syscall6(SYS_SCHED_GETATTR, 0, attr.as_mut_ptr() as usize, 48, 0, 0, 0) } < 0 {
            return;
        }
        // (SCHED_OTHER only: a policy of real time keeps its own)
        if attr[0] >> 32 != 0 {
            return;
        }
        attr[0] = 48;
        attr[3] = CROWDED_SLICE;
        // SAFETY: `sched_setattr(0, attr, 0)` reads 48 bytes at `attr`
        unsafe { syscall6(SYS_SCHED_SETATTR, 0, attr.as_ptr() as usize, 0, 0, 0, 0) };
    }

    fn server_wait(st: &mut ServerState<c_int>, max: i64, ms: i64) -> WaitOut {
        // (a server whose listener is its own is one loop, never more than
        // the processors: not counted, D774)
        if st.shared && !st.wake.sliced && !spin_allowed(st) {
            ask_short_slice(st);
        }
        reap_fd_grower();
        // a turn of `STALL` or more (its work, a sleep, or a time without
        // its processor): the loop looks whether another shares it
        // (the counter of the processor read only where it is used, D774:
        // here by the loops of a shared listener, below by a loop that may
        // try its wait before it sleeps; a server of a few connections read
        // it 4 times a wait, about 25 cycles each)
        if st.shared {
            let now = counter();
            if st.wake.seen != 0 && now.wrapping_sub(st.wake.seen) > STALL {
                leave_shared_cpu(st);
            }
            st.wake.seen = now;
        }
        let empty = || IscArray { ptr: empty_bytes(), len: 0 };
        let max = max.clamp(1, 1 << 24) as usize;
        let mut evs = [EpollEvent { events: 0, data: 0 }; WAIT_EVENTS];
        let (mut ids, mut lens, mut data) = st.take_scratch();
        // again while only connections were accepted (their bytes come with
        // the next wait), within the delay: as the interpreter, which gives
        // the first bytes or ends, or nothing at the end of the delay
        let deadline = (ms >= 0).then(|| crate::isc_clock_ns().saturating_add(ms as u64 * 1_000_000));
        if st.tls != 0 {
            read_pending(st, max, &mut ids, &mut lens, &mut data);
            if !ids.is_empty() {
                let r = WaitOut { ids: array_of(&ids), lens: array_of(&lens), data: array_of(&data), code: 0 };
                st.keep_scratch((ids, lens, data));
                return r;
            }
        }
        // the connections whose last read may have left bytes (`more`), read
        // again without sleeping, after the events there are now
        if !st.more.is_empty() {
            let mut more = core::mem::take(&mut st.more);
            // SAFETY: the kernel writes at most WAIT_EVENTS events at `evs`, of
            // this frame
            let n = again(|| unsafe { syscall6(SYS_EPOLL_WAIT, st.ep as usize, evs.as_mut_ptr() as usize, WAIT_EVENTS, 0, 0, 0) });
            if n > 0 {
                read_ready(st, &evs[..n as usize], max, &mut ids, &mut lens, &mut data);
            }
            for &id in &more {
                // (each once a wait: one that its events gave is read; read
                // again until it has nothing or ends, its end maybe told)
                if !ids.contains(&id) {
                    if let Some(fd) = st.fd(id) {
                        read_conn(st, id, fd, max, true, &mut ids, &mut lens, &mut data);
                    }
                }
            }
            // (the room of the list kept)
            if st.more.is_empty() {
                more.clear();
                st.more = more;
            }
            if !ids.is_empty() {
                let r = WaitOut { ids: array_of(&ids), lens: array_of(&lens), data: array_of(&data), code: 0 };
                st.keep_scratch((ids, lens, data));
                return r;
            }
        }
        let mut first = true;
        loop {
            let left = match deadline {
                // (the first wait has the whole delay: the clock, just
                // read for the end of the delay, is not read again, D774)
                Some(_) if first => ms.min(i32::MAX as i64) as isize,
                Some(d) => (d.saturating_sub(crate::isc_clock_ns()).div_ceil(1_000_000)).min(i32::MAX as u64) as isize,
                None => -1,
            };
            let mut n = 0;
            st.wake.skipped = false;
            if first && left != 0 {
                n = try_before_sleep(st, &mut evs);
            }
            first = false;
            // (a wait without an end comes back after `REAP_MS` while the
            // thread that grew the table of descriptors is to be joined)
            let reap = left < 0 && FD_GROWER.load(core::sync::atomic::Ordering::Relaxed) != 0;
            if n == 0 {
                // (read for a wait left without a try alone)
                let before = if st.wake.skipped { counter() } else { 0 };
                let sleep = if reap { REAP_MS } else { left };
                // SAFETY: the kernel writes at most WAIT_EVENTS events at `evs`, of this
                // frame
                n = again(|| unsafe { syscall6(SYS_EPOLL_WAIT, st.ep as usize, evs.as_mut_ptr() as usize, WAIT_EVENTS, sleep as usize, 0, 0) });
                // a wait left without a try whose events came within the
                // time of a try: a try would have found them, the tries
                // taken again (a loop that its clients keep busy, whose
                // tries failed now and then)
                if st.wake.skipped && n > 0 && counter().wrapping_sub(before) < st.wake.busy.saturating_mul(2).min(TRY_MAX) {
                    st.wake.fails = 0;
                    st.wake.skip = 0;
                }
            }
            // (the end of the wait, for the work until the next: of a loop
            // that may try alone; 0: not known)
            st.wake.last = if st.conns.len() >= WAIT_EVENTS { counter() } else { 0 };
            if n < 0 {
                st.keep_scratch((ids, lens, data));
                return WaitOut { ids: empty(), lens: empty(), data: empty(), code: net_code(n) };
            }
            if reap && n == 0 {
                reap_fd_grower();
                continue;
            }
            read_ready(st, &evs[..n as usize], max, &mut ids, &mut lens, &mut data);
            if !ids.is_empty() || n == 0 || left == 0 {
                break;
            }
        }
        let r = WaitOut { ids: array_of(&ids), lens: array_of(&lens), data: array_of(&data), code: 0 };
        st.keep_scratch((ids, lens, data));
        r
    }

    /// The counter of the processor (`rdtsc`), 0 where there is none.
    fn counter() -> u64 {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: `rdtsc` reads a counter, nothing else
        unsafe {
            return core::arch::x86_64::_rdtsc();
        }
        #[cfg(not(target_arch = "x86_64"))]
        0
    }

    /// The tries of a wait before it sleeps last at most twice the mean work
    /// of the server between two waits (D755), and at most this many counts
    /// of the processor (about 60 us); a server with fewer connections than a wait
    /// gives (`WAIT_EVENTS`) sleeps at once (D743: with few connections the
    /// next request comes after the round trip of its client, longer than
    /// a turn: on 4 cores at 16 connections, 4 a loop, the tries cost 2 %
    /// more cycles a request than 0.9.0, none without them; half the work,
    /// at 256 connections 5 rounds of 8 with 1 to 2.7 ms for 1 % of the
    /// requests).
    const TRY_MAX: u64 = 200_000;

    /// Whether the loops of the listener of `st` are no more than the
    /// processors the program may run on (a try that keeps a processor would
    /// take it from another loop otherwise).
    fn spin_allowed(st: &mut ServerState<c_int>) -> bool {
        // (counted again at each of the first 64 waits, while the loops join
        // their listener, then at every 4096th)
        st.wake.checks = st.wake.checks.wrapping_add(1);
        if st.wake.allowed == 0 || st.wake.checks < 64 || st.wake.checks % 4096 == 0 {
            let l = st.listener;
            let loops = if st.shared { with_shared(|list| list.iter().find(|e| e.handles.contains(&l)).map_or(1, |e| e.servers.len())) } else { 1 };
            // (one loop is never more than the processors: they are not
            // asked to the system, D772: each of the first 64 waits of a
            // server of one loop called `sched_getaffinity`, 63 calls in
            // its first exchanges, 200 of them 3 % longer)
            st.wake.allowed = if loops <= 1 || loops <= crate::cpu_count() { 1 } else { 2 };
            // (its processor told to the other loops, and left if shared)
            if st.shared {
                leave_shared_cpu(st);
            }
        }
        st.wake.allowed == 1
    }

    const SYS_SCHED_SETAFFINITY: usize = 203;
    const SYS_GETCPU: usize = 309;

    /// The turn of a loop (from the start of a wait to the start of the
    /// next, in counts of the processor: about 1 ms) from which it looks
    /// whether another loop of its listener is on its processor (D760).
    const STALL: u64 = 3_000_000;

    /// The processor of the calling thread (`usize::MAX`: not known).
    fn current_cpu() -> usize {
        let mut cpu: u32 = 0;
        // SAFETY: `getcpu(cpu, null, null)` writes 4 bytes at `cpu`, of this
        // frame
        if unsafe { syscall6(SYS_GETCPU, &mut cpu as *mut u32 as usize, 0, 0, 0, 0, 0) } < 0 {
            return usize::MAX;
        }
        cpu as usize
    }

    /// The processor of the loop of `st` told to the loops of its listener
    /// and, when another of them was last seen on it, the loop moved to a
    /// processor its thread may run on where none was (D760): bound to it,
    /// then given back the processors it had. The loops of a listener, no
    /// more than its processors, each keep one busy; the scheduler now and
    /// then puts one on the processor of another and leaves them there for
    /// 0.05 to 0.9 s, each waiting a tick of 4 ms for the other: a loop
    /// kept from its processor by a thread of the kernel (`ksoftirqd`,
    /// `kworker`) is taken by the balance made for an idle processor it may
    /// not run on (the other thread of a core), and put on the thread of
    /// that core it may run on, whatever runs there (`LBF_DST_PINNED`).
    fn leave_shared_cpu(st: &ServerState<c_int>) {
        let cpu = current_cpu();
        if cpu == usize::MAX {
            return;
        }
        let l = st.listener;
        // told, and whether another loop of the listener was last seen there
        let shared = with_shared(|list| {
            let e = list.iter_mut().find(|e| e.handles.contains(&l))?;
            let me = e.servers.iter().position(|s| s.handle == l)?;
            e.servers[me].cpu = cpu;
            Some(e.servers.iter().enumerate().any(|(i, s)| i != me && s.cpu == cpu))
        });
        if shared != Some(true) {
            return;
        }
        // (the processors of the thread read outside the lock; loops that
        // outnumber them find none without a loop and stay)
        let mut mask = [0u8; 128];
        // SAFETY: the kernel writes at most `mask.len()` bytes at `mask`
        let n = unsafe { crate::linux::sched_getaffinity(0, mask.len(), mask.as_mut_ptr()) };
        if n <= 0 {
            return;
        }
        let n = n as usize;
        let to = with_shared(|list| {
            let e = list.iter_mut().find(|e| e.handles.contains(&l))?;
            let me = e.servers.iter().position(|s| s.handle == l)?;
            // (the other may have left meanwhile)
            if !e.servers.iter().enumerate().any(|(i, s)| i != me && s.cpu == cpu) {
                return None;
            }
            let free = (0..n * 8).find(|&c| mask[c / 8] >> (c % 8) & 1 == 1 && !e.servers.iter().any(|s| s.cpu == c))?;
            // (taken here, under the lock: the other loop of the processor
            // left sees this one gone)
            e.servers[me].cpu = free;
            Some((free, n))
        });
        let Some((free, n)) = to else { return };
        let mut one = [0u8; 128];
        one[free / 8] = 1 << (free % 8);
        // SAFETY: `sched_setaffinity(0, n, mask)` reads `n` bytes (128 at
        // most) at each mask, of this frame
        unsafe {
            if syscall6(SYS_SCHED_SETAFFINITY, 0, n, one.as_ptr() as usize, 0, 0, 0) >= 0 {
                syscall6(SYS_SCHED_SETAFFINITY, 0, n, mask.as_ptr() as usize, 0, 0, 0);
            }
        }
    }

    /// The events a server finds by waits that do not sleep before it
    /// sleeps (D743): tried for at most twice its mean work between two
    /// waits (`TRY_MAX` at most), their count (0: none found, it sleeps); a
    /// try that found nothing leaves the next 1, 3, 7... 1023 waits without
    /// one, until a wait left without one finds its events within the time
    /// of a try (`server_wait`). A loop that its work keeps busy finds its
    /// next requests there instead of sleeping and being woken for each (on
    /// 4 cores at 1024 connections 200 thousand sleeps in 10 s against 17
    /// thousand for 0.9.0, the latency of 99 % 11 % higher; 57 thousand with
    /// tries of all its work, 18 % lower). D755: the turns of D754, cheaper,
    /// made the tries shorter while the clients' requests came as before:
    /// 98 thousand sleeps, 44 thousand with twice the work. With one
    /// connection a loop never tries (the server busy 0.53 of a core, as
    /// without the tries, against 1.01 with tries without a bound).
    fn try_before_sleep(st: &mut ServerState<c_int>, evs: &mut [EpollEvent; WAIT_EVENTS]) -> isize {
        // (a server of a few connections never tries: its work not timed)
        if st.conns.len() < WAIT_EVENTS {
            return 0;
        }
        let now = counter();
        if st.wake.last != 0 && now != 0 {
            let b = now.wrapping_sub(st.wake.last);
            st.wake.busy = if st.wake.busy == 0 { b } else { (st.wake.busy * 7 + b) / 8 };
        }
        if now == 0 || (st.shared && !spin_allowed(st)) {
            return 0;
        }
        if st.wake.skip > 0 {
            st.wake.skip -= 1;
            st.wake.skipped = true;
            return 0;
        }
        let budget = st.wake.busy.saturating_mul(2).min(TRY_MAX);
        let n = loop {
            // SAFETY: the kernel writes at most WAIT_EVENTS events at `evs`
            let n = again(|| unsafe { syscall6(SYS_EPOLL_WAIT, st.ep as usize, evs.as_mut_ptr() as usize, WAIT_EVENTS, 0, 0, 0) });
            if n != 0 || counter().wrapping_sub(now) >= budget {
                break n;
            }
        };
        if n > 0 {
            st.wake.fails = 0;
        } else if n == 0 {
            st.wake.fails = (st.wake.fails + 1).min(10);
            st.wake.skip = (1 << st.wake.fails) - 1;
        }
        n
    }

    /// The events `evs` of a wait: the connections waiting accepted, the
    /// bytes of the others read.
    fn read_ready(st: &mut ServerState<c_int>, evs: &[EpollEvent], max: usize, ids: &mut alloc::vec::Vec<i64>, lens: &mut alloc::vec::Vec<i64>, data: &mut alloc::vec::Vec<u8>) {
        for ev in evs {
            let tag = { ev.data };
            if tag == LISTENER {
                loop {
                    // SAFETY: no address asked (null pointers): integers only
                    let c = again(|| unsafe { syscall6(SYS_ACCEPT4, st.listener as usize, 0, 0, SOCK_NONBLOCK | SOCK_CLOEXEC, 0, 0) });
                    if c < 0 {
                        break;
                    }
                    keep_fd_room(c);
                    set_option(c, IPPROTO_TCP, TCP_NODELAY, 1);
                    // (to the loop of the listener that has the fewest
                    // connections, D739; a server of TLS keeps its own: its
                    // session made here)
                    if st.shared && st.tls == 0 && give(st.listener, c as c_int) {
                        continue;
                    }
                    let id = st.add(c as c_int);
                    if watch(st.ep, c as c_int, id as u64, conn_events(st)) < 0 {
                        st.take(id);
                        linux::close(c as c_int);
                        continue;
                    }
                    // a server of TLS: the session of the connection, its
                    // handshake made as its bytes come
                    if st.tls != 0 {
                        match dl().and_then(|d| tls::accept(d, tls::ServerCtx(st.tls), c as i64)) {
                            Some(sess) => st.sessions.push((id, sess.0, false)),
                            None => {
                                st.take(id);
                                linux::close(c as c_int);
                            }
                        }
                    }
                }
                continue;
            }
            let id = if tag & GIVEN != 0 { adopt(st, (tag & !GIVEN) as c_int) } else { tag as i64 };
            let Some(fd) = st.fd(id) else { continue };
            if st.tls != 0 {
                read_tls(st, id, max, ids, lens, data);
                continue;
            }
            let ended = { ev.events } & (EPOLLRDHUP | EPOLLHUP | EPOLLERR) != 0;
            read_conn(st, id, fd, max, ended, ids, lens, data);
        }
    }

    /// The connection `id` (socket `fd`) of a server without TLS read: at
    /// most `max` bytes (none: an end or a fault), nothing if it has none;
    /// in `more` when there may be more, or an end after them (`ended`:
    /// its events told one), since its events will not tell them again
    /// (edge-triggered, `CONN_EVENTS`).
    #[allow(clippy::too_many_arguments)]
    fn read_conn(st: &mut ServerState<c_int>, id: i64, fd: c_int, max: usize, ended: bool, ids: &mut alloc::vec::Vec<i64>, lens: &mut alloc::vec::Vec<i64>, data: &mut alloc::vec::Vec<u8>) {
        data.reserve(max);
        let at = data.len();
        // SAFETY: the kernel writes at most `max` bytes in the room reserved
        // after the `at` bytes of `data`
        let r = again(|| unsafe { syscall6(SYS_RECVFROM, fd as usize, data.as_mut_ptr().add(at) as usize, max, 0, 0, 0) });
        if r == EAGAIN {
            return;
        }
        let got = r.max(0) as usize;
        // SAFETY: the kernel wrote `got` bytes (at most `max`) there
        unsafe { data.set_len(at + got) };
        ids.push(id);
        lens.push(got as i64);
        if got > 0 && (got == max || ended) {
            st.more.push(id);
        }
    }

    /// The connection `id` of a server of TLS read: its handshake a step
    /// further, or at most `max` bytes of its stream (an end or a fault: 0).
    fn read_tls(st: &mut ServerState<c_int>, id: i64, max: usize, ids: &mut alloc::vec::Vec<i64>, lens: &mut alloc::vec::Vec<i64>, data: &mut alloc::vec::Vec<u8>) {
        let (Some((sess, done)), Some(d)) = (server_session(st, id), dl()) else { return };
        if !done {
            match tls::handshake(d, sess) {
                tls::Step::Done(_) => {
                    if let Some(x) = st.sessions.iter_mut().find(|x| x.0 == id) {
                        x.2 = true;
                    }
                }
                tls::Step::WantRead | tls::Step::WantWrite => return,
                _ => {
                    ids.push(id);
                    lens.push(0);
                    return;
                }
            }
        }
        let at = data.len();
        data.resize(at + max, 0);
        match tls::read(d, sess, &mut data[at..]) {
            tls::Step::Done(n) => {
                data.truncate(at + n);
                ids.push(id);
                lens.push(n as i64);
            }
            tls::Step::WantRead | tls::Step::WantWrite => data.truncate(at),
            _ => {
                data.truncate(at);
                ids.push(id);
                lens.push(0);
            }
        }
    }

    /// The connections of a server of TLS whose session holds bytes already
    /// decrypted, read without waiting (the socket has nothing left for
    /// `epoll` to tell).
    fn read_pending(st: &mut ServerState<c_int>, max: usize, ids: &mut alloc::vec::Vec<i64>, lens: &mut alloc::vec::Vec<i64>, data: &mut alloc::vec::Vec<u8>) {
        let Some(d) = dl() else { return };
        let ready: alloc::vec::Vec<i64> = st.sessions.iter().filter(|x| x.2 && tls::pending(d, tls::Session(x.1)) > 0).map(|x| x.0).collect();
        for id in ready {
            read_tls(st, id, max, ids, lens, data);
        }
    }

    /// `sysServerSend(server, id, bytes)`: all of them, waiting for a peer
    /// that reads slowly (at most SEND_WAIT_MS without progress: `TimedOut`).
    ///
    /// # Safety
    /// `out` the place of the result, `p` and `n` an array of bytes, the
    /// generated code's; `s` as `state`.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_serversend(out: *mut i64, s: i64, id: i64, p: *const u8, n: i64) {
        // SAFETY: the contract of this function
        let (st, all) = unsafe { (state(s), bytes_of(p, n)) };
        let r = match st {
            None => -9,
            Some(st) => server_send(st, id, all),
        };
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    fn server_send(st: &mut ServerState<c_int>, id: i64, all: &[u8]) -> i64 {
        let Some(fd) = st.fd(id) else { return -9 };
        let n = all.len();
        let mut at = 0usize;
        if st.tls != 0 {
            let (Some((sess, _)), Some(d)) = (server_session(st, id), dl()) else { return -9 };
            while at < n {
                match tls::write(d, sess, &all[at..]) {
                    tls::Step::Done(k) => at += k,
                    st @ (tls::Step::WantWrite | tls::Step::WantRead) => {
                        let events = if st == tls::Step::WantWrite { POLLOUT } else { 1 };
                        if wait_for(fd, events) == 0 {
                            return 6;
                        }
                    }
                    _ => return tls::TLS_FAULT,
                }
            }
            return 0;
        }
        while at < n {
            let r = again(|| send(fd as i64, &all[at..]));
            if r == EAGAIN {
                if wait_for(fd, POLLOUT) == 0 {
                    return 6;
                }
                continue;
            }
            if r < 0 {
                return net_code(r);
            }
            at += r as usize;
        }
        0
    }

    /// `sysServerDrop(server, id)`: the connection closed.
    ///
    /// # Safety
    /// `out` the place of the result, the generated code's; `s` as `state`.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_serverdrop(out: *mut i64, s: i64, id: i64) {
        // SAFETY: the contract of this function
        let r = match unsafe { state(s) } {
            None => -9,
            Some(st) => server_drop(st, id),
        };
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    fn server_drop(st: &mut ServerState<c_int>, id: i64) -> i64 {
        if let Some(i) = st.sessions.iter().position(|x| x.0 == id) {
            let (_, sess, _) = st.sessions.remove(i);
            if let Some(d) = dl() {
                tls::close(d, tls::Session(sess));
            }
        }
        match st.take(id) {
            Some(fd) => {
                linux::close(fd);
                0
            }
            None => -9,
        }
    }

    /// `sysServerClose(server)`: its connections, its listener and its set
    /// closed, its state freed.
    ///
    /// # Safety
    /// `out` the place of the result, the generated code's; `s` as `state`,
    /// given up by the program (consumed: never used again, D339).
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_serverclose(out: *mut i64, s: i64) {
        if s > 0 {
            // SAFETY: the state that `isc_sys_serveropen` made, freed once
            // (the handle is consumed, D339)
            let st = unsafe { alloc::boxed::Box::from_raw(s as *mut ServerState<c_int>) };
            if let Some(d) = dl() {
                for &(_, sess, _) in &st.sessions {
                    tls::close(d, tls::Session(sess));
                }
                if st.tls != 0 {
                    tls::free_server_ctx(d, tls::ServerCtx(st.tls));
                }
            }
            for &(_, fd) in &st.conns {
                linux::close(fd);
            }
            close_listener(st.listener as i64);
            linux::close(st.ep);
        }
        // SAFETY: the contract of this function
        unsafe { out.write(0) };
    }

    /// The delay of `ms` milliseconds of each read (`SO_RCVTIMEO`) and write
    /// of the socket `fd`: 0 for none.
    fn timeouts(fd: i64, ms: i64) -> isize {
        let tv = [ms.max(0) / 1000, (ms.max(0) % 1000) * 1000];
        // SAFETY: a `struct timeval` of 16 bytes of this frame, read by the
        // kernel
        let r = unsafe { syscall6(SYS_SETSOCKOPT, fd as usize, SOL_SOCKET, SO_RCVTIMEO, tv.as_ptr() as usize, 16, 0) };
        if r < 0 {
            return r;
        }
        // SAFETY: as above
        unsafe { syscall6(SYS_SETSOCKOPT, fd as usize, SOL_SOCKET, SO_SNDTIMEO, tv.as_ptr() as usize, 16, 0) }
    }

    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_settimeout(out: *mut i64, c: i64, ms: i64) {
        let r = net_code(timeouts(c, ms).min(0));
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_localport(out: *mut i64, l: i64) {
        let mut addr = [0u8; 28];
        let mut len: u32 = 28;
        // SAFETY: the kernel writes at most `len` bytes (28) at `addr`, and
        // their length at `len`, both of this frame
        let r = unsafe { syscall6(SYS_GETSOCKNAME, l as usize, addr.as_mut_ptr() as usize, &mut len as *mut u32 as usize, 0, 0, 0) };
        let v = if r < 0 { -1 } else { u16::from_be_bytes([addr[2], addr[3]]) as i64 };
        // SAFETY: the contract of this function
        unsafe { out.write(v) };
    }

    /// `sysUdpQuery(address, port, packet, ms)`: the packet sent, the first
    /// datagram from that address within `ms` milliseconds.
    ///
    /// # Safety
    /// `out` the place of the result, `a` and `an` a string, `p` and `n` an
    /// array of bytes, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_udpquery(out: *mut IscArrayCode, a: *const u8, an: i64, port: i64, p: *const u8, n: i64, ms: i64) {
        // SAFETY: the contract of this function
        let (address, packet) = unsafe { (bytes_of(a, an), bytes_of(p, n)) };
        let r = udp_query(address, port, packet, ms);
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }

    fn udp_query(address: &[u8], port: i64, packet: &[u8], ms: i64) -> IscArrayCode {
        let fail = |code: i64| IscArrayCode { a: IscArray { ptr: empty_bytes(), len: 0 }, code };
        let Some((addr, len, family)) = sockaddr(address, port, AF_INET6) else {
            return fail(-22);
        };
        let fd = socket(family, SOCK_DGRAM);
        if fd < 0 {
            return fail(net_code(fd));
        }
        let r = timeouts(fd as i64, ms.max(1));
        // SAFETY: the packet and the address read by the kernel, their
        // lengths given
        let r = if r < 0 { r } else { unsafe { syscall6(SYS_SENDTO, fd as usize, packet.as_ptr() as usize, packet.len(), 0, addr.as_ptr() as usize, len) } };
        if r < 0 {
            linux::close(fd as c_int);
            return fail(net_code(r));
        }
        let max = 65536usize;
        let buf = isc_alloc(max as i64);
        loop {
            let mut from = [0u8; 28];
            let mut flen: u32 = 28;
            // SAFETY: the kernel writes at most `max` bytes at `buf` (a new
            // block of `max`) and its sender at `from` (28 bytes, `flen`)
            let r = again(|| unsafe { syscall6(SYS_RECVFROM, fd as usize, buf as usize, max, 0, from.as_mut_ptr() as usize, &mut flen as *mut u32 as usize) });
            if r < 0 {
                // SAFETY: `buf` the block made above, not given to anything
                unsafe { isc_free(buf) };
                linux::close(fd as c_int);
                return fail(net_code(r));
            }
            // only the answer of the server asked
            if from[..len] == addr[..len] {
                linux::close(fd as c_int);
                // SAFETY: `buf` the block of `max` bytes made above, its
                // first `r` written by the kernel, given to the array
                return IscArrayCode { a: unsafe { bytes_read(buf, r as usize, max) }, code: 0 };
            }
        }
    }

    /// `sysResolve(host)`: the module resolves the names under Linux.
    ///
    /// # Safety
    /// `out` the place of the result, the generated code's.
    #[no_mangle]
    pub unsafe extern "C" fn isc_sys_resolve(out: *mut IscArrayCode, _p: *const u8, _n: i64) {
        let r = IscArrayCode { a: str_array(&mut core::iter::empty(), 0), code: 7 };
        // SAFETY: the contract of this function
        unsafe { out.write(r) };
    }
}

#[cfg(windows)]
mod imp {
    // every unsafe operation in a block with its reason (D569): the
    // pointers of the generated code (C1 of `lib.rs`), the handles of
    // servers (`server`, D339), the sockets of the program (a socket that
    // is not one: an error of Winsock, no memory touched), the buffers made
    // here
    #![deny(unsafe_op_in_unsafe_fn)]
    #![deny(clippy::undocumented_unsafe_blocks)]
    use super::*;
    use core::sync::atomic::AtomicBool;

    const AF_INET6: u16 = 23;
    const SOCK_STREAM: c_int = 1;
    const SOCK_DGRAM: c_int = 2;
    const SOL_SOCKET: c_int = 0xffff;
    // `~SO_REUSEADDR`: no other socket binds the port of this one (with
    // `SO_REUSEADDR` Windows let a second listener take the same port)
    const SO_EXCLUSIVEADDRUSE: c_int = !4;
    const SO_RCVTIMEO: c_int = 0x1006;
    const SO_SNDTIMEO: c_int = 0x1005;
    const INVALID_SOCKET: usize = !0;

    isc_runtime_core::system_dll! {
        "ws2_32.dll";
        fn WSAStartup(version: u16, data: *mut u8) -> c_int;
        fn WSAGetLastError() -> c_int;
        fn socket(af: c_int, kind: c_int, protocol: c_int) -> usize;
        fn connect(s: usize, name: *const u8, len: c_int) -> c_int;
        fn bind(s: usize, name: *const u8, len: c_int) -> c_int;
        fn listen(s: usize, backlog: c_int) -> c_int;
        fn accept(s: usize, addr: *mut u8, len: *mut c_int) -> usize;
        fn recv(s: usize, buf: *mut u8, len: c_int, flags: c_int) -> c_int;
        fn send(s: usize, buf: *const u8, len: c_int, flags: c_int) -> c_int;
        fn sendto(s: usize, buf: *const u8, len: c_int, flags: c_int, to: *const u8, tolen: c_int) -> c_int;
        fn recvfrom(s: usize, buf: *mut u8, len: c_int, flags: c_int, from: *mut u8, fromlen: *mut c_int) -> c_int;
        fn closesocket(s: usize) -> c_int;
        fn shutdown(s: usize, how: c_int) -> c_int;
        fn WSAPoll(fds: *mut WsaPollFd, n: u32, timeout: c_int) -> c_int;
        fn ioctlsocket(s: usize, cmd: i32, arg: *mut u32) -> c_int;
        fn setsockopt(s: usize, level: c_int, name: c_int, value: *const u8, len: c_int) -> c_int;
        fn getsockname(s: usize, name: *mut u8, len: *mut c_int) -> c_int;
        fn GetAddrInfoW(node: *const u16, service: *const u16, hints: *const c_void, result: *mut *mut AddrInfoW) -> c_int;
        fn FreeAddrInfoW(info: *mut AddrInfoW);
    }

    #[repr(C)]
    struct AddrInfoW {
        flags: c_int,
        family: c_int,
        socktype: c_int,
        protocol: c_int,
        addrlen: usize,
        canonname: *mut u16,
        addr: *const u8,
        next: *mut AddrInfoW,
    }

    static STARTED: AtomicBool = AtomicBool::new(false);

    /// Winsock started once, before the first socket.
    fn start() {
        if !STARTED.swap(true, Ordering::AcqRel) {
            let mut data = [0u8; 512];
            // SAFETY: WSADATA fits the 512 bytes given
            unsafe { WSAStartup(0x0202, data.as_mut_ptr()) };
        }
    }

    /// The code of the last error of Winsock (the codes of `system.rs`).
    fn last_code() -> i64 {
        // SAFETY: no argument
        match unsafe { WSAGetLastError() } {
            10061 => 5,
            10060 => 6,
            10013 => 2,
            10048 => 3,
            e => -(e as i64),
        }
    }

    /// The socket `h` closed (none: -1).
    ///
    /// # Safety
    /// `h` a socket of the program not closed yet, or -1.
    unsafe fn close_socket(h: i64) {
        // SAFETY: a socket of the program (the contract), closed once
        unsafe {
            if h >= 0 {
                closesocket(h as usize);
            }
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_connect(out: *mut HandleCode, p: *const u8, n: i64, port: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            start();
            let Some((addr, len, family)) = sockaddr(bytes_of(p, n), port, AF_INET6) else {
                *out = HandleCode { h: -1, code: -22 };
                return;
            };
            let s = socket(family as c_int, SOCK_STREAM, 0);
            if s == INVALID_SOCKET {
                *out = HandleCode { h: -1, code: last_code() };
                return;
            }
            if connect(s, addr.as_ptr(), len as c_int) != 0 {
                let code = last_code();
                closesocket(s);
                *out = HandleCode { h: -1, code };
                return;
            }
            *out = HandleCode { h: s as i64, code: 0 };
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_listen(out: *mut HandleCode, p: *const u8, n: i64, port: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            start();
            let Some((addr, len, family)) = sockaddr(bytes_of(p, n), port, AF_INET6) else {
                *out = HandleCode { h: -1, code: -22 };
                return;
            };
            let s = socket(family as c_int, SOCK_STREAM, 0);
            if s == INVALID_SOCKET {
                *out = HandleCode { h: -1, code: last_code() };
                return;
            }
            let one: c_int = 1;
            // a port already listened to: `WSAEADDRINUSE`, `AlreadyExists` as
            // under Linux and in the interpreter
            setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, &one as *const c_int as *const u8, 4);
            if bind(s, addr.as_ptr(), len as c_int) != 0 || listen(s, 128) != 0 {
                let code = last_code();
                closesocket(s);
                *out = HandleCode { h: -1, code };
                return;
            }
            *out = HandleCode { h: s as i64, code: 0 };
    
        }
    }

    /// `sysListenShared`: not under Windows (its headers have no
    /// `SO_REUSEPORT`, only `SO_REUSEADDR` and `SO_EXCLUSIVEADDRUSE`, D374;
    /// whether `SO_REUSEADDR` would share the connections out is not
    /// known here): the code of `EOPNOTSUPP`; `serve` keeps one loop there.
    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_listenshared(out: *mut HandleCode, _p: *const u8, _n: i64, _port: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            *out = HandleCode { h: -1, code: -95 };
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_accept(out: *mut AcceptOut, l: i64) {
        // SAFETY: the listener of the program; `addr` and `len` 28 bytes; `out`
        // the place of the result (C1 of `lib.rs`)
        unsafe {
            let mut addr = [0u8; 28];
            let mut len: c_int = 28;
            let s = accept(l as usize, addr.as_mut_ptr(), &mut len);
            if s == INVALID_SOCKET {
                *out = AcceptOut { h: -1, peer: new_str(b""), code: last_code() };
                return;
            }
            let peer = address_text(&addr, AF_INET6);
            *out = AcceptOut { h: s as i64, peer: new_str(peer.as_bytes()), code: 0 };
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_recv(out: *mut IscArrayCode, c: i64, max: i64) {
        // SAFETY: `buf` a new block of `max` bytes: a read writes at most `max`,
        // the block given to `bytes_read` or freed once; the socket of the
        // program
        unsafe {
            let max = max.clamp(1, 1 << 24) as usize;
            let buf = isc_alloc(max as i64);
            if let Some(sess) = session(c) {
                // `buf` holds `max` bytes
                let b = core::slice::from_raw_parts_mut(buf, max);
                *out = match tls::read(tls::no_dl(), sess, b) {
                    tls::Step::Done(n) => IscArrayCode { a: bytes_read(buf, n, max), code: 0 },
                    tls::Step::End => IscArrayCode { a: bytes_read(buf, 0, max), code: 0 },
                    st => {
                        isc_free(buf);
                        IscArrayCode { a: IscArray { ptr: empty_bytes(), len: 0 }, code: tls_code(st) }
                    }
                };
                return;
            }
            let r = recv(c as usize, buf, max as c_int, 0);
            if r < 0 {
                isc_free(buf);
                *out = IscArrayCode { a: IscArray { ptr: empty_bytes(), len: 0 }, code: last_code() };
                return;
            }
            *out = IscArrayCode { a: bytes_read(buf, r as usize, max), code: 0 };
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_send(out: *mut i64, c: i64, p: *const u8, n: i64) {
        // SAFETY: the `n` bytes at `p` (C1 of `lib.rs`), each send of at most
        // those from `at`; the socket of the program
        unsafe {
            let mut at = 0usize;
            let n = n.max(0) as usize;
            if let Some(sess) = session(c) {
                // `p` holds `n` bytes
                let all = core::slice::from_raw_parts(p, n);
                while at < n {
                    match tls::write(tls::no_dl(), sess, &all[at..]) {
                        tls::Step::Done(k) => at += k,
                        st => {
                            *out = tls_code(st);
                            return;
                        }
                    }
                }
                *out = 0;
                return;
            }
            while at < n {
                let r = send(c as usize, p.add(at), (n - at).min(1 << 30) as c_int, 0);
                if r < 0 {
                    *out = last_code();
                    return;
                }
                at += r as usize;
            }
            *out = 0;
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_close(out: *mut i64, c: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            if let Some(sess) = take_session(c) {
                tls::close(tls::no_dl(), sess);
            }
            close_socket(c);
            *out = 0;
    
        }
    }

    // ----- TLS of the connections (D343): SChannel ---------------------

    use isc_runtime_core::tls;

    fn tls_code(st: tls::Step) -> i64 {
        match st {
            tls::Step::WantRead | tls::Step::WantWrite => 6,
            _ => tls::TLS_FAULT,
        }
    }

    /// `sysTlsStart(conn, host, ca)`: the client of TLS on `conn`.
    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_tlsstart(out: *mut TextCode, c: i64, hp: *const u8, hn: i64, cp: *const u8, cn: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            match tls::connect(tls::no_dl(), c, bytes_of(hp, hn), bytes_of(cp, cn)) {
                Ok(sess) => {
                    with_sessions(|v| v.push((c, sess)));
                    *out = TextCode { text: new_str(b""), code: 0 };
                }
                Err((code, t)) => *out = TextCode { text: new_str(t.as_bytes()), code },
            }
    
        }
    }

    /// `sysServerOpenTls(listener, cert, key)`: a server whose connections
    /// speak TLS (D343).
    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_serveropentls(out: *mut HandleTextCode, l: i64, cp: *const u8, cn: i64, kp: *const u8, kn: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            let ctx = match tls::server_ctx(tls::no_dl(), bytes_of(cp, cn), bytes_of(kp, kn)) {
                Ok(c) => c,
                Err((code, t)) => {
                    close_socket(l);
                    *out = HandleTextCode { h: -1, text: new_str(t.as_bytes()), code };
                    return;
                }
            };
            let mut plain = HandleCode { h: -1, code: 0 };
            isc_sys_serveropen(&mut plain, l);
            if plain.code != 0 {
                tls::free_server_ctx(tls::no_dl(), ctx);
                *out = HandleTextCode { h: -1, text: new_str(b"the server"), code: plain.code };
                return;
            }
            if let Some(st) = server::<usize>(plain.h) {
                st.tls = ctx.0;
            }
            *out = HandleTextCode { h: plain.h, text: new_str(b""), code: 0 };
    
        }
    }

    /// The connection `id` of a server of TLS read: its handshake a step
    /// further, or at most `max` bytes of its stream (an end or a fault: 0).
    fn read_tls(st: &mut ServerState<usize>, id: i64, max: usize, ids: &mut alloc::vec::Vec<i64>, lens: &mut alloc::vec::Vec<i64>, data: &mut alloc::vec::Vec<u8>) {
        let Some(x) = st.sessions.iter().find(|x| x.0 == id).copied() else { return };
        let sess = tls::Session(x.1);
        if !x.2 {
            match tls::handshake(tls::no_dl(), sess) {
                tls::Step::Done(_) => {
                    if let Some(y) = st.sessions.iter_mut().find(|y| y.0 == id) {
                        y.2 = true;
                    }
                }
                tls::Step::WantRead | tls::Step::WantWrite => return,
                _ => {
                    ids.push(id);
                    lens.push(0);
                    return;
                }
            }
        }
        let at = data.len();
        data.resize(at + max, 0);
        match tls::read(tls::no_dl(), sess, &mut data[at..]) {
            tls::Step::Done(n) => {
                data.truncate(at + n);
                ids.push(id);
                lens.push(n as i64);
            }
            tls::Step::WantRead | tls::Step::WantWrite => data.truncate(at),
            _ => {
                data.truncate(at);
                ids.push(id);
                lens.push(0);
            }
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_closelistener(out: *mut i64, l: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            close_socket(l);
            *out = 0;
    
        }
    }

    /// `sysShutdown(conn)`: `shutdown(s, SD_SEND)`.
    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_shutdown(out: *mut i64, c: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            if let Some(sess) = session(c) {
                tls::notify_close(tls::no_dl(), sess);
            }
            *out = if shutdown(c as usize, 1) == 0 { 0 } else { last_code() };
    
        }
    }

    // ----- servers (D342): `WSAPoll` --------------------------------------

    #[repr(C)]
    struct WsaPollFd {
        fd: usize,
        events: i16,
        revents: i16,
    }

    const POLLRDNORM: i16 = 0x0100;
    const POLLWRNORM: i16 = 0x0010;
    const POLLERR: i16 = 0x0001;
    const POLLHUP: i16 = 0x0002;
    const FIONBIO: i32 = 0x8004667Eu32 as i32;
    const IPPROTO_TCP: c_int = 6;
    const TCP_NODELAY: c_int = 1;
    const WSAEWOULDBLOCK: c_int = 10035;
    const SEND_WAIT_MS: c_int = 30_000;

    /// `s` made non-blocking.
    ///
    /// # Safety
    /// `s` a socket of the program.
    unsafe fn nonblocking(s: usize) -> c_int {
        // SAFETY: a socket and a place for the flag
        unsafe {
            let mut on: u32 = 1;
            ioctlsocket(s, FIONBIO, &mut on)
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_serveropen(out: *mut HandleCode, l: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            if nonblocking(l as usize) != 0 {
                let code = last_code();
                close_socket(l);
                *out = HandleCode { h: -1, code };
                return;
            }
            let st = alloc::boxed::Box::new(ServerState { listener: l as usize, next: 1, conns: alloc::vec::Vec::new(), ep: 0usize, tls: 0, sessions: alloc::vec::Vec::new(), scratch: Default::default(), more: alloc::vec::Vec::new(), shared: false, load: None, wake: Wake::default() });
            *out = HandleCode { h: alloc::boxed::Box::into_raw(st) as i64, code: 0 };
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_serverwait(out: *mut WaitOut, s: i64, max: i64, ms: i64) {
        // SAFETY: the server (`server`, D339); `fds` a vector of its length
        // given to the poll; `out` the place of the result (C1 of `lib.rs`)
        unsafe {
            let empty = || IscArray { ptr: empty_bytes(), len: 0 };
            let Some(st) = server::<usize>(s) else {
                *out = WaitOut { ids: empty(), lens: empty(), data: empty(), code: -9 };
                return;
            };
            let max = max.clamp(1, 1 << 24) as usize;
            let (mut ids, mut lens, mut data) = st.take_scratch();
            // the sessions of TLS that hold bytes already received: read first
            if st.tls != 0 {
                let ready: alloc::vec::Vec<i64> = st.sessions.iter().filter(|x| x.2 && tls::pending(tls::no_dl(), tls::Session(x.1)) > 0).map(|x| x.0).collect();
                for id in ready {
                    read_tls(st, id, max, &mut ids, &mut lens, &mut data);
                }
                if !ids.is_empty() {
                    *out = WaitOut { ids: array_of(&ids), lens: array_of(&lens), data: array_of(&data), code: 0 };
                    st.keep_scratch((ids, lens, data));
                    return;
                }
            }
            // again while only connections were accepted, within the delay (as
            // under Linux and in the interpreter)
            let deadline = (ms >= 0).then(|| crate::isc_clock_ns().saturating_add(ms as u64 * 1_000_000));
            loop {
                let left = match deadline {
                    Some(d) => (d.saturating_sub(crate::isc_clock_ns()).div_ceil(1_000_000)).min(i32::MAX as u64) as c_int,
                    None => -1,
                };
                let mut fds: alloc::vec::Vec<WsaPollFd> = core::iter::once(st.listener).chain(st.conns.iter().map(|c| c.1)).map(|fd| WsaPollFd { fd, events: POLLRDNORM, revents: 0 }).collect();
                let r = WSAPoll(fds.as_mut_ptr(), fds.len() as u32, left);
                if r < 0 {
                    *out = WaitOut { ids: empty(), lens: empty(), data: empty(), code: last_code() };
                    st.keep_scratch((ids, lens, data));
                    return;
                }
                read_ready(st, &fds, max, &mut ids, &mut lens, &mut data);
                if !ids.is_empty() || r == 0 || left == 0 {
                    break;
                }
            }
            *out = WaitOut { ids: array_of(&ids), lens: array_of(&lens), data: array_of(&data), code: 0 };
            st.keep_scratch((ids, lens, data));
    
        }
    }

    /// The results `fds` of a poll: the connections waiting accepted, the
    /// bytes of the others read.
    ///
    /// # Safety
    /// `st` a server of `isc_sys_serveropen`, `fds` the results of the poll
    /// of its listener then its connections, in their order.
    unsafe fn read_ready(st: &mut ServerState<usize>, fds: &[WsaPollFd], max: usize, ids: &mut alloc::vec::Vec<i64>, lens: &mut alloc::vec::Vec<i64>, data: &mut alloc::vec::Vec<u8>) {
        // SAFETY: the sockets of the server; each read writes at most `max`
        // bytes in the room reserved after the `at` bytes of `data`, then its
        // length set to the bytes written
        unsafe {
            // the connections ready (their numbers taken before any is added)
            let ready: alloc::vec::Vec<i64> = st.conns.iter().zip(&fds[1..]).filter(|(_, f)| f.revents & (POLLRDNORM | POLLHUP | POLLERR) != 0).map(|(c, _)| c.0).collect();
            if fds[0].revents & POLLRDNORM != 0 {
                loop {
                    let c = accept(st.listener, core::ptr::null_mut(), core::ptr::null_mut());
                    if c == INVALID_SOCKET {
                        break;
                    }
                    let one: c_int = 1;
                    setsockopt(c, IPPROTO_TCP, TCP_NODELAY, &one as *const c_int as *const u8, 4);
                    if nonblocking(c) != 0 {
                        closesocket(c);
                        continue;
                    }
                    let id = st.add(c);
                    if st.tls != 0 {
                        match tls::accept(tls::no_dl(), tls::ServerCtx(st.tls), c as i64) {
                            Some(sess) => st.sessions.push((id, sess.0, false)),
                            None => {
                                st.take(id);
                                closesocket(c);
                            }
                        }
                    }
                }
            }
            for id in ready {
                let Some(fd) = st.fd(id) else { continue };
                if st.tls != 0 {
                    read_tls(st, id, max, ids, lens, data);
                    continue;
                }
                data.reserve(max);
                let at = data.len();
                // SAFETY: Winsock writes at most `max` bytes at the room
                // reserved after the `at` bytes of `data`
                let r = recv(fd, data.as_mut_ptr().add(at), max as c_int, 0);
                if r < 0 && WSAGetLastError() == WSAEWOULDBLOCK {
                    continue;
                }
                let got = r.max(0) as usize;
                // SAFETY: Winsock wrote `got` bytes there
                data.set_len(at + got);
                ids.push(id);
                lens.push(got as i64);
            }
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_serversend(out: *mut i64, s: i64, id: i64, p: *const u8, n: i64) {
        // SAFETY: the server (`server`, D339), the `n` bytes at `p` (C1 of
        // `lib.rs`), each send of at most those from `at`; `pfd` a place for the
        // poll
        unsafe {
            let Some(st) = server::<usize>(s) else {
                *out = -9;
                return;
            };
            let Some(fd) = st.fd(id) else {
                *out = -9;
                return;
            };
            let n = n.max(0) as usize;
            let mut at = 0usize;
            if st.tls != 0 {
                let Some(x) = st.sessions.iter().find(|x| x.0 == id) else {
                    *out = -9;
                    return;
                };
                // `p` holds `n` bytes
                let all = core::slice::from_raw_parts(p, n);
                while at < n {
                    match tls::write(tls::no_dl(), tls::Session(x.1), &all[at..]) {
                        tls::Step::Done(k) => at += k,
                        st => {
                            *out = tls_code(st);
                            return;
                        }
                    }
                }
                *out = 0;
                return;
            }
            while at < n {
                let r = send(fd, p.add(at), (n - at).min(1 << 30) as c_int, 0);
                if r < 0 {
                    if WSAGetLastError() != WSAEWOULDBLOCK {
                        *out = last_code();
                        return;
                    }
                    let mut pfd = WsaPollFd { fd, events: POLLWRNORM, revents: 0 };
                    if WSAPoll(&mut pfd, 1, SEND_WAIT_MS) == 0 {
                        *out = 6;
                        return;
                    }
                    continue;
                }
                at += r as usize;
            }
            *out = 0;
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_serverdrop(out: *mut i64, s: i64, id: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            let Some(st) = server::<usize>(s) else {
                *out = -9;
                return;
            };
            if let Some(i) = st.sessions.iter().position(|x| x.0 == id) {
                let (_, sess, _) = st.sessions.remove(i);
                tls::close(tls::no_dl(), tls::Session(sess));
            }
            *out = match st.take(id) {
                Some(fd) => {
                    closesocket(fd);
                    0
                }
                None => -9,
            };
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_serverclose(out: *mut i64, s: i64) {
        // SAFETY: the state that `isc_sys_serveropen` made, freed once (D339:
        // the program closes it once and uses it no more); its sockets closed
        // once
        unsafe {
            if s > 0 {
                // SAFETY: the state that `isc_sys_serveropen` made, freed once
                let st = alloc::boxed::Box::from_raw(s as *mut ServerState<usize>);
                for &(_, sess, _) in &st.sessions {
                    tls::close(tls::no_dl(), tls::Session(sess));
                }
                if st.tls != 0 {
                    tls::free_server_ctx(tls::no_dl(), tls::ServerCtx(st.tls));
                }
                for &(_, fd) in &st.conns {
                    closesocket(fd);
                }
                closesocket(st.listener);
            }
            *out = 0;
    
        }
    }

    /// The delay of each read and write of `s`, in milliseconds (a DWORD).
    ///
    /// # Safety
    /// `s` a socket of the program.
    unsafe fn timeouts(s: usize, ms: i64) -> c_int {
        // SAFETY: a socket and the 4 bytes of `v`
        unsafe {
            let v: u32 = ms.clamp(0, u32::MAX as i64) as u32;
            let r = setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &v as *const u32 as *const u8, 4);
            if r != 0 {
                return r;
            }
            setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &v as *const u32 as *const u8, 4)
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_settimeout(out: *mut i64, c: i64, ms: i64) {
        // SAFETY: the pointers of the generated code (C1 of `lib.rs`), its
        // sockets and servers (`server`, D339); `out` the place of the result
        unsafe {
            *out = if timeouts(c as usize, ms) == 0 { 0 } else { last_code() };
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_localport(out: *mut i64, l: i64) {
        // SAFETY: the listener of the program; `addr` and `len` 28 bytes; `out`
        // the place of the result (C1 of `lib.rs`)
        unsafe {
            let mut addr = [0u8; 28];
            let mut len: c_int = 28;
            *out = if getsockname(l as usize, addr.as_mut_ptr(), &mut len) != 0 { -1 } else { u16::from_be_bytes([addr[2], addr[3]]) as i64 };
    
        }
    }

    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_udpquery(out: *mut IscArrayCode, a: *const u8, an: i64, port: i64, p: *const u8, n: i64, ms: i64) {
        // SAFETY: the address and the `n` bytes at `p` (C1 of `lib.rs`); `buf` a
        // new block of `max` bytes, each read at most `max`, the block given to
        // `bytes_read` or freed once; `from` and `flen` 28 bytes; the socket
        // closed once
        unsafe {
            start();
            let fail = |code: i64| IscArrayCode { a: IscArray { ptr: empty_bytes(), len: 0 }, code };
            let Some((addr, len, family)) = sockaddr(bytes_of(a, an), port, AF_INET6) else {
                *out = fail(-22);
                return;
            };
            let s = socket(family as c_int, SOCK_DGRAM, 0);
            if s == INVALID_SOCKET {
                *out = fail(last_code());
                return;
            }
            if timeouts(s, ms.max(1)) != 0 || sendto(s, p, n.max(0) as c_int, 0, addr.as_ptr(), len as c_int) < 0 {
                let code = last_code();
                closesocket(s);
                *out = fail(code);
                return;
            }
            let max = 65536usize;
            let buf = isc_alloc(max as i64);
            loop {
                let mut from = [0u8; 28];
                let mut flen: c_int = 28;
                let r = recvfrom(s, buf, max as c_int, 0, from.as_mut_ptr(), &mut flen);
                if r < 0 {
                    let code = last_code();
                    isc_free(buf);
                    closesocket(s);
                    *out = fail(code);
                    return;
                }
                if from[..len] == addr[..len] {
                    closesocket(s);
                    *out = IscArrayCode { a: bytes_read(buf, r as usize, max), code: 0 };
                    return;
                }
            }
    
        }
    }

    /// `sysResolve(host)`: the addresses of `GetAddrInfoW` (D326), as text,
    /// each once.
    #[no_mangle]
    ///
    /// # Safety
    /// The pointers as the generated code gives them (C1 of `lib.rs`); a
    /// server as `server` asks (D339).
    pub unsafe extern "C" fn isc_sys_resolve(out: *mut IscArrayCode, p: *const u8, n: i64) {
        // SAFETY: the host (C1 of `lib.rs`), `wide` its NUL-terminated UTF-16;
        // the list of `GetAddrInfoW` read entry by entry (each address copied
        // only when it fits the 28 bytes of `b`), given back once; `out` the
        // place of the result
        unsafe {
            start();
            let host = alloc::string::String::from_utf8_lossy(bytes_of(p, n)).into_owned();
            let wide: alloc::vec::Vec<u16> = host.encode_utf16().chain(core::iter::once(0)).collect();
            let mut info: *mut AddrInfoW = core::ptr::null_mut();
            let r = GetAddrInfoW(wide.as_ptr(), core::ptr::null(), core::ptr::null(), &mut info);
            if r != 0 {
                let code = match r {
                    11001 => 1,
                    e => -(e as i64),
                };
                *out = IscArrayCode { a: str_array(&mut core::iter::empty(), 0), code };
                return;
            }
            let mut texts: alloc::vec::Vec<alloc::string::String> = alloc::vec::Vec::new();
            let mut it = info;
            while !it.is_null() {
                let a = &*it;
                if !a.addr.is_null() && a.addrlen <= 28 {
                    let mut b = [0u8; 28];
                    core::ptr::copy_nonoverlapping(a.addr, b.as_mut_ptr(), a.addrlen);
                    // the address alone, without its port
                    let t = address_text(&b, AF_INET6);
                    let ip = match t.rfind(':') {
                        Some(k) => t[..k].trim_start_matches('[').trim_end_matches(']').into(),
                        None => t,
                    };
                    if !texts.contains(&ip) {
                        texts.push(ip);
                    }
                }
                it = a.next;
            }
            FreeAddrInfoW(info);
            *out = IscArrayCode { a: str_array(&mut texts.iter().map(|t| t.as_str()), texts.len()), code: 0 };
    
        }
    }
}
