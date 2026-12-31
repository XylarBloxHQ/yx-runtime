#include <metal_stdlib>

#define GROUP 16
#define LAST (GROUP - 1)

using namespace metal;

struct Copy {
    uint3 at;
    uint3 size;
    uint2 step;
};

kernel void volume4(uint3 id [[thread_position_in_grid]], constant Copy &c [[buffer(0)]],
                    device const uchar4 *from [[buffer(1)]],
                    texture3d<float, access::write> to [[texture(0)]]) {
    if (any(id >= c.size))
        return;
    const uchar4 v = from[id.x + c.step.x * id.y + c.step.y * id.z];
    to.write(float4(v) / 255.0f, c.at + id);
}

kernel void volume2(uint3 id [[thread_position_in_grid]], constant Copy &c [[buffer(0)]],
                    device const uchar2 *from [[buffer(1)]],
                    texture3d<float, access::write> to [[texture(0)]]) {
    if (all(id < c.size)) {
        uint i = id.z * c.step.y;
        i += id.y * c.step.x + id.x;
        to.write(float4(float2(from[i]) / 255.f, 0.f, 1.f), id + c.at);
    }
}

kernel void flat1(uint3 id [[thread_position_in_grid]], constant Copy &c [[buffer(0)]],
                  device const uchar *from [[buffer(1)]],
                  texture2d<float, access::write> to [[texture(0)]]) {
    if (all(id < c.size))
        to.write(float(from[id.x + id.y * c.step.x]) / 255.f, id.xy + c.at.xy);
}

kernel void average(texture3d<float> t [[texture(0)]], sampler s [[sampler(0)]],
                    device float4 *out [[buffer(0)]], uint i [[thread_position_in_grid]]) {
    float3 p = float3(i % 4, i / 4 % 4, i / 16) / 4.0f + 0.125f;
    out[i] = t.sample(s, p, level(0)) + float4(0, 0, 0, t.get_width() * 100 + t.get_depth());
}

struct Item {
    packed_float3 dir;
    float w;
    int n[3];
    half2 h;
    bool on;
    ushort s;
};

constant float WEIGHT[] = {0.5f, 1.5f, 2.5f, 3.5f};
constant int TIMES = 3;

static float total(thread const float *p, int n) {
    float s = 0;
    for (int i = 0; i < n; ++i)
        s += p[i];
    return s;
}

inline void twice(thread float &x, float by) {
    x *= by;
}

static uint hash(uint x) {
    x ^= x >> 16;
    x *= 0x45d9f3bu;
    x ^= x >> 16;
    return x;
}

static float3 mirror(float3 v, float3 n) {
    return v - 2 * dot(v, n) * n;
}

kernel void numbers(device const Item *in [[buffer(0)]], device float4 *out [[buffer(1)]],
                    constant float4x4 &m [[buffer(2)]], uint i [[thread_position_in_grid]]) {
    Item a = in[i];
    device float4 *o = out + i * 8;
    float3 d = a.dir;
    o[0] = m * float4(d, 1);
    o[1] = float4(mirror(d, float3(0, 1, 0)), length(d));
    float part[4];
    for (int k = 0; k < 4; k++) {
        if (k == a.n[0])
            continue;
        part[k] = WEIGHT[k] * a.w;
        if (k == a.n[1])
            break;
    }

    o[2] = float4(a.n[0] == 0 ? 0 : part[0], a.n[2] % 7, a.n[2] / -3, a.n[2] >> 2);
    float sum[TIMES] = {d.x, d.y};
    sum[2] = d.z;
    float t = total(sum, TIMES);
    twice(t, 2);
    o[3] = float4(t, max(a.n[0], a.n[1]), clamp(a.w, 0.25f, 0.75f),
                  a.on && a.s > 100 || a.n[0] == 3 ? 1 : -1);
    uint h = hash(uint(a.n[2]));
    o[4] = float4(h & 0xffff, h >> 16, float(a.h.x) + 0.5h, saturate(a.h.y));
    float4 v = float4(1, 2, 3, 4);
    v.zx = v.xy;
    v.w += v[i & 3];
    v.yz *= 3.0;
    o[5] = v;
    o[6] = float4(floor(a.w * 10), fract(a.w), as_type<float>(as_type<uint>(a.w) ^ 0x80000000u),
                  select(1.0f, 2.0f, a.on));
    int left = a.n[1] + 2, turns = 0;
    do {
        left -= 1;
        ++turns;
    } while (left > 0);
    while (true) {
        if (turns-- <= 1)
            break;
        left += turns;
    }

    o[7] =
        float4(left, float(!a.on), float(~a.n[0]), (float3x3(m[0].xyz, m[1].xyz, m[2].xyz) * d).y);
}

kernel void together(device atomic_uint *count [[buffer(0)]], device uint *out [[buffer(1)]],
                     uint i [[thread_index_in_threadgroup]],
                     uint2 g [[threadgroup_position_in_grid]]) {
    threadgroup uint shared[GROUP];
    shared[i] = i * i + g.x;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    out[g.x * GROUP + i] = shared[LAST - i];
    atomic_fetch_add_explicit(&count[0], shared[i], memory_order_relaxed);
    atomic_fetch_max_explicit(count + 1, shared[i], memory_order_relaxed);
}

struct Corner {
    float4 at [[position]];
    float2 uv;
    float3 tint [[user(tint)]];
    uint n [[flat]];
};

struct Shape {
    float2 middle;
    float size;
};

vertex Corner corner(uint v [[vertex_id]], uint n [[instance_id]],
                     constant Shape *shapes [[buffer(0)]]) {
    Corner c;
    float2 p = float2(v & 1, v >> 1);
    constant Shape &s = shapes[n];
    c.at = float4(s.middle + (p * 2 - 1) * s.size, 0, 1);
    c.uv = p;
    c.tint = n == 0 ? float3(1, 0, 0) : float3(0, 1, 0);
    c.n = n;
    return c;
}

fragment float4 paint(Corner c [[stage_in]], texture2d<float> t [[texture(0)]],
                      sampler s [[sampler(0)]], constant float &cut [[buffer(0)]]) {
    if (c.n == 1u && length(c.uv - 0.5) > cut)
        discard_fragment();
    return float4(c.tint * t.sample(s, c.uv).rgb, 1);
}
