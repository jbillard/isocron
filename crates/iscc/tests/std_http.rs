//! The module `http` of the standard library, its client (SPEC section 18,
//! D340): responses by `Content-Length`, `chunked` and the end of the
//! stream, their faults, the addresses; requests to a server of HTTP
//! written here on the local machine; the same outputs in the interpreter
//! and in the compiled program; Valgrind.

mod common;
use common::*;

// (the interpreter in a process of its own: the programs here close their
// descriptors, which the processes the other tests start hold a copy of
// meanwhile, `interp_alone`)
fn interp_ok(src: &str, args: &[&str]) -> String {
    interp_alone(src, args)
}

use std::io::{Read, Write};
use std::net::TcpListener;

fn valgrind_clean(src: &str, name: &str, args: &[&str]) {
    checked_clean(src, name, args);
    let Some(vg) = valgrind_path() else {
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
    assert_eq!(out.status.code(), Some(0), "{} under valgrind:\n{}", name, String::from_utf8_lossy(&out.stderr));
}

/// D340: the client on responses written by the server side of the same
/// program (the kernel keeps them until the client reads): a length, a
/// body in chunks with an extension, a body to the end of the stream (HTTP
/// 1.0), a redirection given as it is, a body shorter than its length, a
/// status line and a length that are not; the parts of addresses (IPv6,
/// ports, schemes), `https://` sent to its module; compiled (1 and 4
/// threads) and interpreted, the same outputs; Valgrind.
#[test]
fn client_on_responses_of_every_form() {
    let src = include_str!("data/std_http.isc");
    let want = include_str!("data/std_http.out");
    assert_eq!(interp_ok(src, &[]), want, "interpreter");
    let bin = compile(src, "std_http");
    for t in [1, 4] {
        let r = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, want), "compiled, {} threads: {}", t, r.stderr);
    }
    valgrind_clean(src, "std_http", &[]);
}

/// The sizes of the chunks of `/split`: 1 to 9, 4096, 300000, 1 to 40
fn split_sizes() -> Vec<usize> {
    (1..10).chain([4096, 300000]).chain(1..41).collect()
}

/// A server of HTTP on the local machine, for a while, a request at a time:
/// `/hello` (a length, a header of its own), `/big` (3 MiB), `/chunks`
/// (1000 chunks), `/split` (chunks of every size sent in pieces cut
/// anywhere), `/redirect` (302), `/echo` (the method, a header and the
/// body of the request back), any other path 404. Its port.
fn http_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let mut req = Vec::new();
            let mut buf = [0u8; 4096];
            // the head, then the body by its length
            let head_end = loop {
                let n = s.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break None;
                }
                req.extend_from_slice(&buf[..n]);
                if let Some(i) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                    break Some(i + 4);
                }
            };
            let Some(head_end) = head_end else { continue };
            let head = String::from_utf8_lossy(&req[..head_end]).to_string();
            let length = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
            while req.len() < head_end + length {
                let n = s.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
            }
            let first = head.lines().next().unwrap_or("").to_string();
            let path = first.split(' ').nth(1).unwrap_or("").to_string();
            let reply: Vec<u8> = match path.as_str() {
                "/hello" => b"HTTP/1.1 200 OK\r\nX-Server: test\r\nContent-Length: 2\r\n\r\nhi".to_vec(),
                "/big" => {
                    let body: Vec<u8> = (0..3 * 1024 * 1024).map(|i| (i % 253) as u8).collect();
                    let mut r = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
                    r.extend_from_slice(&body);
                    r
                }
                "/chunks" => {
                    let mut r = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
                    for i in 0..1000 {
                        let piece: Vec<u8> = (0..(i % 37 + 1)).map(|j| ((i + j) % 256) as u8).collect();
                        r.extend_from_slice(format!("{:x}\r\n", piece.len()).as_bytes());
                        r.extend_from_slice(&piece);
                        r.extend_from_slice(b"\r\n");
                    }
                    r.extend_from_slice(b"0\r\n\r\n");
                    r
                }
                "/redirect" => b"HTTP/1.1 302 Found\r\nLocation: /hello\r\nContent-Length: 0\r\n\r\n".to_vec(),
                // D451: a surrogate (ED A0 80) in a header, then in a body
                "/surrogate" => b"HTTP/1.1 200 OK\r\nX-Bad: a\xed\xa0\x80\r\nContent-Length: 2\r\n\r\nhi".to_vec(),
                "/surrogate-body" => b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\na\xed\xa0\x80".to_vec(),
                // chunks of every size (one of 300000 bytes), a head of 40
                // headers, all sent below in pieces cut anywhere
                "/split" => {
                    let mut r = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n".to_vec();
                    for i in 0..40 {
                        r.extend_from_slice(format!("X-Header-{}: {}\r\n", i, "v".repeat(i * 7)).as_bytes());
                    }
                    r.extend_from_slice(b"\r\n");
                    for len in split_sizes() {
                        let piece: Vec<u8> = (0..len).map(|j| ((j * 7 + len) % 256) as u8).collect();
                        r.extend_from_slice(format!("{:X};ext=1\r\n", len).as_bytes());
                        r.extend_from_slice(&piece);
                        r.extend_from_slice(b"\r\n");
                    }
                    r.extend_from_slice(b"0\r\nTrailer: x\r\n\r\n");
                    r
                }
                "/echo" => {
                    let method = first.split(' ').next().unwrap_or("");
                    let x = head.lines().find_map(|l| l.strip_prefix("X-Test: ").map(|v| v.to_string())).unwrap_or_default();
                    let body = format!("{} {} {}", method, x, String::from_utf8_lossy(&req[head_end..]));
                    format!("HTTP/1.1 201 Created\r\nContent-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
                }
                _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
            };
            if path == "/split" {
                // pieces of 1 to 97 bytes, a pause now and then: the client
                // reads them as they come, cut anywhere (in a line, a chunk,
                // its CR LF)
                let _ = s.set_nodelay(true);
                let mut at = 0;
                let mut k = 0;
                while at < reply.len() {
                    let n = (k * 31 % 97 + 1).min(reply.len() - at);
                    if s.write_all(&reply[at..at + n]).is_err() {
                        break;
                    }
                    at += n;
                    k += 1;
                    if k % 40 == 0 {
                        std::thread::sleep(std::time::Duration::from_micros(300));
                    }
                }
                continue;
            }
            let _ = s.write_all(&reply);
        }
    });
    port
}

/// D340: `get` and `request` to the server of the test: a small body and a
/// header, 3 MiB read by their length, 1000 chunks, chunks of every size
/// received in pieces cut anywhere (a chunk of 300000 bytes read by
/// pieces), a redirection not
/// followed, a POST with a header of UTF-8 and a body, a head with a
/// surrogate (not text, D451) and a body with one (`?` by `text`), a connection
/// refused, a header that is not a token refused before sending; compiled
/// and interpreted, the same outputs; Valgrind.
#[test]
fn client_against_a_server_of_the_test() {
    let port = http_server().to_string();
    let big: u64 = (0..3u64 * 1024 * 1024).map(|i| i % 253).sum();
    let chunks: (u64, u64) = (0..1000u64).fold((0, 0), |(n, s), i| (n + i % 37 + 1, s + (0..(i % 37 + 1)).map(|j| (i + j) % 256).sum::<u64>()));
    let split: (usize, usize) = split_sizes().iter().fold((0, 0), |(n, s), &len| (n + len, s + (0..len).map(|j| (j * 7 + len) % 256).sum::<usize>()));
    let want = format!(
        "[/hello, /big, /chunks, /redirect, /missing]\n200 2 209 hi test\n200 3145728 {}\n200 {} {}\n200 {} {} {}\n302 /hello\n201 POST été a body\nmalformed: the head is not text\n200 a???\nrefused: 127.0.0.1:1\nmalformed: the header Bad Name\n",
        big, chunks.0, chunks.1, split.0, split.1, "v".repeat(39 * 7)
    );
    let src = include_str!("data/std_http_get.isc");
    assert_eq!(interp_ok(src, &[&port]), want, "interpreter");
    let r = run_bin(&compile(src, "std_http_get"), &[&port]);
    assert_eq!((r.code, r.stdout.as_str()), (0, want.as_str()), "compiled: {}", r.stderr);
    valgrind_clean(src, "std_http_get", &[&port]);
}

/// D342: the server answering the clients that the same program wrote
/// first (the kernel keeps their requests until it accepts them): two
/// requests one after the other on a connection, a body by its length,
/// HEAD (no body), HTTP/1.0 (closed after), a request that is not one
/// (400), `chunked` (501), a path not known (404), no `Host` (400), a
/// header of UTF-8, a header with a surrogate (400, D451); the
/// date hidden; compiled (1 and 4 threads) and interpreted, the same
/// outputs; Valgrind.
#[test]
fn server_on_requests_of_every_form() {
    let src = include_str!("data/std_http_serve.isc");
    let want = include_str!("data/std_http_serve.out");
    assert_eq!(interp_ok(src, &[]), want, "interpreter");
    let bin = compile(src, "std_http_serve");
    for t in [1, 4] {
        let r = run_bin_threads(&bin, &[], Some(t));
        assert_eq!((r.code, r.stdout.as_str()), (0, want), "compiled, {} threads: {}", t, r.stderr);
    }
    valgrind_clean(src, "std_http_serve", &[]);
}

/// One response read from `r`: its status, its headers (names in lower
/// case) and its body (by its length).
fn read_response(r: &mut std::io::BufReader<std::net::TcpStream>) -> (u16, Vec<(String, String)>, Vec<u8>) {
    use std::io::BufRead;
    let mut line = String::new();
    r.read_line(&mut line).unwrap();
    let status: u16 = line.split(' ').nth(1).unwrap_or("0").parse().unwrap_or(0);
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).unwrap() == 0 || h == "\r\n" {
            break;
        }
        let (k, v) = h.trim_end().split_once(':').unwrap();
        headers.push((k.to_ascii_lowercase(), v.trim().to_string()));
    }
    let len: usize = headers.iter().find(|(k, _)| k == "content-length").map(|(_, v)| v.parse().unwrap()).unwrap_or(0);
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).unwrap();
    (status, headers, body)
}

/// The clients of `server_against_clients_of_the_test`, on `port`: the
/// number of the requests they made that are answered.
fn server_clients(port: u16) -> usize {
    use std::io::BufReader;
    use std::net::TcpStream;
    let connect = move || {
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(120))).unwrap();
        s
    };
    let mut threads = Vec::new();
    // 8 connections kept alive, 25 requests each
    for t in 0..8 {
        threads.push(std::thread::spawn(move || {
            let s = connect();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            for i in 0..25 {
                write!(w, "GET /keep?{}.{} HTTP/1.1\r\nHost: test\r\n\r\n", t, i).unwrap();
                let (status, headers, body) = read_response(&mut r);
                assert_eq!((status, String::from_utf8(body).unwrap()), (200, format!("GET /keep {}.{}", t, i)));
                assert!(headers.iter().any(|(k, _)| k == "date"), "{:?}", headers);
                assert!(!headers.iter().any(|(k, _)| k == "connection"), "{:?}", headers);
            }
            25
        }));
    }
    // a body of 1 MiB sent back
    threads.push(std::thread::spawn(move || {
        let s = connect();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = s;
        let body: Vec<u8> = (0..1 << 20).map(|i| (i % 253) as u8).collect();
        write!(w, "POST /echo HTTP/1.1\r\nHost: test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
        w.write_all(&body).unwrap();
        let (status, headers, got) = read_response(&mut r);
        assert_eq!((status, got == body), (200, true));
        assert!(headers.contains(&("x-length".to_string(), (1 << 20).to_string())), "{:?}", headers);
        1
    }));
    // a body sent slowly, in pieces
    threads.push(std::thread::spawn(move || {
        let s = connect();
        s.set_nodelay(true).unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = s;
        let body: Vec<u8> = (0..40000).map(|i| (i % 7) as u8).collect();
        let head = format!("POST /sum HTTP/1.1\r\nHost: test\r\nContent-Length: {}\r\n\r\n", body.len());
        let all = [head.as_bytes(), &body].concat();
        for piece in all.chunks(9973) {
            w.write_all(piece).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (status, _, got) = read_response(&mut r);
        let want: u64 = body.iter().map(|&x| x as u64).sum();
        assert_eq!((status, String::from_utf8(got).unwrap()), (200, want.to_string()));
        1
    }));
    // a response of 2000000 bytes, then two requests written at once
    threads.push(std::thread::spawn(move || {
        let s = connect();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = s;
        w.write_all(b"GET /big?2000000 HTTP/1.1\r\nHost: test\r\n\r\n").unwrap();
        let (status, _, got) = read_response(&mut r);
        assert_eq!((status, got.len()), (200, 2000000));
        assert!(got.iter().enumerate().all(|(i, &x)| x == (i % 251) as u8));
        w.write_all(b"GET /a HTTP/1.1\r\nHost: test\r\n\r\nDELETE /b?c HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n").unwrap();
        let a = read_response(&mut r);
        let b = read_response(&mut r);
        assert_eq!((a.0, a.2, b.0, b.2), (200, b"GET /a ".to_vec(), 405, b"DELETE /b c".to_vec()));
        3
    }));
    // a body longer than 16 MiB: 413 at once, the connection closed
    threads.push(std::thread::spawn(move || {
        let s = connect();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = s;
        w.write_all(b"POST /echo HTTP/1.1\r\nHost: test\r\nContent-Length: 17000000\r\n\r\n").unwrap();
        let (status, headers, _) = read_response(&mut r);
        assert_eq!(status, 413);
        assert!(headers.contains(&("connection".to_string(), "close".to_string())), "{:?}", headers);
        1
    }));
    // a client that leaves in the middle of its request: no answer
    threads.push(std::thread::spawn(move || {
        let mut s = connect();
        s.write_all(b"GET /gone HTTP/1.1\r\nHo").unwrap();
        0
    }));
    threads.into_iter().map(|t| t.join().unwrap()).sum()
}

/// D342: `serveOn` in a program of its own against clients of the test,
/// at the same time: 8 connections kept alive for 25 requests each, a body
/// of 1 MiB sent back, a body sent slowly in pieces, a response of 2000000
/// bytes, two requests written at once, a body over the limit (413), a
/// client that leaves in the middle of a request; the server ends after
/// the 206 answers; compiled, interpreted (`iscc run`) and under Valgrind.
#[test]
fn server_against_clients_of_the_test() {
    let src = include_str!("data/std_http_server.isc");
    let bin = compile(src, "std_http_server");
    let dir = tmp("std_http_server_src");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("server.isc");
    std::fs::write(&file, src).unwrap();
    let vg = valgrind_path();
    let mut runs: Vec<(&str, std::process::Command)> = Vec::new();
    let mut c = std::process::Command::new(&bin);
    c.arg("206").env("ISC_THREADS", "4");
    runs.push(("compiled", c));
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_iscc"));
    c.arg("run").arg(&file).arg("206");
    runs.push(("interpreted", c));
    if let Some(vg) = vg {
        let opts = isc_codegen::Options { isa: isc_codegen::Isa::Avx2, ..isc_codegen::Options::default() };
        let vbin = compile_glibc(src, "std_http_server_vg", opts);
        let mut c = std::process::Command::new(&vg);
        c.args(["--error-exitcode=9", "--leak-check=full", "--errors-for-leak-kinds=definite,indirect", "-q"]).arg(&vbin).arg("206").env("ISC_ALLOC", "glibc").env("ISC_THREADS", "2");
        runs.push(("valgrind", c));
    }
    for (name, mut c) in runs {
        use std::io::BufRead;
        let mut child = c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("{}: no port: {:?}", name, line));
        assert_eq!(server_clients(port), 206, "{}", name);
        let o = child.wait_with_output().unwrap();
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut out, &mut rest).unwrap();
        assert_eq!((o.status.code(), rest.as_str()), (Some(0), "done\n"), "{}: {}", name, String::from_utf8_lossy(&o.stderr));
    }
}

/// D734: many connections with requests at the same time. 120 connections
/// opened (the queue of a listener holds 128 while the server is stopped)
/// and two requests written at once on each while the server is stopped
/// (`SIGSTOP`): when it goes on, they all have bytes (the kernel gives a
/// wait 64 of them at most, the others the next waits). The 240
/// answers, each connection's in their order, then the end of the server:
/// a pure function (`serveLoop`, on 1 and 4 threads) and an action
/// (`serveActionLoop`).
#[test]
fn server_answers_many_connections_at_once() {
    use std::io::{BufRead, BufReader};
    let src = include_str!("data/std_http_many.isc");
    let bin = compile(src, "std_http_many");
    for (mode, threads) in [("pure", "1"), ("pure", "4"), ("action", "1")] {
        let mut child = std::process::Command::new(&bin)
            .args(["240", mode])
            .env("ISC_THREADS", threads)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("{}: no port: {:?}", mode, line));
        let pid = child.id().to_string();
        let signal = |s: &str| assert!(std::process::Command::new("kill").args([s, &pid]).status().unwrap().success());
        signal("-STOP");
        let mut conns: Vec<std::net::TcpStream> = (0..120)
            .map(|_| {
                let s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                s.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
                s
            })
            .collect();
        for (c, s) in conns.iter_mut().enumerate() {
            write!(s, "GET /a?{0}.0 HTTP/1.1\r\nHost: t\r\n\r\nGET /b?{0}.1 HTTP/1.1\r\nHost: t\r\n\r\n", c).unwrap();
        }
        signal("-CONT");
        for (c, s) in conns.into_iter().enumerate() {
            let mut r = BufReader::new(s);
            let a = read_response(&mut r);
            let b = read_response(&mut r);
            assert_eq!((a.0, a.2, b.0, b.2), (200, format!("/a {}.0", c).into_bytes(), 200, format!("/b {}.1", c).into_bytes()), "{} on {} threads, connection {}", mode, threads, c);
        }
        let o = child.wait_with_output().unwrap();
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut out, &mut rest).unwrap();
        assert_eq!((o.status.code(), rest.as_str()), (Some(0), "done\n"), "{} on {} threads: {}", mode, threads, String::from_utf8_lossy(&o.stderr));
    }
}

/// D774: a turn whose arrivals are each whole requests, their connections
/// kept, is answered from the arrivals themselves; any other turn as
/// before. 12 connections, the server stopped while they write: a whole
/// request on each (answered from the arrivals); then on one two requests
/// at once, on one half a head, on one a request that closes its
/// connection, on the others a whole request (one turn, not answered from
/// the arrivals: a head cut, a connection that closes); the end of the head
/// cut; then a whole request on each connection left. The 36 answers, each
/// its connection's, in order, the connection closed after its answer, then
/// the end of the server: a pure function (on 1 and 4 threads) and an
/// action.
#[test]
fn server_answers_whole_requests_from_their_arrivals() {
    use std::io::{BufRead, BufReader, Read};
    let bin = compile(include_str!("data/std_http_many.isc"), "std_http_whole");
    for (mode, threads) in [("pure", "1"), ("pure", "4"), ("action", "1")] {
        let mut child = std::process::Command::new(&bin)
            .args(["36", mode])
            .env("ISC_THREADS", threads)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("{}: no port: {:?}", mode, line));
        let pid = child.id().to_string();
        let signal = |s: &str| assert!(std::process::Command::new("kill").args([s, &pid]).status().unwrap().success());
        let mut conns: Vec<BufReader<std::net::TcpStream>> = (0..12)
            .map(|_| {
                let s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                s.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
                BufReader::new(s)
            })
            .collect();
        let who = |c: usize| format!("{} on {} threads, connection {}", mode, threads, c);
        // a whole request on each
        signal("-STOP");
        for (c, s) in conns.iter_mut().enumerate() {
            write!(s.get_mut(), "GET /w?{} HTTP/1.1\r\nHost: t\r\n\r\n", c).unwrap();
        }
        signal("-CONT");
        for (c, s) in conns.iter_mut().enumerate() {
            let a = read_response(s);
            assert_eq!((a.0, a.2), (200, format!("/w {}", c).into_bytes()), "{}", who(c));
        }
        // a turn of every kind
        signal("-STOP");
        for (c, s) in conns.iter_mut().enumerate() {
            match c {
                0 => write!(s.get_mut(), "GET /p?0 HTTP/1.1\r\nHost: t\r\n\r\nGET /q?0 HTTP/1.1\r\nHost: t\r\n\r\n").unwrap(),
                2 => write!(s.get_mut(), "GET /cut?2 HTTP/1.1\r\nHo").unwrap(),
                3 => write!(s.get_mut(), "GET /last?3 HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n").unwrap(),
                _ => write!(s.get_mut(), "GET /m?{} HTTP/1.1\r\nHost: t\r\n\r\n", c).unwrap(),
            }
        }
        signal("-CONT");
        for (c, s) in conns.iter_mut().enumerate() {
            match c {
                0 => {
                    let (a, b) = (read_response(s), read_response(s));
                    assert_eq!((a.0, a.2, b.0, b.2), (200, b"/p 0".to_vec(), 200, b"/q 0".to_vec()), "{}", who(c));
                }
                2 => {}
                3 => {
                    let a = read_response(s);
                    assert_eq!((a.0, a.2), (200, b"/last 3".to_vec()), "{}", who(c));
                    let mut rest = Vec::new();
                    s.read_to_end(&mut rest).unwrap();
                    assert!(rest.is_empty(), "{}: {:?} after its last answer", who(c), rest);
                }
                _ => {
                    let a = read_response(s);
                    assert_eq!((a.0, a.2), (200, format!("/m {}", c).into_bytes()), "{}", who(c));
                }
            }
        }
        write!(conns[2].get_mut(), "st: t\r\n\r\n").unwrap();
        let a = read_response(&mut conns[2]);
        assert_eq!((a.0, a.2), (200, b"/cut 2".to_vec()), "{}", who(2));
        // a whole request on each connection left
        signal("-STOP");
        for (c, s) in conns.iter_mut().enumerate() {
            if c != 3 {
                write!(s.get_mut(), "GET /z?{} HTTP/1.1\r\nHost: t\r\n\r\n", c).unwrap();
            }
        }
        signal("-CONT");
        for (c, s) in conns.iter_mut().enumerate() {
            if c != 3 {
                let a = read_response(s);
                assert_eq!((a.0, a.2), (200, format!("/z {}", c).into_bytes()), "{}", who(c));
            }
        }
        let o = child.wait_with_output().unwrap();
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut out, &mut rest).unwrap();
        assert_eq!((o.status.code(), rest.as_str()), (Some(0), "done\n"), "{} on {} threads: {}", mode, threads, String::from_utf8_lossy(&o.stderr));
    }
}

/// D754: heads cut in the middle on many connections, received in one
/// wait in the reverse order of their numbers. 12 connections accepted
/// (fewer than the events of a wait, 16), the server stopped, the start of
/// a head written on each from the last to the first; the server goes on
/// and reads them in one wait (none complete: the table of the wait kept
/// as it is, then found by halving at the next wait, which a table in the
/// order of the wait failed), then the end of each head, then a second
/// request on each. The 24 answers, each its connection's, then the end of
/// the server.
#[test]
fn server_keeps_heads_cut_on_many_connections() {
    use std::io::{BufRead, BufReader};
    let src = include_str!("data/std_http_many.isc");
    // (a binary of its own: the test above builds the same program at the
    // same time)
    let bin = compile(src, "std_http_cut");
    for (mode, threads) in [("pure", "1"), ("pure", "4"), ("action", "1")] {
        let mut child = std::process::Command::new(&bin)
            .args(["24", mode])
            .env("ISC_THREADS", threads)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("{}: no port: {:?}", mode, line));
        let pid = child.id().to_string();
        let signal = |s: &str| assert!(std::process::Command::new("kill").args([s, &pid]).status().unwrap().success());
        let mut conns: Vec<std::net::TcpStream> = (0..12)
            .map(|_| {
                let s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                s.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
                s
            })
            .collect();
        // (accepted while the server runs: numbered in this order)
        std::thread::sleep(std::time::Duration::from_millis(300));
        signal("-STOP");
        for (c, s) in conns.iter_mut().enumerate().rev() {
            write!(s, "GET /a?{} HTTP/1.1\r\nHo", c).unwrap();
        }
        signal("-CONT");
        std::thread::sleep(std::time::Duration::from_millis(300));
        for s in conns.iter_mut() {
            write!(s, "st: t\r\n\r\n").unwrap();
        }
        let mut readers: Vec<BufReader<std::net::TcpStream>> = conns.into_iter().map(BufReader::new).collect();
        for (c, r) in readers.iter_mut().enumerate() {
            let a = read_response(r);
            assert_eq!((a.0, a.2), (200, format!("/a {}", c).into_bytes()), "{} on {} threads, connection {}", mode, threads, c);
            write!(r.get_mut(), "GET /b?{} HTTP/1.1\r\nHost: t\r\n\r\n", c).unwrap();
        }
        for (c, r) in readers.iter_mut().enumerate() {
            let b = read_response(r);
            assert_eq!((b.0, b.2), (200, format!("/b {}", c).into_bytes()), "{} on {} threads, connection {}", mode, threads, c);
        }
        let o = child.wait_with_output().unwrap();
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut out, &mut rest).unwrap();
        assert_eq!((o.status.code(), rest.as_str()), (Some(0), "done\n"), "{} on {} threads: {}", mode, threads, String::from_utf8_lossy(&o.stderr));
    }
}

/// D758: the connections watched edge-triggered: bytes left in a socket
/// after a wait's read are read again without being told. The server
/// stopped, a request with a body of 200000 bytes then a second request
/// written on one connection (more than a wait reads of a connection,
/// 65536), the server goes on: both answered, then a third on the same
/// connection, then the end of the server.
#[test]
fn server_reads_bytes_left_in_a_socket() {
    use std::io::{BufRead, BufReader};
    let src = include_str!("data/std_http_many.isc");
    let bin = compile(src, "std_http_left");
    for (mode, threads) in [("pure", "1"), ("pure", "4"), ("action", "1")] {
        let mut child = std::process::Command::new(&bin)
            .args(["3", mode])
            .env("ISC_THREADS", threads)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("{}: no port: {:?}", mode, line));
        let pid = child.id().to_string();
        let signal = |s: &str| assert!(std::process::Command::new("kill").args([s, &pid]).status().unwrap().success());
        let s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
        // (accepted while the server runs)
        std::thread::sleep(std::time::Duration::from_millis(300));
        signal("-STOP");
        let mut w = s.try_clone().unwrap();
        // (written by a thread of its own: the kernel may hold fewer bytes
        // than these while the server is stopped)
        let writer = std::thread::spawn(move || {
            write!(w, "POST /a?big HTTP/1.1\r\nHost: t\r\nContent-Length: 200000\r\n\r\n{}GET /b?next HTTP/1.1\r\nHost: t\r\n\r\n", "x".repeat(200000)).unwrap();
        });
        std::thread::sleep(std::time::Duration::from_millis(500));
        signal("-CONT");
        writer.join().unwrap();
        let mut r = BufReader::new(s);
        let a = read_response(&mut r);
        let b = read_response(&mut r);
        assert_eq!((a.0, a.2, b.0, b.2), (200, b"/a big".to_vec(), 200, b"/b next".to_vec()), "{} on {} threads", mode, threads);
        write!(r.get_mut(), "GET /c?last HTTP/1.1\r\nHost: t\r\n\r\n").unwrap();
        let c = read_response(&mut r);
        assert_eq!((c.0, c.2), (200, b"/c last".to_vec()), "{} on {} threads", mode, threads);
        let o = child.wait_with_output().unwrap();
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut out, &mut rest).unwrap();
        assert_eq!((o.status.code(), rest.as_str()), (Some(0), "done\n"), "{} on {} threads: {}", mode, threads, String::from_utf8_lossy(&o.stderr));
    }
}

/// D758: the end of a connection told with its last request (edge-
/// triggered, once): the server stopped, a request then the end of the
/// client's writing (`shutdown`) on a connection; the server goes on, answers
/// it and closes it (the client reads the end), before its own end: a
/// second request on another connection answered, then the end of the
/// server.
#[test]
fn server_closes_a_connection_ended_with_its_request() {
    use std::io::{BufRead, BufReader, Read};
    let src = include_str!("data/std_http_many.isc");
    let bin = compile(src, "std_http_ended");
    for (mode, threads) in [("pure", "1"), ("pure", "4"), ("action", "1")] {
        let mut child = std::process::Command::new(&bin)
            .args(["2", mode])
            .env("ISC_THREADS", threads)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("{}: no port: {:?}", mode, line));
        let pid = child.id().to_string();
        let signal = |s: &str| assert!(std::process::Command::new("kill").args([s, &pid]).status().unwrap().success());
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        signal("-STOP");
        write!(s, "GET /a?ended HTTP/1.1\r\nHost: t\r\n\r\n").unwrap();
        s.shutdown(std::net::Shutdown::Write).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        signal("-CONT");
        let mut r = BufReader::new(s);
        let a = read_response(&mut r);
        assert_eq!((a.0, a.2), (200, b"/a ended".to_vec()), "{} on {} threads", mode, threads);
        let mut tail = Vec::new();
        let end = r.read_to_end(&mut tail);
        assert!(end.is_ok() && tail.is_empty(), "{} on {} threads: the connection not closed: {:?}", mode, threads, end);
        let mut t = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        t.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
        write!(t, "GET /b?other HTTP/1.1\r\nHost: t\r\n\r\n").unwrap();
        let b = read_response(&mut BufReader::new(t));
        assert_eq!((b.0, b.2), (200, b"/b other".to_vec()), "{} on {} threads", mode, threads);
        let o = child.wait_with_output().unwrap();
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut out, &mut rest).unwrap();
        assert_eq!((o.status.code(), rest.as_str()), (Some(0), "done\n"), "{} on {} threads: {}", mode, threads, String::from_utf8_lossy(&o.stderr));
    }
}

/// A server of a test, killed when the test ends, by a panic too.
struct Server(Option<std::process::Child>);

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(c) = &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// D774: a compiled program that can listen has the room of its table of
/// descriptors from its start, grown on its first thread before it has
/// another (the kernel then grows it without a wait, and the first listener
/// starts no thread for it): 4096, or the descriptors it may have if fewer,
/// read by the program itself before it listens and once it does.
#[test]
fn a_program_that_can_listen_has_its_room_at_its_start() {
    let bin = compile(include_str!("data/std_net_fdroom.isc"), "std_net_fdroom");
    let limits = std::fs::read_to_string("/proc/self/limits").unwrap();
    let limit: usize = limits.lines().find(|l| l.starts_with("Max open files")).and_then(|l| l["Max open files".len()..].split_whitespace().next()).and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    for args in [&[][..], &["listen"][..]] {
        let out = std::process::Command::new(&bin).args(args).output().unwrap();
        assert!(out.status.success(), "{:?}: {}", args, String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let sizes: Vec<usize> = text.split_whitespace().filter_map(|w| w.parse().ok()).collect();
        assert_eq!(sizes.len(), 1 + args.len(), "{:?}: {:?}", args, text);
        for size in sizes {
            assert!(size >= limit.min(4096), "{:?}: room for {} descriptors (it may have {}): {:?}", args, size, limit, text);
        }
    }
}

/// D759: the table of descriptors of a process that listens has room for
/// its connections before they come (`FDSize` of /proc). The kernel starts
/// it at 64 and doubles it when a descriptor past its end is asked, each
/// time with a wait of a grace period of RCU, in a process of several
/// threads, for every thread asking for one: the loops of a server stayed
/// 25 to 54 ms in `accept4` at the 64th descriptor, the 128th, the 256th.
/// Now 4096 once the process listens (or the descriptors it may have, if
/// fewer), then twice the room once half is taken, by a thread of its own:
/// 8192 with 2100 connections.
#[test]
fn server_has_room_for_its_descriptors() {
    use std::io::{BufRead, BufReader};
    let bin = compile(include_str!("data/std_http_many.isc"), "std_http_fdroom");
    let field = |file: String, name: &str, at: usize| -> usize {
        let t = std::fs::read_to_string(&file).unwrap();
        let l = t.lines().find(|l| l.starts_with(name)).unwrap_or_else(|| panic!("no {} in {}", name, file));
        l[name.len()..].split_whitespace().nth(at).and_then(|v| v.parse().ok()).unwrap_or(usize::MAX)
    };
    for (mode, threads) in [("pure", "1"), ("pure", "4"), ("action", "1")] {
        let mut child = std::process::Command::new(&bin)
            .args(["1", mode])
            .env("ISC_THREADS", threads)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let pid = child.id();
        let mut server = Server(Some(child));
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("{}: no port: {:?}", mode, line));
        let limit = field(format!("/proc/{}/limits", pid), "Max open files", 0);
        let size = || field(format!("/proc/{}/status", pid), "FDSize:", 0);
        // (grown by a thread of its own: the listener does not wait for it)
        let grown = |want: usize, when: &str| {
            let start = std::time::Instant::now();
            while size() < want {
                assert!(start.elapsed() < std::time::Duration::from_secs(30), "{} on {} threads: room for {} descriptors {} (it may have {})", mode, threads, size(), when, limit);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        grown(limit.min(4096), "once it listens");
        // the thread that grew it joined, its stack given back: as many
        // mappings without access (the page under a stack) as threads, as
        // before it (not with glibc's threads, whose stacks glibc keeps,
        // nor under the checking allocator, which has such pages of its own)
        if std::env::var("ISC_ALLOC").is_err() {
            let start = std::time::Instant::now();
            loop {
                let threads = std::fs::read_dir(format!("/proc/{}/task", pid)).unwrap().count();
                let guards = std::fs::read_to_string(format!("/proc/{}/maps", pid)).unwrap().lines().filter(|l| l.split_whitespace().nth(1) == Some("---p")).count();
                if guards <= threads {
                    break;
                }
                assert!(start.elapsed() < std::time::Duration::from_secs(30), "{} on {} threads: {} mappings without access for {} threads: the stack of the thread that grew the table kept", mode, threads, guards, threads);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        // (2100 connections, where the process and this test may have them)
        let mine = field("/proc/self/limits".to_string(), "Max open files", 0);
        let mut conns = Vec::new();
        if limit >= 8192 && mine >= 4096 {
            for i in 0..2100 {
                conns.push(std::net::TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|e| panic!("{} on {} threads: connection {}: {}", mode, threads, i, e)));
            }
            grown(8192, "with 2100 connections");
        }
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
        write!(s, "GET /a?room HTTP/1.1\r\nHost: t\r\n\r\n").unwrap();
        let a = read_response(&mut BufReader::new(s));
        assert_eq!((a.0, a.2), (200, b"/a room".to_vec()), "{} on {} threads", mode, threads);
        let o = server.0.take().unwrap().wait_with_output().unwrap();
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut out, &mut rest).unwrap();
        assert_eq!((o.status.code(), rest.as_str()), (Some(0), "done\n"), "{} on {} threads: {}", mode, threads, String::from_utf8_lossy(&o.stderr));
        drop(conns);
    }
}

/// D352: a handler that is an action (`serveOn`, D386): it prints each
/// request and reads a file, the requests of one connection answered one at
/// a time in their order; a pure function where an action is expected;
/// `forEach` with a lambda that prints. Run in a folder of its own, the
/// interpreter (`iscc run`) and compiled on 1 and 4 threads: the same output.
#[test]
fn server_with_a_handler_that_is_an_action() {
    let src = include_str!("data/std_http_serve_action.isc");
    let want = include_str!("data/std_http_serve_action.out");
    let d = tmp("std_http_serve_action_dir");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("serve_action.isc"), src).unwrap();
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_iscc")).args(["run", "serve_action.isc"]).current_dir(&d).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), want, "interpreter: {}", String::from_utf8_lossy(&o.stderr));
    let bin = compile(src, "std_http_serve_action");
    for t in ["1", "4"] {
        let o = std::process::Command::new(&bin).current_dir(&d).env("ISC_THREADS", t).output().unwrap();
        assert_eq!((o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned()), (Some(0), want.to_string()), "compiled, {} threads", t);
    }
    assert!(!d.join("isc-serve-action.txt").exists(), "the file of the test left");
}

/// D738: the table of a server holds the connections that have bytes not
/// yet a request, not every connection: N connections opened, then one
/// request on each, the last opened first (each connection's bytes after
/// those of one numbered later: the table was sorted again at each turn,
/// in arrays of each of its sizes), the server's peak (`VmHWM`, without
/// huge pages) with 16 and 1000 connections. Before, 596 and 1532 KiB (950
/// bytes a connection); now 572 and 620.
#[test]
fn server_memory_does_not_grow_with_idle_connections() {
    use std::io::{BufRead, BufReader};
    // (not under the checking allocator: it keeps each block freed in its
    // quarantine, poisoned, its memory growing with the requests answered)
    if std::env::var("ISC_ALLOC").as_deref() == Ok("check") {
        return;
    }
    let bin = compile(include_str!("data/std_http_many.isc"), "std_http_many_idle");
    let peak = |n: usize| -> u64 {
        let mut child = std::process::Command::new("python3")
            // (without huge pages, PR_SET_THP_DISABLE; and without the
            // random places of the heap and the mappings, ADDR_NO_RANDOMIZE,
            // D748: with glibc's allocator the peaks moved with them, 2140 to
            // 2244 KiB with 16 connections from one run to the next, the
            // growth -88 to +228 KiB; without them +32 every time)
            .args(["-c", "import ctypes, os, sys; c = ctypes.CDLL(None); c.prctl(41, 1, 0, 0, 0); c.personality(0x0040000); os.execv(sys.argv[1], sys.argv[1:])"])
            .arg(&bin)
            .args([(n + 1).to_string().as_str(), "pure"])
            .env("ISC_THREADS", "1")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("no port: {:?}", line));
        let mut conns: Vec<BufReader<std::net::TcpStream>> = (0..n)
            .map(|_| {
                let s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                s.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
                BufReader::new(s)
            })
            .collect();
        for i in (0..n).rev() {
            write!(conns[i].get_mut(), "GET /a?{} HTTP/1.1\r\nHost: t\r\n\r\n", i).unwrap();
            let r = read_response(&mut conns[i]);
            assert_eq!((r.0, r.2), (200, format!("/a {}", i).into_bytes()), "connection {} of {}", i, n);
        }
        let status = std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap();
        let hwm = status.lines().find(|l| l.starts_with("VmHWM")).and_then(|l| l.split_whitespace().nth(1)).and_then(|k| k.parse().ok()).unwrap();
        write!(conns[0].get_mut(), "GET /a?0 HTTP/1.1\r\nHost: t\r\n\r\n").unwrap();
        read_response(&mut conns[0]);
        assert!(child.wait().unwrap().success());
        hwm
    };
    let (few, many) = (peak(16), peak(1000));
    assert!(many < few + 200, "{} KiB with 16 connections, {} with 1000", few, many);
}

/// The listening sockets of `port` (IPv4) of the machine.
fn listeners_of(port: u16) -> usize {
    let t = std::fs::read_to_string("/proc/net/tcp").unwrap();
    t.lines()
        .skip(1)
        .filter(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            f.len() > 3 && f[3] == "0A" && f[1].rsplit(':').next().and_then(|p| u16::from_str_radix(p, 16).ok()) == Some(port)
        })
        .count()
}

/// The sets of `epoll` of the process `pid` that watch the listener of a
/// server of `net` (its number in the set: `u64::MAX`), for each whether it
/// is woken alone (`EPOLLEXCLUSIVE`). None yet while its descriptors cannot
/// be read: during an `exec` (of `taskset`, then of the server) the kernel
/// makes the process not dumpable, its `/proc/PID/fd` root's (D747).
fn listener_watches(pid: u32) -> Vec<bool> {
    let mut out = Vec::new();
    let Ok(fds) = std::fs::read_dir(format!("/proc/{}/fd", pid)) else { return out };
    for e in fds.flatten() {
        if std::fs::read_link(e.path()).map(|l| l.to_string_lossy() == "anon_inode:[eventpoll]").unwrap_or(false) {
            let info = std::fs::read_to_string(format!("/proc/{}/fdinfo/{}", pid, e.file_name().to_string_lossy())).unwrap_or_default();
            for l in info.lines().filter(|l| l.starts_with("tfd:") && l.contains("data: ffffffffffffffff")) {
                let events = l.split_whitespace().skip_while(|w| *w != "events:").nth(1).and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0);
                out.push(events & (1 << 28) != 0);
            }
        }
    }
    out
}

/// D747: the watches of a process read while it runs its `exec`s (`taskset`,
/// then the program it starts) are none yet, not a failure: suite 536 failed
/// once on `Permission denied` there, a listener already on the port (one
/// of a test run beside it) letting `crowded_loops_ask_short_slices` read
/// the descriptors of its child before the server was started. Here 200
/// children read from their start to their end (about 1 % of such reads
/// refused on this machine).
#[test]
fn listener_watches_of_a_process_in_exec() {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let list = status.lines().find(|l| l.starts_with("Cpus_allowed_list:")).unwrap().split_whitespace().nth(1).unwrap().to_string();
    let cpu = list.split([',', '-']).next().unwrap().to_string();
    let mut reads = 0;
    for _ in 0..200 {
        let mut child = std::process::Command::new("taskset").args(["-c", &cpu, "sleep", "0.01"]).spawn().unwrap();
        while child.try_wait().unwrap().is_none() {
            assert!(listener_watches(child.id()).is_empty());
            reads += 1;
        }
    }
    assert!(reads > 200);
}

/// D374, D739: `serve(port, handler)` runs a loop of events on each thread
/// of the pool under Linux, all on one listener of the port (one queue of
/// connections), each loop woken alone and taking one connection at a
/// time: one listener and 4 loops watching it alone with 4 threads, one
/// loop interpreted; a second server on the port refused; 64 connections of
/// 50 requests each all answered.
#[test]
fn serve_runs_a_loop_on_each_thread() {
    loops_on_each_thread(include_str!("data/std_http_serve_loops.isc"), "std_http_serve_loops");
}

/// D385: `serve(port, handler)` given an action too (D386), one that
/// prints: one listener and 4 loops on it with 4 threads (D739), one loop
/// interpreted, a second server refused, the requests of each connection
/// answered in their order.
#[test]
fn serve_action_runs_a_loop_on_each_thread() {
    loops_on_each_thread(include_str!("data/std_http_serve_action_loops.isc"), "std_http_serve_action_loops");
}

fn loops_on_each_thread(src: &str, name: &str) {
    use std::io::BufReader;
    let bin = compile(src, name);
    let dir = tmp(&format!("{}_src", name));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join(format!("{}.isc", name));
    std::fs::write(&file, src).unwrap();
    for (name, loops) in [("compiled", 4), ("interpreted", 1)] {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut c = if name == "compiled" {
            let mut c = std::process::Command::new(&bin);
            c.arg(port.to_string()).env("ISC_THREADS", "4");
            c
        } else {
            let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_iscc"));
            c.arg("run").arg(&file).arg(port.to_string());
            c
        };
        let mut child = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        let start = std::time::Instant::now();
        let watching = |pid: u32| if name == "compiled" { listener_watches(pid).len() } else { 1 };
        while listeners_of(port) < 1 || watching(child.id()) < loops {
            assert!(start.elapsed() < std::time::Duration::from_secs(60), "{}: {} listeners, {} loops", name, listeners_of(port), watching(child.id()));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(listeners_of(port), 1, "{}", name);
        if name == "compiled" {
            assert_eq!(listener_watches(child.id()), vec![true; loops], "{}: each loop woken alone", name);
        }
        // a second server on the port refused, whatever its threads: it
        // never joins the listeners of the first
        let mut second = std::process::Command::new(&bin);
        let o = second.arg(port.to_string()).env("ISC_THREADS", "4").output().unwrap();
        assert_eq!((o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned()), (Some(1), "error\n".to_string()), "{}: a second server", name);
        assert_eq!(listeners_of(port), 1, "{}: after the second server", name);
        let threads: Vec<_> = (0..64)
            .map(|t| {
                std::thread::spawn(move || {
                    let s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                    s.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    let mut w = s;
                    let mut ok = 0;
                    for i in 0..50 {
                        write!(w, "GET /c{}.{} HTTP/1.1\r\nHost: test\r\n\r\n", t, i).unwrap();
                        let (status, _, body) = read_response(&mut r);
                        ok += (status == 200 && body == format!("GET /c{}.{}", t, i).into_bytes()) as usize;
                    }
                    ok
                })
            })
            .collect();
        let answered: usize = threads.into_iter().map(|t| t.join().unwrap()).sum();
        child.kill().unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(answered, 64 * 50, "{}: {}", name, String::from_utf8_lossy(&o.stderr));
    }
}

/// The connections that each set of `epoll` of the process `pid` watches
/// (all its sockets but the listener), sorted.
fn connections_per_loop(pid: u32) -> Vec<usize> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(format!("/proc/{}/fd", pid)).unwrap().flatten() {
        if std::fs::read_link(e.path()).map(|l| l.to_string_lossy() == "anon_inode:[eventpoll]").unwrap_or(false) {
            let info = std::fs::read_to_string(format!("/proc/{}/fdinfo/{}", pid, e.file_name().to_string_lossy())).unwrap_or_default();
            out.push(info.lines().filter(|l| l.starts_with("tfd:") && !l.contains("data: ffffffffffffffff")).count());
        }
    }
    out.sort();
    out
}

/// The slices of time of the threads of the process `pid` (`se.slice` of
/// their `sched`, Linux 6.12 and after: none before), in nanoseconds.
fn slices_of(pid: u32) -> Vec<u64> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(format!("/proc/{}/task", pid)).unwrap().flatten() {
        let sched = std::fs::read_to_string(e.path().join("sched")).unwrap_or_default();
        if let Some(v) = sched.lines().find(|l| l.starts_with("se.slice")).and_then(|l| l.split_whitespace().last()).and_then(|v| v.parse().ok()) {
            out.push(v);
        }
    }
    out
}

/// D743: 4 loops on 2 processors (`ISC_THREADS=4`, `taskset` of 2 CPUs),
/// a pure function and an action: each loop given its share of 12
/// connections and asking for slices of time of 100 us (4 loops always
/// ready waited for each other at the ticks of the system, 5 to 8 ms for
/// 1 % of the requests); on 4 processors the loops keep the slice of the
/// system. A request on each connection, all answered.
#[test]
fn crowded_loops_ask_short_slices() {
    let allowed = std::fs::read_to_string("/proc/self/status").unwrap();
    let list = allowed.lines().find(|l| l.starts_with("Cpus_allowed_list:")).unwrap().split_whitespace().nth(1).unwrap().to_string();
    let mut cpus: Vec<usize> = Vec::new();
    for part in list.split(',') {
        let (a, b): (usize, usize) = part.split_once('-').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).unwrap_or_else(|| (part.parse().unwrap(), part.parse().unwrap()));
        cpus.extend(a..=b);
    }
    if cpus.len() < 4 {
        return;
    }
    let pure = compile(include_str!("data/std_http_serve_loops.isc"), "std_http_crowded_pure");
    let action = compile(include_str!("data/std_http_serve_action_loops.isc"), "std_http_crowded_action");
    let two = format!("{},{}", cpus[0], cpus[1]);
    let four = format!("{},{},{},{}", cpus[0], cpus[1], cpus[2], cpus[3]);
    for (bin, set, short) in [(&pure, &two, 4), (&action, &two, 4), (&pure, &four, 0)] {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut child = std::process::Command::new("taskset").args(["-c", set]).arg(bin).arg(port.to_string()).env("ISC_THREADS", "4").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        let start = std::time::Instant::now();
        while listeners_of(port) < 1 || listener_watches(child.id()).len() < 4 {
            assert!(start.elapsed() < std::time::Duration::from_secs(60), "{:?} on {}: no server", bin, set);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut conns: Vec<_> = (0..12).map(|_| std::net::TcpStream::connect(("127.0.0.1", port)).unwrap()).collect();
        let mut answered = 0;
        for (i, s) in conns.iter_mut().enumerate() {
            s.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
            write!(s, "GET /c{} HTTP/1.1\r\nHost: test\r\n\r\n", i).unwrap();
            let (status, _, _) = read_response(&mut std::io::BufReader::new(s.try_clone().unwrap()));
            answered += (status == 200) as usize;
        }
        let per_loop = connections_per_loop(child.id());
        let slices = slices_of(child.id());
        drop(conns);
        child.kill().unwrap();
        let o = child.wait_with_output().unwrap();
        assert_eq!(answered, 12, "{:?} on {}: {}", bin, set, String::from_utf8_lossy(&o.stderr));
        assert_eq!(per_loop, vec![3, 3, 3, 3], "{:?} on {}", bin, set);
        if !slices.is_empty() {
            assert_eq!(slices.iter().filter(|&&s| s == 100_000).count(), short, "{:?} on {}: slices {:?}", bin, set, slices);
        }
    }
}

/// The processor each thread of the process `pid` but its first last ran
/// on (the 39th field of its `stat`), by thread.
fn processors_of_threads(pid: u32) -> Vec<(u32, usize)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(format!("/proc/{}/task", pid)).unwrap().flatten() {
        let tid: u32 = e.file_name().to_string_lossy().parse().unwrap();
        let stat = std::fs::read_to_string(e.path().join("stat")).unwrap_or_default();
        // (after the name, in parentheses: the fields from the 3rd)
        if let Some(cpu) = stat.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(36)).and_then(|v| v.parse().ok()) {
            if tid != pid {
                out.push((tid, cpu));
            }
        }
    }
    out.sort();
    out
}

/// D760: 4 loops on 4 processors, one moved by force onto the processor of
/// another (bound to it, then given back the 4): after a request on each
/// connection, each loop on a processor of its own again. A loop that
/// wakes looks whether another loop of its listener was last seen on its
/// processor, and moves to one of its processors where none was; the
/// scheduler leaves two loops that both stay busy on one processor for
/// 0.05 to 0.9 s, each waiting a tick for the other. Without it the loop
/// moved stays where it was put.
#[test]
fn loops_leave_a_shared_processor() {
    let allowed = std::fs::read_to_string("/proc/self/status").unwrap();
    let list = allowed.lines().find(|l| l.starts_with("Cpus_allowed_list:")).unwrap().split_whitespace().nth(1).unwrap().to_string();
    let mut cpus: Vec<usize> = Vec::new();
    for part in list.split(',') {
        let (a, b): (usize, usize) = part.split_once('-').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).unwrap_or_else(|| (part.parse().unwrap(), part.parse().unwrap()));
        cpus.extend(a..=b);
    }
    if cpus.len() < 4 {
        return;
    }
    let bin = compile(include_str!("data/std_http_serve_loops.isc"), "std_http_shared_processor");
    let four = format!("{},{},{},{}", cpus[0], cpus[1], cpus[2], cpus[3]);
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = std::process::Command::new("taskset").args(["-c", &four]).arg(&bin).arg(port.to_string()).env("ISC_THREADS", "4").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
    let pid = child.id();
    let _server = Server(Some(child));
    let start = std::time::Instant::now();
    // (4 loops, and the thread that grows the table of descriptors ended)
    while listeners_of(port) < 1 || listener_watches(pid).len() < 4 || processors_of_threads(pid).len() != 4 {
        assert!(start.elapsed() < std::time::Duration::from_secs(60), "no server: {:?}", processors_of_threads(pid));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mut conns: Vec<_> = (0..12).map(|_| std::net::TcpStream::connect(("127.0.0.1", port)).unwrap()).collect();
    // (a request on each connection, 5 ms apart: a loop looks at its
    // processor when it wakes more than about 1 ms after its last wait)
    let mut ask = |round: usize| {
        for (i, s) in conns.iter_mut().enumerate() {
            s.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
            write!(s, "GET /c{}.{} HTTP/1.1\r\nHost: test\r\n\r\n", round, i).unwrap();
            let (status, _, _) = read_response(&mut std::io::BufReader::new(s.try_clone().unwrap()));
            assert_eq!(status, 200, "request {} of round {}", i, round);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    ask(0);
    let distinct = |v: &[(u32, usize)]| (0..v.len()).all(|i| (0..i).all(|j| v[i].1 != v[j].1));
    for turn in 1..=3 {
        // a loop onto the processor of another: bound to it and woken by a
        // request (a thread that sleeps moves when it wakes), then given
        // back the 4 processors
        let before = processors_of_threads(pid);
        let (a, _) = before[turn % 4];
        let (_, to) = before[(turn + 1) % 4];
        let set = |list: &str| assert!(std::process::Command::new("taskset").args(["-pc", list, &a.to_string()]).stdout(std::process::Stdio::null()).status().unwrap().success());
        set(&to.to_string());
        ask(turn * 1000);
        let bound = processors_of_threads(pid);
        assert!(bound.contains(&(a, to)), "turn {}: the thread {} not on the processor {}: {:?}", turn, a, to, bound);
        set(&four);
        // each loop woken: one that finds another on its processor leaves
        // it (under the load of other tests a loop may be moved again as
        // it wakes: asked until each has a processor)
        let start = std::time::Instant::now();
        let mut round = 1;
        loop {
            ask(turn * 1000 + round);
            let after = processors_of_threads(pid);
            if distinct(&after) {
                break;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(20), "turn {}: two loops still on a processor: {:?} (the thread {} was put on {}, from {:?})", turn, after, a, to, before);
            round += 1;
        }
    }
    drop(conns);
}

/// D395: `headerOf` compares the names byte by byte, the case of ASCII
/// ignored, without making texts: the last header of a name, its case
/// mixed; a name missing, empty, a prefix of another, longer; only the
/// case of ASCII ignored, as RFC 9110 compares the names of fields (`été`
/// does not find `Été`). The interpreter and compiled.
#[test]
fn header_of_by_bytes() {
    let src = "import * as http from \"http\";

action main(args: string[k]): i32 {
    const hs = [[\"X-Id\", \"1\"] as const, [\"Server\", \"a\"] as const, [\"x-ID\", \"2\"] as const, [\"X-Ids\", \"3\"] as const, [\"Été\", \"4\"] as const, [\"\", \"5\"] as const];
    const names = [\"x-id\", \"X-ID\", \"server\", \"x-ids\", \"x-i\", \"missing\", \"été\", \"Été\", \"\"];
    forEach(names, (n) => {
        print(`${n}=${http.headerOf(hs, n) ?? \"-\"}`);
    });
    return 0;
}
";
    let want = "x-id=2\nX-ID=2\nserver=a\nx-ids=3\nx-i=-\nmissing=-\nété=-\nÉté=4\n=5\n";
    assert_eq!(interp_ok(src, &[]), want);
    let bin = compile(src, "header_of_by_bytes");
    let r = run_bin(&bin, &[]);
    assert_eq!((r.code, r.stdout.as_str()), (0, want), "{}", r.stderr);
}

/// D402: `httpDate`, its fields of two digits written by their digits:
/// the example of RFC 9110, the epoch, an instant before it, a leap day,
/// fields of one digit, the first and the last instants (the dates of
/// Python's `datetime`); the interpreter and compiled.
#[test]
fn http_dates_by_their_digits() {
    let src = "import * as http from \"http\";

action main(args: string[k]): i32 {
    const ins = [784111777000000000, 0, -1, 951786123000000000, -9223372036854775807 - 1, 9223372036854775807, 1767258307000000000];
    print(join(map(ins, http.httpDate), \"\\n\"));
    return 0;
}
";
    let want = "Sun, 06 Nov 1994 08:49:37 GMT\nThu, 01 Jan 1970 00:00:00 GMT\nWed, 31 Dec 1969 23:59:59 GMT\nTue, 29 Feb 2000 01:02:03 GMT\nTue, 21 Sep 1677 00:12:43 GMT\nFri, 11 Apr 2262 23:47:16 GMT\nThu, 01 Jan 2026 09:05:07 GMT\n";
    assert_eq!(interp_ok(src, &[]), want);
    let bin = compile(src, "http_dates");
    let r = run_bin(&bin, &[]);
    assert_eq!((r.code, r.stdout.as_str()), (0, want), "{}", r.stderr);
}

/// D451: `text` of every body of a byte `a`, a lead byte from 0x80 to 0xFF
/// and three bytes at the edges of the ranges of continuations (0x7F,
/// 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0): the text when Rust's
/// `from_utf8` takes the bytes, else each byte from 0x80 a `?` (the check
/// of the module refused overlong forms, surrogates and characters above
/// U+10FFFF that it took before, and `stringOf` panicked on them);
/// compiled and interpreted.
#[test]
fn text_of_bodies_at_the_edges_of_utf8() {
    let src = "import * as http from \"http\";

action main(args: string[k]): i32 {
    const edges = [0x7Fu8, 0x80u8, 0x8Fu8, 0x90u8, 0x9Fu8, 0xA0u8, 0xBFu8, 0xC0u8];
    const hs = [[\"Server\", \"isc\"] as const];
    print(join(map(iota(128 * 512), (i) => {
        const b = [0x61u8, u8(0x80 + i / 512), edges[(i / 64) % 8], edges[(i / 8) % 8], edges[i % 8]];
        const r: http.Response = { status: 200, headers: hs, body: b };
        return http.text(r);
    }), \"\\n\"));
    return 0;
}
";
    let edges = [0x7Fu8, 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0];
    let mut want = String::new();
    for i in 0..128 * 512 {
        let b = [0x61u8, (0x80 + i / 512) as u8, edges[(i / 64) % 8], edges[(i / 8) % 8], edges[i % 8]];
        match std::str::from_utf8(&b) {
            Ok(t) => want.push_str(t),
            Err(_) => want.extend(b.iter().map(|&x| if x >= 0x80 { '?' } else { x as char })),
        }
        want.push('\n');
    }
    let r = run_bin(&compile(src, "text_edges"), &[]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(r.stdout == want, "compiled: the first line that differs: {:?}", r.stdout.lines().zip(want.lines()).find(|(a, b)| a != b));
    let got = interp_ok(src, &[]);
    assert!(got == want, "interpreter: the first line that differs: {:?}", got.lines().zip(want.lines()).find(|(a, b)| a != b));
}

/// D461: `httpDate`, its fields of two digits from the table of pairs and
/// its day of the week from the days since 1970 (not from the date), on
/// 20000 instants over the whole range of `i64`, none past it (before 1970
/// too: every day of the week, every month, leap days), against a
/// reference written here (the days to a date of Howard Hinnant's
/// `civil_from_days`); compiled and interpreted.
#[test]
fn http_dates_against_a_reference() {
    let src = "import * as http from \"http\";

action main(args: string[k]): i32 {
    print(join(map(iota(20000), (k) => http.httpDate((k - 10000) * 922337203685477 + k * k * 12345)), \"\\n\"));
    return 0;
}
";
    let days = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut want = String::new();
    for k in 0..20000i64 {
        let i = (k - 10000) * 922337203685477 + k * k * 12345;
        let n = i.div_euclid(86_400_000_000_000);
        let s = i.rem_euclid(86_400_000_000_000) / 1_000_000_000;
        let z = n + 719468;
        let era = z.div_euclid(146097);
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + (m <= 2) as i64;
        want.push_str(&format!("{}, {:02} {} {} {:02}:{:02}:{:02} GMT\n", days[n.rem_euclid(7) as usize], d, months[(m - 1) as usize], y, s / 3600, s / 60 % 60, s % 60));
    }
    let r = run_bin(&compile(src, "http_dates_reference"), &[]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(r.stdout == want, "compiled: {:?}", r.stdout.lines().zip(want.lines()).find(|(a, b)| a != b));
    let got = interp_ok(src, &[]);
    assert!(got == want, "interpreter: {:?}", got.lines().zip(want.lines()).find(|(a, b)| a != b));
}

/// D472: `parseUrl` tells its scheme by its bytes in any case and keeps the
/// literal `http` or `https`: schemes in mixed cases, near ones that are
/// not (`httpx`, `htt`, `httpss`, `h`, empty, a colon without its slashes);
/// the texts of the version before it (written here), the interpreter and
/// compiled.
#[test]
fn url_schemes_in_any_case() {
    let src = "import * as http from \"http\";\n\naction main(args: string[k]): i32 {\n    const us = [\"HTTP://H\", \"HtTpS://h:8443/p\", \"httpx://h\", \"htt://h\", \"httpss://h\", \"h://h\", \"://h\", \"Https://h?q\", \"hTTp://[::1]/\", \"HTTPs://H:1/x\", \"http://a.b:8080/x?y\", \"https://h\", \"ftp://x\", \"HTTP:/h\", \"http//h\"];\n    print(join(map(us, (u) => match (http.parseUrl(u)) {\n        Ok(x) => {\n            const [scheme, host, port, target] = x;\n            return `${u} -> ${scheme} ${host} ${port} ${target}`;\n        },\n        Err(e) => `${u} -> ${http.message(e)}`,\n    }), \"\\n\"));\n    return 0;\n}\n";
    let want = "HTTP://H -> http H 80 /\nHtTpS://h:8443/p -> https h 8443 /p\nhttpx://h -> bad url: httpx://h\nhtt://h -> bad url: htt://h\nhttpss://h -> bad url: httpss://h\nh://h -> bad url: h://h\n://h -> bad url: ://h\nHttps://h?q -> https h 443 /?q\nhTTp://[::1]/ -> http ::1 80 /\nHTTPs://H:1/x -> https H 1 /x\nhttp://a.b:8080/x?y -> http a.b 8080 /x?y\nhttps://h -> https h 443 /\nftp://x -> bad url: ftp://x\nHTTP:/h -> bad url: HTTP:/h\nhttp//h -> bad url: http//h\n";
    assert_eq!(interp_ok(src, &[]), want);
    let r = run_bin(&compile(src, "url_schemes"), &[]);
    assert_eq!((r.code, r.stdout.as_str()), (0, want), "{}", r.stderr);
}

/// D767: the first request of a server, sent the instant its port answers,
/// is answered. `http.serve` found its port free by a listener of its own,
/// closed before its loops took theirs: a connection that came in between
/// was reset (0.10.0: 4 to 8 starts of 100, the room for the descriptors
/// asked while it listened; one of 300 to 500 before). The port is now
/// found free by a socket that never listens (`sysPortFree`).
#[test]
fn the_first_request_of_a_server_is_never_reset() {
    use std::io::{Read, Write};
    struct Stop(std::process::Child);
    impl Drop for Stop {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let src = format!(
        r#"import * as http from "http";

function hello(r: http.Request): http.Response {{
    return http.textResponse(200, `hello ${{r.query}}`);
}}

action main(args: string[k]): i32 {{
    return match (http.serve({port}, hello)) {{
        Ok(_) => 0,
        Err(e) => 1,
    }};
}}
"#
    );
    let bin = compile(&src, "std_http_first_request");
    for start in 0..100 {
        let _server = Stop(std::process::Command::new(&bin).stdout(std::process::Stdio::null()).spawn().unwrap());
        let begun = std::time::Instant::now();
        let mut s = loop {
            match std::net::TcpStream::connect(("127.0.0.1", port)) {
                Ok(s) => break s,
                Err(e) => {
                    assert!(begun.elapsed() < std::time::Duration::from_secs(60), "start {}: no listener: {}", start, e);
                    std::thread::sleep(std::time::Duration::from_micros(200));
                }
            }
        };
        s.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
        let sent = s.write_all(b"GET /?world HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        let mut reply = String::new();
        let read = s.read_to_string(&mut reply);
        assert!(sent.is_ok() && read.is_ok() && reply.starts_with("HTTP/1.1 200 OK") && reply.ends_with("hello world"), "start {}: sent {:?}, read {:?}, reply {:?}", start, sent, read, reply);
    }
}
