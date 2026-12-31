use std::ffi::c_int;

#[cfg(target_os = "linux")]
#[path = "queue_linux.rs"]
mod platform;
#[cfg(target_os = "freebsd")]
#[path = "queue_freebsd.rs"]
mod platform;

#[cfg(target_os = "freebsd")]
pub use platform::watch_process;
pub use platform::{create, rearm, remove, update, wait};

pub const READ: u32 = 0x0001;
pub const WRITE: u32 = 0x0004;
pub const ERROR: u32 = 0x0008;
pub const HANGUP: u32 = 0x0010;
pub const READ_END: u32 = 0x2000;
pub const ONCE: u32 = 1 << 30;
pub const EDGE: u32 = 1 << 31;

#[repr(C)]
#[cfg_attr(all(target_os = "linux", target_arch = "x86_64"), repr(packed))]
#[derive(Clone, Copy, Default)]
pub struct Event {
    pub what: u32,
    pub id: u64,
}

pub fn wait_ms(queue: c_int, events: &mut [Event], milliseconds: c_int) -> i32 {
    let timeout = (milliseconds >= 0).then(|| milliseconds as u64 * 1_000_000);
    wait(queue, events, timeout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;

    #[test]
    fn readiness_can_be_rearmed_and_removed() {
        let (mut reader, mut writer) = UnixStream::pair().unwrap();
        let queue = create();
        assert!(queue >= 0);
        let _owned = unsafe { OwnedFd::from_raw_fd(queue) };
        let fd = reader.as_raw_fd();
        let id = (1 << 63) | 42;
        let mut events = [Event::default(); 2];
        assert_eq!(
            update(
                queue,
                fd,
                Event {
                    what: READ | ONCE,
                    id
                }
            ),
            0
        );
        assert_eq!(wait(queue, &mut events, Some(0)), 0);
        writer.write_all(b"ab").unwrap();
        assert_eq!(wait(queue, &mut events, Some(1_000_000_000)), 1);
        let delivered = events[0].id;
        assert_eq!(delivered, id);
        assert_eq!(events[0].what & READ, READ);
        assert_eq!(wait(queue, &mut events, Some(0)), 0);

        assert_eq!(
            update(
                queue,
                fd,
                Event {
                    what: READ | ONCE,
                    id
                }
            ),
            0
        );
        assert_eq!(wait(queue, &mut events, Some(0)), 1);
        assert_eq!(remove(queue, fd), 0);
        assert_eq!(wait(queue, &mut events, Some(0)), 0);
        reader.read_exact(&mut [0; 2]).unwrap();
        assert_eq!(
            update(
                queue,
                fd,
                Event {
                    what: READ | READ_END,
                    id
                }
            ),
            0
        );
        drop(writer);
        assert_eq!(wait(queue, &mut events, Some(1_000_000_000)), 1);
        assert_ne!(events[0].what & (READ_END | HANGUP), 0);
    }

    #[test]
    fn a_hangup_watch_ignores_data() {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        let queue = create();
        assert!(queue >= 0);
        let _owned = unsafe { OwnedFd::from_raw_fd(queue) };
        let mut events = [Event::default(); 1];
        assert_eq!(
            update(queue, reader.as_raw_fd(), Event { what: 0, id: 8 }),
            0
        );
        writer.write_all(b"x").unwrap();
        assert_eq!(wait(queue, &mut events, Some(0)), 0);
        drop(writer);
        assert_eq!(wait(queue, &mut events, Some(1_000_000_000)), 1);
        assert_ne!(events[0].what & HANGUP, 0);
    }

    #[cfg(target_os = "freebsd")]
    #[test]
    fn a_process_exit_is_visible_to_a_second_queue() {
        use std::process::{Command, Stdio};

        let mut child = Command::new("/bin/sh")
            .args(["-c", "read line"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let process = create();
        let queue = create();
        assert!(process >= 0 && queue >= 0);
        let _owned_process = unsafe { OwnedFd::from_raw_fd(process) };
        let _owned_queue = unsafe { OwnedFd::from_raw_fd(queue) };
        assert_eq!(watch_process(process, child.id() as i32), 0);
        assert_eq!(update(queue, process, Event { what: READ, id: 7 }), 0);
        let mut events = [Event::default(); 1];
        assert_eq!(wait(queue, &mut events, Some(0)), 0);
        child.stdin.take().unwrap().write_all(b"exit\n").unwrap();
        let ready = wait(queue, &mut events, Some(1_000_000_000));
        child.wait().unwrap();
        assert_eq!(ready, 1);
        assert_eq!(events[0].id, 7);
    }
}
