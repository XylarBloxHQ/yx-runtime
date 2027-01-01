use std::sync::Arc;

use super::pipeline::{Work, NEVER};
use super::*;

const FEWEST_PROCESSORS: usize = 4;
const FIRST_ROOM: usize = 1 << 10;
const KEPT_ANYWAY: usize = 1 << 17;

pub fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| match std::env::var("YX_TAPE").as_deref() {
        Ok("on") => true,
        Ok("off") => false,
        _ => std::thread::available_parallelism().is_ok_and(|n| n.get() >= FEWEST_PROCESSORS),
    })
}

pub struct Real {
    pool: Handle,
    buffers: Vec<usize>,
    used: usize,
}

impl Real {
    pub unsafe fn new() -> *mut Real {
        let mut pool = 0;
        vk::CreateCommandPool(
            gpu().dev,
            &vk::CommandPoolCreateInfo {
                flags: 1,
                ..Default::default()
            },
            0,
            &mut pool,
        );
        Box::into_raw(Box::new(Real {
            pool,
            buffers: vec![],
            used: 0,
        }))
    }

    pub unsafe fn begin(&mut self) -> usize {
        if self.used == self.buffers.len() {
            let mut more = [0; 4];
            let error = vk::AllocateCommandBuffers(
                gpu().dev,
                &vk::CommandBufferAllocateInfo {
                    pool: self.pool,
                    count: more.len() as u32,
                    ..Default::default()
                },
                more.as_mut_ptr(),
            );
            assert!(error == 0, "no command buffers from the driver ({error})");
            self.buffers.extend(more);
        }
        let commands = self.buffers[self.used];
        self.used += 1;
        vk::BeginCommandBuffer(
            commands,
            &vk::CommandBufferBeginInfo {
                flags: 1,
                ..Default::default()
            },
        );
        commands
    }

    pub unsafe fn begin_with_heaps(&mut self) -> usize {
        let commands = self.begin();
        let heaps = &gpu().heaps;
        if let Some(classic) = &heaps.classic {
            classic.bind(commands);
            return commands;
        }
        vk::CmdBindResourceHeapEXT(commands, &heaps.info[0]);
        vk::CmdBindSamplerHeapEXT(commands, &heaps.info[1]);
        commands
    }

    pub unsafe fn reset(&mut self) {
        if self.used > 0 {
            vk::ResetCommandPool(gpu().dev, self.pool, 0);
        }
        self.used = 0;
    }
}

pub struct Tape {
    words: Vec<u64>,
    later: Vec<Arc<Work>>,
    real: *mut Real,
    played: usize,
    heaps: bool,
    ended: bool,
    may_miss: bool,
}

const MARK: usize = 1;

#[inline(always)]
unsafe fn tape<'a>(commands: usize) -> Option<&'a mut Tape> {
    if commands & MARK != 0 {
        Some(&mut *((commands & !MARK) as *mut Tape))
    } else {
        None
    }
}

struct Reader(*const u64);

impl Reader {
    #[inline(always)]
    unsafe fn take<T: Copy>(&mut self) -> T {
        *self.list::<T>(1)
    }

    #[inline(always)]
    unsafe fn list<T>(&mut self, count: usize) -> *const T {
        let list = self.0 as *const T;
        self.0 = self.0.add((count * size_of::<T>()).div_ceil(8));
        list
    }
}

#[inline(always)]
fn part<T>(from: *const T, count: usize) -> (*const u8, usize) {
    (from as *const u8, count * size_of::<T>())
}

impl Tape {
    pub fn new(real: *mut Real) -> *mut Tape {
        Box::into_raw(Box::new(Tape {
            words: Vec::with_capacity(FIRST_ROOM),
            later: vec![],
            real,
            played: 0,
            heaps: false,
            ended: false,
            may_miss: false,
        }))
    }

    pub fn start(&mut self, heaps: bool) -> usize {
        self.heaps = heaps;
        self as *mut Tape as usize | MARK
    }

    pub fn reset(&mut self) {
        let used = self.words.len();
        self.words.clear();
        self.words.shrink_to(used.max(KEPT_ANYWAY));
        self.later.clear();
        self.played = 0;
        self.ended = false;
        self.may_miss = false;
    }

    #[inline(always)]
    unsafe fn room(&mut self, words: usize) -> *mut u64 {
        let at = self.words.len();
        if self.words.capacity() - at < words {
            self.words.reserve(words);
        }
        self.words.set_len(at + words);
        self.words.as_mut_ptr().add(at)
    }

    #[inline(always)]
    unsafe fn write<T: Copy>(&mut self, command: Command, value: T) {
        self.write_with(command, value, []);
    }

    #[inline(always)]
    unsafe fn write_with<T: Copy, const N: usize>(
        &mut self,
        command: Command,
        value: T,
        parts: [(*const u8, usize); N],
    ) {
        let own = size_of::<T>().div_ceil(8);
        let more: usize = parts.iter().map(|part| part.1.div_ceil(8)).sum();
        let mut at = self.room(1 + own + more);
        *at = command as u64 | ((own + more) as u64) << 32;
        at = at.add(1);
        (at as *mut T).write(value);
        at = at.add(own);
        for (from, bytes) in parts {
            std::ptr::copy_nonoverlapping(from, at as *mut u8, bytes);
            at = at.add(bytes.div_ceil(8));
        }
    }

    unsafe fn play(&mut self) -> usize {
        if self.played != 0 {
            return self.played;
        }
        let commands = if self.heaps {
            (*self.real).begin_with_heaps()
        } else {
            (*self.real).begin()
        };
        let mut missing = false;
        let mut at = self.words.as_ptr();
        let end = at.add(self.words.len());
        while at < end {
            let head = *at;
            let command: Command = std::mem::transmute(head as u32);
            let mut reader = Reader(at.add(1));
            at = at.add(1 + (head >> 32) as usize);
            match command {
                Command::CmdDrawIndexed
                | Command::CmdDraw
                | Command::CmdDrawIndirect
                | Command::CmdDrawIndexedIndirect
                    if missing => {}
                Command::BindLater => {
                    let work = &self.later[reader.take::<u64>() as usize];
                    let pipeline = if self.may_miss {
                        work.ready_or_hurry()
                    } else {
                        work.wait()
                    };
                    missing = pipeline == 0 || pipeline == NEVER;
                    if !missing {
                        vk::CmdBindPipeline(commands, 0, pipeline);
                    }
                }
                Command::CmdBindPipeline => {
                    missing = false;
                    play_plain(command, commands, reader.0);
                }
                Command::SetViewports => {
                    let count: u64 = reader.take();
                    vk::CmdSetViewportWithCount(
                        commands,
                        count as u32,
                        reader.list(count as usize),
                    );
                }
                Command::SetScissors => {
                    let count: u64 = reader.take();
                    vk::CmdSetScissorWithCount(commands, count as u32, reader.list(count as usize));
                }
                Command::SetBlendColor => vk::CmdSetBlendConstants(commands, reader.list(4)),
                Command::BindVertexBuffers => {
                    let (first, count): (u32, u32) = reader.take();
                    let buffers = reader.list(count as usize);
                    let offsets = reader.list(count as usize);
                    vk::CmdBindVertexBuffers(commands, first, count, buffers, offsets);
                }
                Command::PushData => {
                    let (offset, size): (u32, u32) = reader.take();
                    let data = vk::HostAddressRangeEXT {
                        at: reader.0 as usize,
                        size: size as usize,
                    };
                    vk::CmdPushDataEXT(
                        commands,
                        &vk::PushDataInfoEXT {
                            offset,
                            data,
                            ..Default::default()
                        },
                    );
                }
                Command::PushConstants => {
                    let (layout, stages, offset, size): (Handle, u32, u32, u32) = reader.take();
                    let data = reader.list(size as usize / 4);
                    vk::CmdPushConstants(commands, layout, stages, offset, size, data);
                }
                Command::Barrier => {
                    let mut info: vk::DependencyInfo = reader.take();
                    info.memory = reader.list(info.memory_count as usize);
                    info.images = reader.list(info.image_count as usize);
                    vk::CmdPipelineBarrier2(commands, &info);
                }
                Command::BeginRendering => {
                    let mut info: vk::RenderingInfo = reader.take();
                    info.colors = reader.list(info.count as usize);
                    if !info.depth.is_null() {
                        info.depth = reader.list(1);
                    }
                    if !info.stencil.is_null() {
                        info.stencil = reader.list(1);
                    }
                    vk::CmdBeginRendering(commands, &info);
                }
                Command::CopyBuffer => {
                    let (from, to, count): (Handle, Handle, u32) = reader.take();
                    vk::CmdCopyBuffer(commands, from, to, count, reader.list(count as usize));
                }
                Command::CopyImage => {
                    let (from, from_layout, to, to_layout, count): Images = reader.take();
                    let list = reader.list(count as usize);
                    vk::CmdCopyImage(commands, from, from_layout, to, to_layout, count, list);
                }
                Command::BlitImage => {
                    let (from, from_layout, to, to_layout, filter): Images = reader.take();
                    let one = reader.list(1);
                    vk::CmdBlitImage(commands, from, from_layout, to, to_layout, 1, one, filter);
                }
                Command::CopyBufferToImage => {
                    let (from, to, layout, count): (Handle, Handle, u32, u32) = reader.take();
                    let list = reader.list(count as usize);
                    vk::CmdCopyBufferToImage(commands, from, to, layout, count, list);
                }
                Command::CopyImageToBuffer => {
                    let (from, to, layout, count): (Handle, Handle, u32, u32) = reader.take();
                    let list = reader.list(count as usize);
                    vk::CmdCopyImageToBuffer(commands, from, layout, to, count, list);
                }
                _ => play_plain(command, commands, reader.0),
            }
        }
        if self.ended {
            vk::EndCommandBuffer(commands);
        }
        self.played = commands;
        commands
    }
}

type Images = (Handle, u32, Handle, u32, u32);

macro_rules! plain_commands {
    ($($name:ident($($value:ident: $kind:ty),*);)*) => {
        #[repr(u32)]
        #[derive(Clone, Copy)]
        enum Command {
            $($name,)*
            BindLater,
            SetViewports,
            SetScissors,
            SetBlendColor,
            BindVertexBuffers,
            PushData,
            PushConstants,
            Barrier,
            BeginRendering,
            CopyBuffer,
            CopyImage,
            BlitImage,
            CopyBufferToImage,
            CopyImageToBuffer,
        }

        $(
            #[inline(always)]
            pub unsafe fn $name(commands: usize, $($value: $kind),*) {
                match tape(commands) {
                    Some(tape) => tape.write(Command::$name, ($($value,)*)),
                    None => vk::$name(commands, $($value),*),
                }
            }
        )*

        #[inline(always)]
        unsafe fn play_plain(command: Command, commands: usize, values: *const u64) {
            match command {
                $(
                    Command::$name => {
                        let ($($value,)*) = *(values as *const ($($kind,)*));
                        vk::$name(commands, $($value),*);
                    }
                )*
                _ => {}
            }
        }
    };
}

plain_commands! {
    CmdDrawIndexed(count: u32, instances: u32, first: u32, base: i32, first_instance: u32);
    CmdDraw(count: u32, instances: u32, first: u32, first_instance: u32);
    CmdDrawIndirect(buffer: Handle, at: u64, count: u32, stride: u32);
    CmdDrawIndexedIndirect(buffer: Handle, at: u64, count: u32, stride: u32);
    CmdBindPipeline(kind: u32, pipeline: Handle);
    CmdBindIndexBuffer(buffer: Handle, at: u64, kind: u32);
    CmdEndRendering();
    CmdDispatch(width: u32, height: u32, depth: u32);
    CmdDispatchIndirect(buffer: Handle, at: u64);
    CmdSetCullMode(mode: u32);
    CmdSetFrontFace(face: u32);
    CmdSetPrimitiveTopology(topology: u32);
    CmdSetPrimitiveRestartEnable(on: u32);
    CmdSetDepthTestEnable(on: u32);
    CmdSetDepthWriteEnable(on: u32);
    CmdSetDepthCompareOp(compare: u32);
    CmdSetStencilTestEnable(on: u32);
    CmdSetStencilOp(face: u32, fail: u32, pass: u32, depth_fail: u32, compare: u32);
    CmdSetStencilCompareMask(face: u32, mask: u32);
    CmdSetStencilWriteMask(face: u32, mask: u32);
    CmdSetStencilReference(face: u32, reference: u32);
    CmdSetDepthBiasEnable(on: u32);
    CmdSetDepthBias(constant: f32, clamp: f32, slope: f32);
    CmdSetPolygonModeEXT(mode: u32);
    CmdSetDepthClampEnableEXT(on: u32);
    CmdSetDepthClipEnableEXT(on: u32);
    CmdFillBuffer(buffer: Handle, at: u64, size: u64, value: u32);
    CmdBeginQuery(queries: Handle, number: u32, flags: u32);
    CmdEndQuery(queries: Handle, number: u32);
    CmdCopyQueryPoolResults(
        queries: Handle, first: u32, count: u32, buffer: Handle, at: u64, stride: u64, flags: u32
    );
}

pub unsafe fn bind_pipeline(commands: usize, work: &Arc<Work>, may_miss: bool) -> bool {
    let mut pipeline = work.ready();
    if pipeline == 0 {
        if let Some(tape) = tape(commands) {
            tape.later.push(work.clone());
            tape.write(Command::BindLater, tape.later.len() as u64 - 1);
            return true;
        }
        if may_miss {
            work.ready_or_hurry();
            return false;
        }
        pipeline = work.wait();
    }
    if pipeline == NEVER {
        return false;
    }
    CmdBindPipeline(commands, 0, pipeline);
    true
}

pub unsafe fn may_miss_draws(commands: usize) {
    if let Some(tape) = tape(commands) {
        tape.may_miss = true;
    }
}

pub fn is_tape(commands: usize) -> bool {
    commands & MARK != 0
}

pub unsafe fn end(commands: usize) {
    match tape(commands) {
        Some(tape) => tape.ended = true,
        None => {
            vk::EndCommandBuffer(commands);
        }
    }
}

pub unsafe fn play(commands: usize) -> usize {
    match tape(commands) {
        Some(tape) => tape.play(),
        None => commands,
    }
}

pub unsafe fn CmdSetViewportWithCount(commands: usize, count: u32, list: *const vk::Viewport) {
    match tape(commands) {
        Some(tape) => {
            let parts = [part(list, count as usize)];
            tape.write_with(Command::SetViewports, count as u64, parts)
        }
        None => vk::CmdSetViewportWithCount(commands, count, list),
    }
}

pub unsafe fn CmdSetScissorWithCount(commands: usize, count: u32, list: *const vk::Rect2D) {
    match tape(commands) {
        Some(tape) => {
            let parts = [part(list, count as usize)];
            tape.write_with(Command::SetScissors, count as u64, parts)
        }
        None => vk::CmdSetScissorWithCount(commands, count, list),
    }
}

pub unsafe fn CmdSetBlendConstants(commands: usize, color: *const f32) {
    match tape(commands) {
        Some(tape) => tape.write(Command::SetBlendColor, *(color as *const [f32; 4])),
        None => vk::CmdSetBlendConstants(commands, color),
    }
}

#[inline(always)]
pub unsafe fn CmdBindVertexBuffers(
    commands: usize,
    first: u32,
    count: u32,
    buffers: *const Handle,
    offsets: *const u64,
) {
    match tape(commands) {
        Some(tape) => {
            let parts = [part(buffers, count as usize), part(offsets, count as usize)];
            tape.write_with(Command::BindVertexBuffers, (first, count), parts)
        }
        None => vk::CmdBindVertexBuffers(commands, first, count, buffers, offsets),
    }
}

#[inline(always)]
pub unsafe fn CmdPushDataEXT(commands: usize, info: &vk::PushDataInfoEXT) {
    match tape(commands) {
        Some(tape) => {
            let value = (info.offset, info.data.size as u32);
            let parts = [part(info.data.at as *const u8, info.data.size)];
            tape.write_with(Command::PushData, value, parts)
        }
        None => vk::CmdPushDataEXT(commands, info),
    }
}

#[inline(always)]
pub unsafe fn CmdPushConstants(
    commands: usize,
    layout: Handle,
    stages: u32,
    offset: u32,
    size: u32,
    data: *const u32,
) {
    match tape(commands) {
        Some(tape) => {
            let value = (layout, stages, offset, size);
            let parts = [part(data, size as usize / 4)];
            tape.write_with(Command::PushConstants, value, parts)
        }
        None => vk::CmdPushConstants(commands, layout, stages, offset, size, data),
    }
}

pub unsafe fn CmdPipelineBarrier2(commands: usize, info: &vk::DependencyInfo) {
    match tape(commands) {
        Some(tape) => {
            let parts = [
                part(info.memory, info.memory_count as usize),
                part(info.images, info.image_count as usize),
            ];
            tape.write_with(Command::Barrier, *info, parts)
        }
        None => vk::CmdPipelineBarrier2(commands, info),
    }
}

pub unsafe fn CmdBeginRendering(commands: usize, info: &vk::RenderingInfo) {
    match tape(commands) {
        Some(tape) => {
            let parts = [
                part(info.colors, info.count as usize),
                part(info.depth, !info.depth.is_null() as usize),
                part(info.stencil, !info.stencil.is_null() as usize),
            ];
            tape.write_with(Command::BeginRendering, *info, parts)
        }
        None => vk::CmdBeginRendering(commands, info),
    }
}

pub unsafe fn CmdCopyBuffer(
    commands: usize,
    from: Handle,
    to: Handle,
    count: u32,
    list: *const vk::BufferCopy,
) {
    match tape(commands) {
        Some(tape) => {
            let parts = [part(list, count as usize)];
            tape.write_with(Command::CopyBuffer, (from, to, count), parts)
        }
        None => vk::CmdCopyBuffer(commands, from, to, count, list),
    }
}

pub unsafe fn CmdCopyImage(
    commands: usize,
    from: Handle,
    from_layout: u32,
    to: Handle,
    to_layout: u32,
    count: u32,
    list: *const vk::ImageCopy,
) {
    match tape(commands) {
        Some(tape) => {
            let value: Images = (from, from_layout, to, to_layout, count);
            tape.write_with(Command::CopyImage, value, [part(list, count as usize)])
        }
        None => vk::CmdCopyImage(commands, from, from_layout, to, to_layout, count, list),
    }
}

pub unsafe fn blit(
    commands: usize,
    from: Handle,
    from_layout: u32,
    to: Handle,
    to_layout: u32,
    blit: &vk::ImageBlit,
    filter: u32,
) {
    match tape(commands) {
        Some(tape) => {
            let value: Images = (from, from_layout, to, to_layout, filter);
            tape.write_with(Command::BlitImage, value, [part(blit, 1)])
        }
        None => vk::CmdBlitImage(commands, from, from_layout, to, to_layout, 1, blit, filter),
    }
}

pub unsafe fn CmdCopyBufferToImage(
    commands: usize,
    from: Handle,
    to: Handle,
    layout: u32,
    count: u32,
    list: *const vk::BufferImageCopy,
) {
    match tape(commands) {
        Some(tape) => {
            let value = (from, to, layout, count);
            tape.write_with(
                Command::CopyBufferToImage,
                value,
                [part(list, count as usize)],
            )
        }
        None => vk::CmdCopyBufferToImage(commands, from, to, layout, count, list),
    }
}

pub unsafe fn CmdCopyImageToBuffer(
    commands: usize,
    from: Handle,
    layout: u32,
    to: Handle,
    count: u32,
    list: *const vk::BufferImageCopy,
) {
    match tape(commands) {
        Some(tape) => {
            let value = (from, to, layout, count);
            tape.write_with(
                Command::CopyImageToBuffer,
                value,
                [part(list, count as usize)],
            )
        }
        None => vk::CmdCopyImageToBuffer(commands, from, layout, to, count, list),
    }
}
