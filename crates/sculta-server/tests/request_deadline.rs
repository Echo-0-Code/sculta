//! The 15 s request read deadline must hold against a client that keeps sending single bytes,
//! or a few such clients occupy every worker and the server stops answering.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn trickled_request_line_and_header_get_408() {
    let addr = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let _server = Server(
        Command::new(env!("CARGO_BIN_EXE_sculta-server"))
            .args(["--bind", &addr, "--workers", "2"])
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sculta-server"),
    );
    let connect = || {
        let start = Instant::now();
        loop {
            if let Ok(s) = TcpStream::connect(&addr) {
                return s;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "server did not start");
            thread::sleep(Duration::from_millis(50));
        }
    };

    let clients: Vec<_> = [&b"GET /health"[..], b"GET /health HTTP/1.1\r\nX-A: "]
        .into_iter()
        .map(|first| {
            let mut s = connect();
            s.write_all(first).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            thread::spawn(move || {
                let start = Instant::now();
                let mut reply = [0u8; 64];
                while start.elapsed() < Duration::from_secs(25) {
                    if let Ok(n) = s.read(&mut reply) {
                        return String::from_utf8_lossy(&reply[..n]).into_owned();
                    }
                    let _ = s.write_all(b"a");
                }
                "no reply in 25 s".to_string()
            })
        })
        .collect();
    for client in clients {
        let reply = client.join().unwrap();
        assert!(reply.starts_with("HTTP/1.1 408"), "{reply}");
    }
}
