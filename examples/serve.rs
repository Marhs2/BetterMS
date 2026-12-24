//! 개발용: 창 없이 브라우저에서 화면을 확인한다. `cargo run --example serve [포트]` (0이면 빈 포트)
//! 로컬 파일을 읽는 API가 열리므로 127.0.0.1에만 묶는다.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

fn main() {
    let port = std::env::args().nth(1).unwrap_or("4173".into());
    let l = TcpListener::bind(format!("127.0.0.1:{port}")).expect("포트를 열 수 없습니다");
    println!("http://{}", l.local_addr().expect("주소가 있다"));
    for s in l.incoming().flatten() {
        std::thread::spawn(move || {
            let mut rd = BufReader::new(&s);
            let mut line = String::new();
            rd.read_line(&mut line).ok()?;
            let path = line.split(' ').nth(1)?.to_string();
            let mut len = 0;
            loop {
                let mut h = String::new();
                rd.read_line(&mut h).ok()?;
                if h.trim().is_empty() {
                    break;
                }
                if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().ok()?;
                }
            }
            let mut body = vec![0; len];
            rd.read_exact(&mut body).ok()?;
            let mut r = betterms::handle(&path, &body);
            // 화면 파일은 디스크의 것을 준다. 고치고 새로 고치기만 하면 보인다.
            let name = path.split('?').next().unwrap_or("").trim_start_matches('/');
            let file = format!("{}/ui/{}", env!("CARGO_MANIFEST_DIR"), if name.is_empty() { "index.html" } else { name });
            if r.status == 200 && !name.starts_with("api/") && !name.starts_with("m/") {
                r.body = std::fs::read(file).unwrap_or(r.body);
            }
            let csp = if r.csp.is_empty() { String::new() } else { format!("Content-Security-Policy: {}\r\n", r.csp) };
            write!(&s, "HTTP/1.1 {} -\r\nContent-Type: {}\r\nContent-Length: {}\r\n{csp}Connection: close\r\n\r\n", r.status, r.mime, r.body.len()).ok()?;
            (&s).write_all(&r.body).ok()
        });
    }
}
