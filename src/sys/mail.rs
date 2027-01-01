use std::ffi::{c_int, c_void};
use std::os::fd::{AsRawFd, BorrowedFd};

use super::{MsgHdr, FILES, FILES_OR_PEOPLE, PEOPLE};

const WORDS: usize = 160;
const HEAD: usize = 16;

pub struct Attachments([u64; WORDS]);

impl Attachments {
    pub const ROOM: usize = WORDS * 8;

    pub fn none() -> Attachments {
        Attachments([0; WORDS])
    }

    pub fn of(files: &[c_int]) -> Attachments {
        let mut words = [0; WORDS];
        let size = HEAD + files.len() * 4;
        let place = words.as_mut_ptr() as usize;
        unsafe {
            crate::util::write_at(place, size);
            crate::util::write_at(place + HEAD - 8 - Self::GAP, [FILES_OR_PEOPLE, FILES]);
            let to = (place + HEAD) as *mut c_int;
            std::ptr::copy_nonoverlapping(files.as_ptr(), to, files.len());
        }
        Attachments(words)
    }

    const GAP: usize = if cfg!(target_os = "freebsd") { 4 } else { 0 };

    pub fn size_with(files: usize) -> usize {
        if files == 0 {
            0
        } else {
            HEAD + (files * 4).next_multiple_of(8)
        }
    }

    pub fn place(&mut self) -> *mut c_void {
        self.0.as_mut_ptr() as *mut c_void
    }

    pub fn read(&self, size: usize) -> (Vec<c_int>, Option<[u32; 3]>) {
        let (mut files, mut sender) = (vec![], None);
        let start = self.0.as_ptr() as usize;
        let mut at = 0;
        while at + HEAD <= size.min(Self::ROOM) {
            let place = start + at;
            let length = unsafe { crate::util::read_at::<u32>(place) } as usize;
            if length < HEAD {
                break;
            }
            let kind: [c_int; 2] = unsafe { crate::util::read_at(place + HEAD - 8 - Self::GAP) };
            if kind == [FILES_OR_PEOPLE, FILES] {
                let count = (length - HEAD) / 4;
                files.extend((0..count).map(|index| unsafe {
                    crate::util::read_at::<c_int>(place + HEAD + index * 4)
                }));
            } else if kind == [FILES_OR_PEOPLE, PEOPLE] {
                sender = Some(unsafe { super::sender_in(place + HEAD) });
            }
            at += length.next_multiple_of(8);
        }
        (files, sender)
    }
}

pub fn message(parts: &[[usize; 2]], attached: &mut Attachments, size: usize) -> MsgHdr {
    MsgHdr {
        name: 0,
        namelen: 0,
        iov: parts.as_ptr(),
        iovlen: parts.len() as _,
        ctl: if size == 0 {
            std::ptr::null_mut()
        } else {
            attached.place()
        },
        ctllen: size as _,
        flags: 0,
    }
}

pub fn process_behind(socket: &impl AsRawFd) -> Option<[u32; 3]> {
    let handle = unsafe { BorrowedFd::borrow_raw(socket.as_raw_fd()) };
    super::other_end_of(handle.as_raw_fd()).filter(|[process, ..]| *process > 0)
}
