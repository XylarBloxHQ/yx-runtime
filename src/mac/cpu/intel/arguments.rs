use std::ffi::c_int;

use crate::mac::objc::Id;
use crate::util::*;

pub struct VarArgs(usize);

impl VarArgs {
    pub fn from_list(list: usize) -> VarArgs {
        VarArgs(list)
    }

    unsafe fn stack(&self, size: usize, align: usize) -> usize {
        let a = (read_at::<usize>(self.0 + 8) + align - 1) & !(align - 1);
        write_at(self.0 + 8, a + size);
        a
    }

    pub unsafe fn int(&self) -> usize {
        let o: u32 = read_at(self.0);
        if o < 48 {
            write_at(self.0, o + 8);
            read_at(read_at::<usize>(self.0 + 16) + o as usize)
        } else {
            read_at(self.stack(8, 8))
        }
    }

    pub unsafe fn float(&self) -> f64 {
        let o: u32 = read_at(self.0 + 4);
        if o < 176 {
            write_at(self.0 + 4, o + 16);
            read_at(read_at::<usize>(self.0 + 16) + o as usize)
        } else {
            read_at(self.stack(8, 8))
        }
    }

    pub unsafe fn long(&self) -> f64 {
        super::long::next_as_f64(self.stack(16, 16))
    }

    pub unsafe fn objects(&self, first: Id) -> Vec<Id> {
        let mut list = vec![];
        let mut o = first;
        while o != 0 {
            list.push(o);
            o = self.int();
        }
        list
    }
}

macro_rules! variadic_function {
    (
        $visible:vis fn $name:ident, $with_list:ident (
            $($argument:ident: $type:ty),* ; $list:ident
        ) $(-> $result:ty)? $body:block
    ) => {
        #[allow(unused_variables)]
        $visible unsafe extern "C" fn $name($($argument: $type),*, mut $list: ...) $(-> $result)? {
            let $list = $crate::mac::cpu::arguments::VarArgs::from_list(
                &mut $list as *mut _ as usize,
            );
            $body
        }
    };
}
pub(crate) use variadic_function;

pub unsafe fn printing(
    format: *const u8,
    list: usize,
    print: impl FnOnce(*const u8, usize) -> c_int,
) -> c_int {
    print(format, list)
}

pub unsafe fn reading(
    format: *const u8,
    list: usize,
    read: impl FnOnce(*const u8, usize) -> c_int,
) -> c_int {
    read(format, list)
}
