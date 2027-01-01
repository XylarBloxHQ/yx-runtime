#include <metal_stdlib>
using namespace metal;

struct Piece {
    float4 place;
    float4 color;
};

struct Corner {
    float4 place [[position]];
    float2 at;
    float3 up;
    float4 color;
    float3 in_shadow;
};

static float height(float2 at) {
    return sin(at.x * 9.0) * cos(at.y * 7.0) * 0.5 + sin(at.x * 23.0 + at.y * 19.0) * 0.12;
}

vertex Corner hill(uint index [[vertex_id]], constant Piece &piece [[buffer(0)]]) {
    uint cell = index / 6;
    uint corner = index % 6;
    float right = (corner == 1 || corner == 2 || corner == 4) ? 1.0 : 0.0;
    float down = (corner == 2 || corner == 4 || corner == 5) ? 1.0 : 0.0;
    float2 at = (float2(float(cell % 24), float(cell / 24)) + float2(right, down)) / 24.0;
    float2 world = at + piece.place.xy;
    float rise = height(world);
    float2 slope = float2(height(world + float2(0.01, 0.0)), height(world + float2(0.0, 0.01)));
    Corner out;
    float2 middle = piece.place.xy + (at - 0.5) * piece.place.w;
    out.place = float4(middle.x, middle.y + rise * 0.05, piece.place.z - rise * 0.01, 1.0);
    out.at = at;
    out.up = normalize(float3(rise - slope.x, 0.02, rise - slope.y));
    out.color = piece.color;
    out.in_shadow = float3(middle * 0.5 + 0.5, piece.place.z - rise * 0.01 - 0.004);
    return out;
}

vertex Corner whole(uint index [[vertex_id]]) {
    float2 at = float2((index << 1) & 2, index & 2);
    Corner out;
    out.place = float4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
    out.at = at;
    out.up = float3(0.0, 1.0, 0.0);
    out.color = float4(1.0);
    out.in_shadow = float3(0.0);
    return out;
}

static float mixed(uint2 at) {
    uint x = at.x * 1664525u + at.y * 1013904223u;
    x ^= x >> 13;
    x *= 0x45d9f3bu;
    x ^= x >> 16;
    return float(x & 255u) / 255.0;
}

fragment float4 grains(Corner in [[stage_in]]) {
    uint2 at = uint2(in.place.xy);
    return float4(mixed(at), mixed(at + 77u), mixed(at + 191u), 1.0);
}

fragment float4 lit(Corner in [[stage_in]], texture2d<float> grain [[texture(0)]],
                    texture2d<float> shadow [[texture(1)]], sampler smooth [[sampler(0)]]) {
    float3 color = grain.sample(smooth, in.at * 0.9).rgb;
    color = mix(color, grain.sample(smooth, in.at * 0.31 + 0.1).rgb, 0.4);
    float3 bump = grain.sample(smooth, in.at * 0.7 + 0.2).rgb - 0.5;
    float3 up = normalize(in.up + bump * 0.6);
    float3 sun = float3(-0.42, 0.74, 0.52);
    float open = 0.0;
    for (int i = 0; i < 9; i++) {
        float2 aside = float2(float(i % 3) - 1.0, float(i / 3) - 1.0) / 1024.0;
        float there = shadow.sample(smooth, in.in_shadow.xy + aside).x;
        open += there > in.in_shadow.z ? 1.0 : 0.0;
    }
    float light = max(dot(up, sun), 0.0) * (0.3 + open / 9.0 * 0.7);
    float3 half_way = normalize(sun + float3(0.0, 0.3, 1.0));
    float shine = pow(max(dot(up, half_way), 0.0), 40.0) * open / 9.0;
    float fog = exp(-in.place.z * 0.8);
    float3 result = color * in.color.rgb * (0.25 + light) + shine * 0.5;
    return float4(mix(float3(0.5, 0.6, 0.8), result, fog), in.color.a);
}

fragment float4 soft(Corner in [[stage_in]], texture2d<float> from [[texture(0)]],
                     sampler smooth [[sampler(0)]], constant float2 &size [[buffer(0)]]) {
    float3 sum = float3(0.0);
    for (int i = 0; i < 9; i++) {
        float2 aside = float2(float(i % 3) - 1.0, float(i / 3) - 1.0) * 1.5;
        sum += from.sample(smooth, in.at + aside / size).rgb;
    }
    return float4(sum / 9.0, 1.0);
}

fragment float4 together(Corner in [[stage_in]], texture2d<float> scene [[texture(0)]],
                         texture2d<float> glow [[texture(1)]], sampler smooth [[sampler(0)]]) {
    float3 color = scene.sample(smooth, in.at).rgb + glow.sample(smooth, in.at).rgb * 0.15;
    color = color / (color + 0.6) * 1.4;
    return float4(pow(color, float3(0.9)), 1.0);
}
