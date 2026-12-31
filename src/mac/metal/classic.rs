use std::cell::Cell;
use std::collections::BTreeMap;

use super::track::GENERAL;
use super::*;

const ALL: u32 = 0x31;

pub struct Classic {
    pub layout: Handle,
    set: Handle,
    views: Mutex<Vec<(u32, Handle)>>,
}

pub const SAMPLERS: u32 = 2048;

impl Classic {
    pub unsafe fn new(dev: usize, max: u32) -> Option<Classic> {
        let bindings: [_; 5] = std::array::from_fn(|i| vk::DescriptorSetLayoutBinding {
            binding: i as u32,
            kind: if i == 4 { 0 } else { i as u32 + 2 },
            count: if i == 4 { SAMPLERS } else { max },
            stages: ALL,
            samplers: 0,
        });

        let flags = [7u32; 5];
        let info = vk::DescriptorSetLayoutBindingFlagsCreateInfo {
            count: 5,
            flags: flags.as_ptr(),
            ..Default::default()
        };
        let mut l = 0;
        if vk::CreateDescriptorSetLayout(
            dev,
            &vk::DescriptorSetLayoutCreateInfo {
                next: &raw const info as usize,
                flags: 2,
                count: 5,
                bindings: bindings.as_ptr(),
                ..Default::default()
            },
            0,
            &mut l,
        ) != 0
        {
            return None;
        }
        let sizes = bindings.map(|b| vk::DescriptorPoolSize {
            kind: b.kind,
            count: b.count,
        });
        let (mut pool, mut set, mut layout) = (0, 0, 0);
        if vk::CreateDescriptorPool(
            dev,
            &vk::DescriptorPoolCreateInfo {
                flags: 2,
                sets: 1,
                count: 5,
                sizes: sizes.as_ptr(),
                ..Default::default()
            },
            0,
            &mut pool,
        ) != 0
        {
            return None;
        }
        if vk::AllocateDescriptorSets(
            dev,
            &vk::DescriptorSetAllocateInfo {
                pool,
                count: 1,
                layouts: &l,
                ..Default::default()
            },
            &mut set,
        ) != 0
        {
            return None;
        }
        let range = vk::PushConstantRange {
            stages: ALL,
            offset: 0,
            size: 256,
        };
        (vk::CreatePipelineLayout(
            dev,
            &vk::PipelineLayoutCreateInfo {
                set_count: 1,
                sets: &l,
                range_count: 1,
                ranges: &range,
                ..Default::default()
            },
            0,
            &mut layout,
        ) == 0)
            .then(|| Classic {
                layout,
                set,
                views: Mutex::new(vec![(0, 0); max as usize]),
            })
    }

    pub unsafe fn bind(&self, c: usize) {
        for k in 0..2 {
            vk::CmdBindDescriptorSets(c, k, self.layout, 0, 1, &self.set, 0, std::ptr::null());
        }
    }

    #[inline(always)]
    pub unsafe fn push(&self, c: usize, at_: u32, size: u32, data: *const u32) {
        tape::CmdPushConstants(c, self.layout, ALL, at_, size, data);
    }

    unsafe fn write(&self, slot: u32, kind: u32, h: Handle, layout: u32) {
        let i = vk::DescriptorImageInfo {
            sampler: if kind == 0 { h } else { 0 },
            view: if kind == 0 { 0 } else { h },
            layout,
        };
        let w = vk::WriteDescriptorSet {
            set: self.set,
            binding: if kind == 0 { 4 } else { kind - 2 },
            at: slot,
            count: 1,
            kind,
            images: &i,
            texels: &h,
            ..Default::default()
        };
        let _one = self.views.lock().unwrap();
        vk::UpdateDescriptorSets(gpu().dev, 1, &w, 0, 0);
    }

    pub unsafe fn image(&self, slot: u32, kind: u32, i: &vk::ImageViewCreateInfo, layout: u32) {
        let mut value = 0;
        if vk::CreateImageView(gpu().dev, i, 0, &mut value) != 0 {
            once!("no view of a texture");
            return;
        }
        self.write(slot, kind, value, layout);
        self.views.lock().unwrap()[slot as usize] = (kind, value);
    }

    pub unsafe fn texels(&self, slot: u32, kind: u32, i: &vk::BufferViewCreateInfo) {
        let mut value = 0;
        if vk::CreateBufferView(gpu().dev, i, 0, &mut value) != 0 {
            once!("no view of a buffer");
            return;
        }
        self.write(slot, kind, value, GENERAL);
        self.views.lock().unwrap()[slot as usize] = (kind, value);
    }

    pub unsafe fn sampler(&self, slot: u32, i: &vk::SamplerCreateInfo) {
        let mut s = 0;
        if vk::CreateSampler(gpu().dev, i, 0, &mut s) != 0 {
            once!("no sampler from the driver");
            return;
        }
        self.write(slot, 0, s, GENERAL);
    }

    pub unsafe fn empty(&self) {
        for k in 2..6 {
            self.write(0, k, 0, GENERAL);
        }
    }

    pub unsafe fn free(&self, slot: u32) {
        let (k, value) = std::mem::take(&mut self.views.lock().unwrap()[slot as usize]);
        if value != 0 {
            if k < 4 {
                vk::DestroyImageView(gpu().dev, value, 0);
            } else {
                vk::DestroyBufferView(gpu().dev, value, 0);
            }
        }
    }
}

pub fn rewrite(
    code: &[u32],
    maps: &[vk::DescriptorSetAndBindingMappingEXT],
) -> Result<Vec<u32>, String> {
    fn instruction(o: &mut Vec<u32>, k: u32, w: &[u32]) {
        o.push((w.len() as u32 + 1) << 16 | k);
        o.extend(w);
    }

    fn list(code: &[u32]) -> impl Iterator<Item = &[u32]> {
        let mut at = 5;
        std::iter::from_fn(move || {
            let n = (*code.get(at)? >> 16).max(1) as usize;
            let i = code.get(at..at + n)?;
            at += n;
            Some(i)
        })
    }
    let next = Cell::new(code[3]);
    let id = || {
        next.set(next.get() + 1);
        next.get() - 1
    };
    let (mut binding, mut types, mut vars, mut push, mut word, mut long) =
        (BTreeMap::new(), BTreeMap::new(), vec![], None, 0, 0);
    for i in list(code) {
        match i[0] & 0xffff {
            54 => break,
            71 if i[2] == 33 => {
                binding.insert(i[1], i[3]);
            }
            k @ 19..=39 => {
                if k == 21 && i[3] == 0 {
                    if i[2] == 32 {
                        word = i[1];
                    } else if i[2] == 64 {
                        long = i[1];
                    }
                }
                types.insert(i[1], i);
            }
            59 => {
                let t = types[&i[1]][3];
                match i[3] {
                    0 => vars.push((i[2], t)),
                    9 => push = Some((i[2], t)),
                    2 => return Err("a uniform block".into()),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if vars.is_empty() {
        return Ok(code.to_vec());
    }
    let (mut decl, mut deco, mut caps) = (vec![], vec![], vec![5302]);
    let table = maps.iter().any(|m| matches!(m.source, 2 | 3));
    if word == 0 {
        word = id();
        instruction(&mut decl, 21, &[word, 32, 0]);
    }
    if table {
        caps.extend([11, 5347]);
        if long == 0 {
            long = id();
            instruction(&mut decl, 21, &[long, 64, 0]);
        }
    }
    let number = |d: &mut Vec<u32>, value: u32| {
        let i = id();
        instruction(d, 43, &[word, i, value]);
        i
    };
    let wide = |d: &mut Vec<u32>, value: u32| {
        let i = id();
        instruction(d, 43, &[long, i, value, 0]);
        i
    };

    let mut members = push.map_or(vec![], |p| types[&p.1][2..].to_vec());
    let block = id();
    let mut place = BTreeMap::new();
    for map in maps {
        let (at_, t) = match map.source {
            1 => (map.data.0[1], word),
            2 | 3 => (map.data.0[1], long),
            _ => continue,
        };
        if place.contains_key(&at_) {
            continue;
        }
        let n = members.len() as u32;
        place.insert(at_, number(&mut decl, n));
        instruction(&mut deco, 72, &[block, n, 35, at_]);
        members.push(t);
    }
    let more = !place.is_empty();
    let pushed = push.map_or_else(id, |p| p.0);
    let (block_ptr, word_ptr, long_ptr, far) = (id(), id(), id(), id());
    if more {
        instruction(&mut deco, 71, &[block, 2]);
        for i in list(code) {
            if i[0] & 0xffff == 72 && push.is_some_and(|p| p.1 == i[1]) {
                instruction(&mut deco, 72, &[&[block], &i[2..]].concat());
            }
        }
        instruction(&mut decl, 30, &[&[block], &members[..]].concat());
        instruction(&mut decl, 32, &[block_ptr, 9, block]);
        instruction(&mut decl, 59, &[block_ptr, pushed, 9]);
        instruction(&mut decl, 32, &[word_ptr, 9, word]);
        if table {
            instruction(&mut decl, 32, &[long_ptr, 9, long]);
            instruction(&mut decl, 32, &[far, 5349, word]);
        }
    }

    let four = if table { wide(&mut decl, 4) } else { 0 };
    let mut ours = BTreeMap::new();
    for (value, t) in vars {
        let b = *binding.get(&value).ok_or("a variable without a binding")?;
        let mapping = maps
            .iter()
            .find(|m| m.binding == b)
            .ok_or("a variable without a place")?;
        let one = if types[&t][0] & 0xffff == 28 {
            types[&t][2]
        } else {
            t
        };
        let i = types[&one];
        let k = if i[0] & 0xffff == 26 {
            4
        } else {
            (i[3] == 5) as u32 * 2 + (i[7] == 2) as u32
        };
        caps.push([29, 31, 5304, 5305, 29][k as usize]);
        let (many, all, ptr) = (id(), id(), id());
        instruction(&mut decl, 29, &[many, one]);
        instruction(&mut decl, 32, &[all, 0, many]);
        instruction(&mut decl, 32, &[ptr, 0, one]);
        instruction(&mut decl, 59, &[all, value, 0]);
        instruction(&mut deco, 71, &[value, 34, 0]);
        instruction(&mut deco, 71, &[value, 33, k]);
        let extra = match mapping.source {
            0 => number(&mut decl, mapping.data.0[0]),
            1 => 0,
            2 | 3 => wide(&mut decl, mapping.data.0[2]),
            _ => return Err("a resource of an unknown kind".into()),
        };
        ours.insert(value, (ptr, mapping.source, mapping.data.0[1], extra));
    }

    let reach = |o: &mut Vec<u32>, value: u32, to: u32, k: Option<u32>| {
        let (ptr, source, at_, extra) = ours[&value];
        let load = |o: &mut Vec<u32>, p: u32, t: u32| {
            let (a, n) = (id(), id());
            instruction(o, 65, &[p, a, pushed, place[&at_]]);
            instruction(o, 61, &[t, n, a]);
            n
        };
        let n = match source {
            0 => extra,
            1 => load(o, word_ptr, word),
            _ => {
                let t = load(o, long_ptr, long);
                let mut a = id();
                instruction(o, 128, &[long, a, t, extra]);
                if let Some(k) = k {
                    let (w, f, s) = (id(), id(), id());
                    instruction(o, 113, &[long, w, k]);
                    instruction(o, 132, &[long, f, w, four]);
                    instruction(o, 128, &[long, s, a, f]);
                    a = s;
                }
                let (p, n) = (id(), id());
                instruction(o, 120, &[far, p, a]);
                instruction(o, 61, &[word, n, p, 2, 4]);
                n
            }
        };
        instruction(o, 65, &[ptr, to, value, n]);
    };
    let mut o = code[..5].to_vec();
    for c in caps {
        instruction(&mut o, 17, &[c]);
    }
    let mut body = false;
    for i in list(code) {
        let k = i[0] & 0xffff;
        if matches!(k, 19..=39) {
            o.append(&mut deco);
        }
        if k == 54 {
            body = true;
            o.append(&mut decl);
        }
        let mine = |w: usize| i.get(w).is_some_and(|v| ours.contains_key(v));
        match k {
            14 if table => instruction(&mut o, 14, &[5348, i[2]]),
            15 if more && push.is_none() => instruction(&mut o, 15, &[&i[1..], &[pushed]].concat()),
            71 if mine(1) && matches!(i[2], 33 | 34) => {}
            59 if !body && (mine(2) || more && push.is_some_and(|p| p.0 == i[2])) => {}

            60 | 61 if mine(3) => {
                let to = id();
                reach(&mut o, i[3], to, None);
                let mut w = i[1..].to_vec();
                w[2] = to;
                instruction(&mut o, k, &w);
            }
            65 | 66 if mine(3) => reach(&mut o, i[3], i[2], Some(i[4])),
            _ => o.extend(i),
        }
    }
    o[3] = next.get();
    Ok(o)
}
