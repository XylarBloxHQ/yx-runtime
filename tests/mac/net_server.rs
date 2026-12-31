use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::time::Duration;

pub static CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

pub fn start() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let p = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            CONNECTIONS.fetch_add(1, SeqCst);
            std::thread::spawn(move || {
                serve(c).ok();
            });
        }
    });
    p
}

fn serve(c: TcpStream) -> std::io::Result<()> {
    c.set_nodelay(true)?;
    let mut r = BufReader::new(c.try_clone()?);
    let mut w = c;
    loop {
        let mut head = String::new();
        loop {
            let n = head.len();
            if r.read_line(&mut head)? == 0 {
                return Ok(());
            }
            if &head[n..] == "\r\n" {
                break;
            }
        }
        let first = head.lines().next().unwrap_or("").to_string();
        let path = first.split(' ').nth(1).unwrap_or("/").to_string();
        let (path, arg) = path.split_once('?').unwrap_or((&path, ""));
        let num = |d: u64| arg.parse().unwrap_or(d);
        let get = |k: &str| {
            head.lines().find_map(|l| {
                l.split_once(": ")
                    .filter(|h| h.0.eq_ignore_ascii_case(k))
                    .map(|h| h.1.to_string())
            })
        };
        let mut body = vec![];
        if let Some(n) = get("content-length").and_then(|n| n.parse::<usize>().ok()) {
            body.resize(n, 0);
            r.read_exact(&mut body)?;
        } else if get("transfer-encoding").is_some() {
            loop {
                let mut l = String::new();
                r.read_line(&mut l)?;
                let n = usize::from_str_radix(l.trim(), 16).unwrap_or(0);
                let at = body.len();
                body.resize(at + n, 0);
                r.read_exact(&mut body[at..])?;
                r.read_line(&mut l)?;
                if n == 0 {
                    break;
                }
            }
        }
        let mut say = |code: u32, more: &str, b: &[u8]| -> std::io::Result<()> {
            w.write_all(
                format!(
                    "HTTP/1.1 {code} X\r\nContent-Length: {}\r\n{more}\r\n",
                    b.len()
                )
                .as_bytes(),
            )?;
            if !first.starts_with("HEAD") {
                w.write_all(b)?;
            }
            Ok(())
        };
        match path {
            "/hello" => say(
                200,
                "Content-Type: text/plain; charset=UTF-8\r\nx-small: yes\r\n",
                b"hello",
            )?,
            "/echo" => say(200, "", &[head.as_bytes(), &body].concat())?,
            "/big" => say(
                200,
                "",
                &(0..num(1 << 20))
                    .map(|i| (i % 251) as u8)
                    .collect::<Vec<_>>(),
            )?,
            "/slow" => {
                std::thread::sleep(Duration::from_millis(num(1000)));
                say(200, "", b"slow")?
            }
            "/to" => say(
                302,
                &format!("Location: {arg}\r\nSet-Cookie: hop=1; Path=/\r\n"),
                b"moved",
            )?,
            "/to303" => say(303, &format!("Location: {arg}\r\n"), b"")?,
            "/to307" => say(307, &format!("Location: {arg}\r\n"), b"")?,
            "/set" => say(
                200,
                "Set-Cookie: a=1; Path=/; Max-Age=1000\r\nSet-Cookie: b=2; Path=/; HttpOnly\r\n\
                 Set-Cookie: bad=1; Domain=example.com\r\nSet-Cookie: deep=1; Path=/deep\r\n",
                b"ok",
            )?,
            "/gzip" => say(
                200,
                "Content-Encoding: gzip\r\n",
                &[
                    31, 139, 8, 0, 0, 0, 0, 0, 2, 3, 203, 72, 205, 201, 201, 7, 0, 134, 166, 16,
                    54, 5, 0, 0, 0,
                ],
            )?,
            "/drop" => return Ok(()),
            "/status" => say(num(404) as u32, "", b"no")?,
            "/drip" => {
                w.write_all(b"HTTP/1.1 200 X\r\nTransfer-Encoding: chunked\r\n\r\n")?;
                for i in 0..num(5) {
                    w.write_all(format!("1\r\n{}\r\n", i % 10).as_bytes())?;
                    std::thread::sleep(Duration::from_millis(100));
                }
                w.write_all(b"0\r\n\r\n")?;
            }
            _ => say(404, "", b"not here")?,
        }
    }
}

#[allow(dead_code)]
fn main() {
    println!("{}", start());
    std::io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}
