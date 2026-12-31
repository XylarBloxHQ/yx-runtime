use std::ffi::c_void;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use crate::sys::*;

pub struct Wire {
    sock: UnixStream,
    out: Vec<u8>,
    fds: Vec<i32>,
    next: u32,
    free: Vec<u32>,
}

#[derive(Default)]
pub struct Globals {
    pub compositor: u32,
    pub shm: u32,
    pub seat: u32,
    pub window_manager: u32,
    pub deco: u32,
    pub shapes: u32,
    pub pointer: u32,
    pub keyboard: u32,
    pub shape_dev: u32,
    pub output: u32,
    pub locks: u32,
    pub rels: u32,
    pub rel: u32,
}

pub struct Buffer {
    pub id: u32,
    map: usize,
    len: usize,
    pub busy: bool,
    w: i32,
    h: i32,
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            munmap(self.map as *mut c_void, self.len);
        }
    }
}

#[derive(Default)]
pub struct Surface {
    pub surface: u32,
    pub xdg: u32,
    pub top: u32,
    pub ready: bool,
    pub pending: bool,
    pub frame: u32,
    buffers: Vec<Buffer>,
}

pub enum Arg<'a> {
    U(u32),
    S(&'a str),
    Fd(i32),
}

use Arg::*;

impl Wire {
    pub fn connect() -> io::Result<Wire> {
        let d = std::env::var("WAYLAND_DISPLAY").unwrap_or("wayland-0".into());
        let path = if d.starts_with('/') {
            PathBuf::from(d)
        } else {
            PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_default()).join(d)
        };
        Ok(Wire {
            sock: UnixStream::connect(path)?,
            out: vec![],
            fds: vec![],
            next: 1,
            free: vec![],
        })
    }

    pub fn socket_fd(&self) -> i32 {
        self.sock.as_raw_fd()
    }

    pub fn new_id(&mut self) -> u32 {
        self.free.pop().unwrap_or_else(|| {
            self.next += 1;
            self.next
        })
    }

    pub fn freed(&mut self, id: u32) {
        self.free.push(id)
    }

    pub fn req(&mut self, obj: u32, op: u32, args: &[Arg]) {
        let at = self.out.len();
        self.out.extend(obj.to_ne_bytes());
        self.out.extend([0; 4]);
        for x in args {
            match x {
                U(v) => self.out.extend(v.to_ne_bytes()),
                S(text) => {
                    self.out.extend((text.len() as u32 + 1).to_ne_bytes());
                    self.out.extend(text.as_bytes());
                    self.out.push(0);
                    while self.out.len() % 4 != 0 {
                        self.out.push(0);
                    }
                }
                Fd(f) => self.fds.push(*f),
            }
        }
        let n = (self.out.len() - at) as u32;
        self.out[at + 4..at + 8].copy_from_slice(&(n << 16 | op).to_ne_bytes());
    }

    pub fn flush(&mut self) {
        let mut d = 0;
        while d < self.out.len() {
            let iov = [self.out[d..].as_ptr() as usize, self.out.len() - d];
            let mut ctl = [0u64; 16];
            let fds = self.fds.len().min(20);
            let mut header = MsgHdr {
                name: 0,
                namelen: 0,
                iov: &iov,
                iovlen: 1,
                ctl: std::ptr::null_mut(),
                ctllen: 0,
                flags: 0,
            };
            if fds > 0 {
                ctl[0] = 16 + fds as u64 * 4;
                ctl[1] = 1 | 1 << 32;
                for (i, f) in self.fds.iter().take(fds).enumerate() {
                    unsafe {
                        (ctl.as_mut_ptr().add(2) as *mut i32).add(i).write(*f);
                    }
                }
                header.ctl = ctl.as_mut_ptr() as *mut c_void;
                header.ctllen = (16 + fds * 4 + 7) & !7;
            }
            let result = unsafe { sendmsg(self.socket_fd(), &header, 0x4000) };
            if result <= 0 {
                break;
            }
            d += result as usize;
            for f in self.fds.drain(..fds) {
                unsafe {
                    close(f);
                }
            }
        }
        self.out.clear();
    }

    pub fn bind(&mut self, reg: u32, name: u32, iface: &str, ver: u32) -> u32 {
        let id = self.new_id();
        self.req(reg, 0, &[U(name), S(iface), U(ver), U(id)]);
        id
    }

    pub fn open(&mut self, globals: &Globals, title: &str) -> Surface {
        let (s, x, t) = (self.new_id(), self.new_id(), self.new_id());
        self.req(globals.compositor, 0, &[U(s)]);
        self.req(globals.window_manager, 2, &[U(x), U(s)]);
        self.req(x, 1, &[U(t)]);
        self.req(t, 2, &[S(title)]);
        self.req(t, 3, &[S("yx")]);
        if globals.deco != 0 {
            let d = self.new_id();
            self.req(globals.deco, 1, &[U(d), U(t)]);
            self.req(d, 1, &[U(2)]);
        }
        self.req(s, 6, &[]);
        self.flush();
        Surface {
            surface: s,
            xdg: x,
            top: t,
            ..Default::default()
        }
    }

    pub fn close_window(&mut self, surface: &Surface) {
        for b in &surface.buffers {
            self.req(b.id, 0, &[]);
        }
        if surface.top != 0 {
            self.req(surface.top, 0, &[]);
            self.req(surface.xdg, 0, &[]);
            self.req(surface.surface, 0, &[]);
        }
        self.flush();
    }

    pub fn show(&mut self, globals: &Globals, surface: &mut Surface, px: &[u32], w: i32, h: i32) {
        if surface.surface == 0 || w <= 0 || h <= 0 {
            return;
        }
        if !surface.ready {
            surface.pending = true;
            return;
        }
        for buffer in surface
            .buffers
            .extract_if(.., |b| !b.busy && (b.w, b.h) != (w, h))
        {
            self.req(buffer.id, 0, &[]);
        }
        let i = match surface.buffers.iter().position(|b| !b.busy) {
            Some(i) => i,
            None if surface.buffers.len() >= 4 => {
                surface.pending = true;
                return;
            }
            None => {
                let len = (w * h * 4) as usize;
                let map = unsafe {
                    let fd = memfd_create(c"fallen".as_ptr(), 1);
                    ftruncate(fd, len as i64);
                    let pointer = mmap(std::ptr::null_mut(), len, PROT_RW, 1, fd, 0);
                    if pointer == MAP_FAILED {
                        close(fd);
                        return;
                    }
                    let (p, b) = (self.new_id(), self.new_id());
                    self.req(globals.shm, 0, &[U(p), Fd(fd), U(len as u32)]);
                    self.req(
                        p,
                        0,
                        &[U(b), U(0), U(w as u32), U(h as u32), U(w as u32 * 4), U(1)],
                    );
                    self.req(p, 1, &[]);
                    (pointer as usize, b)
                };
                surface.buffers.push(Buffer {
                    id: map.1,
                    map: map.0,
                    len,
                    busy: false,
                    w,
                    h,
                });
                surface.buffers.len() - 1
            }
        };
        let buffer = &mut surface.buffers[i];
        unsafe {
            std::ptr::copy_nonoverlapping(px.as_ptr(), buffer.map as *mut u32, (w * h) as usize);
        }
        buffer.busy = true;
        surface.pending = false;
        let id = buffer.id;
        self.req(surface.surface, 1, &[U(id), U(0), U(0)]);
        self.req(surface.surface, 9, &[U(0), U(0), U(w as u32), U(h as u32)]);
        self.req(surface.surface, 6, &[]);
        self.flush();
    }
}

impl Surface {
    pub fn release(&mut self, id: u32) -> bool {
        self.buffers
            .iter_mut()
            .find(|b| b.id == id)
            .map(|b| b.busy = false)
            .is_some()
    }
}

pub struct Reader {
    fd: i32,
    buf: Vec<u8>,
}

impl Reader {
    pub fn new(fd: i32) -> Reader {
        Reader { fd, buf: vec![] }
    }

    pub fn next(&mut self) -> Option<(u32, u32, Vec<u32>)> {
        loop {
            if self.buf.len() >= 8 {
                let u = |i: usize| u32::from_ne_bytes(self.buf[i..i + 4].try_into().unwrap());
                let n = (u(4) >> 16) as usize;
                if n >= 8 && self.buf.len() >= n {
                    let r = (u(0), u(4) & 0xffff, (8..n).step_by(4).map(u).collect());
                    self.buf.drain(..n);
                    return Some(r);
                }
            }
            let mut b = [0u8; 4096];
            let iov = [b.as_mut_ptr() as usize, b.len()];
            let mut ctl = [0u64; 16];
            let mut header = MsgHdr {
                name: 0,
                namelen: 0,
                iov: &iov,
                iovlen: 1,
                ctl: ctl.as_mut_ptr() as *mut c_void,
                ctllen: 128,
                flags: 0,
            };
            let result = unsafe { recvmsg(self.fd, &mut header, 0x4000_0000) };
            if result <= 0 {
                if result < 0 && errno() == 4 {
                    continue;
                }
                return None;
            }
            if header.ctllen >= 20 {
                for i in 0..(ctl[0] as usize - 16) / 4 {
                    unsafe {
                        close((ctl.as_ptr().add(2) as *const i32).add(i).read());
                    }
                }
            }
            self.buf.extend_from_slice(&b[..result as usize]);
        }
    }
}

pub fn text(a: &[u32]) -> String {
    let n = a[0] as usize;
    let b: Vec<u8> = a[1..].iter().flat_map(|v| v.to_ne_bytes()).collect();
    String::from_utf8_lossy(&b[..n.saturating_sub(1).min(b.len())]).into()
}
