use super::*;

pub const COLOR: u32 = 1;

#[derive(Clone, Copy, Debug, Default)]
pub struct Format {
    pub vk: i32,
    pub bytes: u32,
    pub w: u32,
    pub h: u32,
    pub aspect: u32,
    pub twin: i32,
    pub kind: u8,
}

pub fn format(m: usize) -> Option<Format> {
    let (mut twin, mut kind) = (0, 0);
    let (vk, bytes, w, aspect) = match m {
        1 => (1000470001, 1, 1, 1),
        10 | 11 => {
            twin = 24 - if m == 10 { 9 } else { 15 };
            (if m == 10 { 9 } else { 15 }, 1, 1, 1)
        }
        12 => (10, 1, 1, 1),
        13 => (13, 1, 1, 1),
        14 => (14, 1, 1, 1),
        20 => (70, 2, 1, 1),
        22 => (71, 2, 1, 1),
        23 => (74, 2, 1, 1),
        24 => (75, 2, 1, 1),
        25 => (76, 2, 1, 1),
        30 | 31 => {
            twin = 38 - if m == 30 { 16 } else { 22 };
            (if m == 30 { 16 } else { 22 }, 2, 1, 1)
        }
        32 => (17, 2, 1, 1),
        33 => (20, 2, 1, 1),
        34 => (21, 2, 1, 1),
        53..=55 => (m as i32 + 45, 4, 1, 1),
        60 => (77, 4, 1, 1),
        62 => (78, 4, 1, 1),
        63..=65 => (m as i32 + 18, 4, 1, 1),
        70 | 71 => {
            twin = if m == 70 { 43 } else { 37 };
            (80 - twin, 4, 1, 1)
        }
        72 => (38, 4, 1, 1),
        73 => (41, 4, 1, 1),
        74 => (42, 4, 1, 1),
        80 | 81 => {
            twin = if m == 80 { 50 } else { 44 };
            (94 - twin, 4, 1, 1)
        }
        90 => (64, 4, 1, 1),
        91 => (68, 4, 1, 1),
        92 => (122, 4, 1, 1),
        93 => (123, 4, 1, 1),
        94 => (58, 4, 1, 1),
        103..=105 => (m as i32 - 2, 8, 1, 1),
        110 => (91, 8, 1, 1),
        112 => (92, 8, 1, 1),
        113..=115 => (m as i32 - 18, 8, 1, 1),
        123..=125 => (m as i32 - 16, 16, 1, 1),
        130 | 131 => {
            twin = if m == 130 { 134 } else { 133 };
            (267 - twin, 8, 4, 1)
        }
        132..=135 => {
            let v = m as i32 + 3;
            twin = if m % 2 == 0 { v + 1 } else { v - 1 };
            (v, 16, 4, 1)
        }
        140 | 141 => (m as i32 - 1, 8, 4, 1),
        142 | 143 => (m as i32 - 1, 16, 4, 1),
        150 => (144, 16, 4, 1),
        151 => (143, 16, 4, 1),
        152 | 153 => {
            twin = if m == 152 { 146 } else { 145 };
            (m as i32 - 7, 16, 4, 1)
        }
        250 => (124, 2, 1, 2),
        252 => (126, 4, 1, 2),
        253 => (127, 1, 1, 4),
        255 => (129, 4, 1, 6),
        260 => (130, 8, 1, 6),
        261 => (130, 8, 1, 4),
        262 => (129, 4, 1, 4),
        _ => return None,
    };
    if matches!(m, 14 | 24 | 34 | 54 | 64 | 74 | 104 | 114 | 124) {
        kind = 1;
    }
    if matches!(
        m,
        13 | 23 | 33 | 53 | 63 | 73 | 91 | 103 | 113 | 123 | 253 | 261 | 262
    ) {
        kind = 2;
    }
    Some(Format {
        vk,
        bytes,
        w,
        h: w,
        aspect,
        twin,
        kind,
    })
}

pub unsafe fn abilities(vkf: i32) -> u32 {
    static C: Mutex<Option<HashMap<i32, u32>>> = Mutex::new(None);
    let mut c = C.lock().unwrap();
    *c.get_or_insert_default().entry(vkf).or_insert_with(|| {
        let mut p = vk::FormatProperties2::default();
        vk::GetPhysicalDeviceFormatProperties2(gpu().phys, vkf, &mut p);
        p.optimal
    })
}

pub fn vertex(m: usize, float: bool) -> i32 {
    let n = |base: i32, k: usize, step: i32| base + k as i32 * step;
    let int = |uint: i32| if float { uint - 2 } else { uint };
    match m {
        1 | 2 => int(n(20, m - 1, 7)),
        3 => int(41),
        4 | 5 => int(n(21, m - 4, 7)),
        6 => int(42),
        7 | 8 => n(16, m - 7, 7),
        9 => 37,
        10 | 11 => n(17, m - 10, 7),
        12 => 38,
        13..=15 => int(n(81, m - 13, 7)),
        16..=18 => int(n(82, m - 16, 7)),
        19..=21 => n(77, m - 19, 7),
        22..=24 => n(78, m - 22, 7),
        25..=27 => n(83, m - 25, 7),
        28..=31 => n(100, m - 28, 3),
        32..=35 => n(99, m - 32, 3),
        36..=39 => n(98, m - 36, 3),
        40 => 65,
        41 => 64,
        42 => 44,
        45 => int(13),
        46 => int(14),
        47 => 9,
        48 => 10,
        49 => int(74),
        50 => int(75),
        51 => 70,
        52 => 71,
        53 => 76,
        54 => 122,
        55 => 123,
        _ => 0,
    }
}

#[cfg(test)]
#[test]
fn formats() {
    let h = std::fs::read_to_string("/usr/include/vulkan/vulkan_core.h").unwrap();
    let v = |n: &str| {
        h.lines()
            .find_map(|l| {
                l.trim()
                    .strip_prefix(&format!("VK_FORMAT_{n} = "))?
                    .trim_end_matches(',')
                    .parse::<i32>()
                    .ok()
            })
            .unwrap_or_else(|| panic!("{n}"))
    };
    for (m, n) in [
        (1, "A8_UNORM"),
        (10, "R8_UNORM"),
        (11, "R8_SRGB"),
        (12, "R8_SNORM"),
        (13, "R8_UINT"),
        (14, "R8_SINT"),
        (20, "R16_UNORM"),
        (22, "R16_SNORM"),
        (23, "R16_UINT"),
        (24, "R16_SINT"),
        (25, "R16_SFLOAT"),
        (30, "R8G8_UNORM"),
        (31, "R8G8_SRGB"),
        (32, "R8G8_SNORM"),
        (33, "R8G8_UINT"),
        (34, "R8G8_SINT"),
        (53, "R32_UINT"),
        (54, "R32_SINT"),
        (55, "R32_SFLOAT"),
        (60, "R16G16_UNORM"),
        (62, "R16G16_SNORM"),
        (63, "R16G16_UINT"),
        (64, "R16G16_SINT"),
        (65, "R16G16_SFLOAT"),
        (70, "R8G8B8A8_UNORM"),
        (71, "R8G8B8A8_SRGB"),
        (72, "R8G8B8A8_SNORM"),
        (73, "R8G8B8A8_UINT"),
        (74, "R8G8B8A8_SINT"),
        (80, "B8G8R8A8_UNORM"),
        (81, "B8G8R8A8_SRGB"),
        (90, "A2B10G10R10_UNORM_PACK32"),
        (91, "A2B10G10R10_UINT_PACK32"),
        (92, "B10G11R11_UFLOAT_PACK32"),
        (93, "E5B9G9R9_UFLOAT_PACK32"),
        (94, "A2R10G10B10_UNORM_PACK32"),
        (103, "R32G32_UINT"),
        (104, "R32G32_SINT"),
        (105, "R32G32_SFLOAT"),
        (110, "R16G16B16A16_UNORM"),
        (112, "R16G16B16A16_SNORM"),
        (113, "R16G16B16A16_UINT"),
        (114, "R16G16B16A16_SINT"),
        (115, "R16G16B16A16_SFLOAT"),
        (123, "R32G32B32A32_UINT"),
        (124, "R32G32B32A32_SINT"),
        (125, "R32G32B32A32_SFLOAT"),
        (130, "BC1_RGBA_UNORM_BLOCK"),
        (131, "BC1_RGBA_SRGB_BLOCK"),
        (132, "BC2_UNORM_BLOCK"),
        (133, "BC2_SRGB_BLOCK"),
        (134, "BC3_UNORM_BLOCK"),
        (135, "BC3_SRGB_BLOCK"),
        (140, "BC4_UNORM_BLOCK"),
        (141, "BC4_SNORM_BLOCK"),
        (142, "BC5_UNORM_BLOCK"),
        (143, "BC5_SNORM_BLOCK"),
        (150, "BC6H_SFLOAT_BLOCK"),
        (151, "BC6H_UFLOAT_BLOCK"),
        (152, "BC7_UNORM_BLOCK"),
        (153, "BC7_SRGB_BLOCK"),
        (250, "D16_UNORM"),
        (252, "D32_SFLOAT"),
        (253, "S8_UINT"),
        (255, "D24_UNORM_S8_UINT"),
        (260, "D32_SFLOAT_S8_UINT"),
    ] {
        let f = format(m).unwrap();
        assert_eq!(f.vk, v(n), "{n}");
        if f.twin != 0 {
            let t = if n.contains("SRGB") {
                n.replace("SRGB", "UNORM")
            } else {
                n.replace("UNORM", "SRGB")
            };
            assert_eq!(f.twin, v(&t), "{t}");
        }
    }
    for (m, n) in [
        "",
        "R8G8_UINT",
        "R8G8B8_UINT",
        "R8G8B8A8_UINT",
        "R8G8_SINT",
        "R8G8B8_SINT",
        "R8G8B8A8_SINT",
        "R8G8_UNORM",
        "R8G8B8_UNORM",
        "R8G8B8A8_UNORM",
        "R8G8_SNORM",
        "R8G8B8_SNORM",
        "R8G8B8A8_SNORM",
        "R16G16_UINT",
        "R16G16B16_UINT",
        "R16G16B16A16_UINT",
        "R16G16_SINT",
        "R16G16B16_SINT",
        "R16G16B16A16_SINT",
        "R16G16_UNORM",
        "R16G16B16_UNORM",
        "R16G16B16A16_UNORM",
        "R16G16_SNORM",
        "R16G16B16_SNORM",
        "R16G16B16A16_SNORM",
        "R16G16_SFLOAT",
        "R16G16B16_SFLOAT",
        "R16G16B16A16_SFLOAT",
        "R32_SFLOAT",
        "R32G32_SFLOAT",
        "R32G32B32_SFLOAT",
        "R32G32B32A32_SFLOAT",
        "R32_SINT",
        "R32G32_SINT",
        "R32G32B32_SINT",
        "R32G32B32A32_SINT",
        "R32_UINT",
        "R32G32_UINT",
        "R32G32B32_UINT",
        "R32G32B32A32_UINT",
        "A2B10G10R10_SNORM_PACK32",
        "A2B10G10R10_UNORM_PACK32",
        "B8G8R8A8_UNORM",
        "",
        "",
        "R8_UINT",
        "R8_SINT",
        "R8_UNORM",
        "R8_SNORM",
        "R16_UINT",
        "R16_SINT",
        "R16_UNORM",
        "R16_SNORM",
        "R16_SFLOAT",
        "B10G11R11_UFLOAT_PACK32",
        "E5B9G9R9_UFLOAT_PACK32",
    ]
    .iter()
    .enumerate()
    {
        if n.is_empty() {
            continue;
        }
        assert_eq!(vertex(m, false), v(n), "vertex {m} {n}");
        if m < 28 || m > 44 {
            if n.ends_with("INT") {
                assert_eq!(
                    vertex(m, true),
                    v(&n.replace("UINT", "USCALED").replace("SINT", "SSCALED")),
                    "{n}"
                );
            }
        }
    }
}
