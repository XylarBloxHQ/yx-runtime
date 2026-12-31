#include <metal_stdlib>
using namespace metal;

struct Corner {
    float4 place [[position]];
    float2 at;
};

vertex Corner whole_picture(uint index [[vertex_id]]) {
    float2 at = float2((index << 1) & 2, index & 2);
    Corner corner;
    corner.place = float4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
    corner.at = at;
    return corner;
}

static float brightness(float3 color) {
    return dot(color, float3(0.299, 0.587, 0.114));
}

fragment float4 enlarged(Corner in [[stage_in]],
                         texture2d<float> picture [[texture(0)]],
                         sampler smooth [[sampler(0)]],
                         constant float2 &size [[buffer(0)]]) {
    float2 one = 1.0 / size;
    float2 at = in.at * size;
    float2 middle = floor(at - 0.5) + 0.5;
    float2 part = at - middle;
    float2 before = part * (-0.5 + part * (1.0 - 0.5 * part));
    float2 second = part * (0.5 + part * (2.0 - 1.5 * part));
    float2 after = part * part * (-0.5 + 0.5 * part);
    float2 inner = 1.0 - before - after;
    float2 between = (middle + second / inner) * one;
    float2 low_side = (middle - 1.0) * one;
    float2 high_side = (middle + 2.0) * one;

    float3 base = picture.sample(smooth, between).rgb * (inner.x * inner.y);
    base += picture.sample(smooth, float2(between.x, low_side.y)).rgb * (inner.x * before.y);
    base += picture.sample(smooth, float2(low_side.x, between.y)).rgb * (before.x * inner.y);
    base += picture.sample(smooth, float2(high_side.x, between.y)).rgb * (after.x * inner.y);
    base += picture.sample(smooth, float2(between.x, high_side.y)).rgb * (inner.x * after.y);
    base /= inner.x * inner.y + inner.x * (before.y + after.y) + inner.y * (before.x + after.x);

    float2 step = 0.9 * one;
    float3 left = picture.sample(smooth, in.at - float2(step.x, 0.0)).rgb;
    float3 right = picture.sample(smooth, in.at + float2(step.x, 0.0)).rgb;
    float3 above = picture.sample(smooth, in.at - float2(0.0, step.y)).rgb;
    float3 below = picture.sample(smooth, in.at + float2(0.0, step.y)).rgb;

    float2 slope = float2(brightness(right) - brightness(left), brightness(below) - brightness(above));
    float steep = length(slope);
    float2 along = float2(-slope.y, slope.x) / (steep + 0.0001) * 0.75 * one;
    float3 line = picture.sample(smooth, in.at + along).rgb;
    line = (line + picture.sample(smooth, in.at - along).rgb) * 0.5;
    float edge = clamp((steep - 0.04) / 0.16, 0.0, 1.0);

    float3 darkest = min(min(left, right), min(min(above, below), base));
    float3 brightest = max(max(left, right), max(max(above, below), base));
    float3 room = (brightest - darkest) * 0.08;
    float3 color = mix(base, line, edge * 0.35);
    color += (color - (left + right + above + below) * 0.25) * 0.9;
    color = clamp(color, darkest - room, brightest + room);
    return float4(clamp(color, 0.0, 1.0), 1.0);
}

struct Words {
    float2 cells;
    uint letters[80];
};

fragment float4 written(Corner in [[stage_in]], constant Words &words [[buffer(0)]]) {
    float2 at = in.at * (words.cells * float2(6.0, 9.0) + float2(3.0, 2.0)) - 2.0;
    uint2 cell = uint2(max(at, 0.0)) / uint2(6, 9);
    uint2 dot = uint2(max(at, 0.0)) - cell * uint2(6, 9);
    bool inside = all(at >= 0.0) && cell.x < uint(words.cells.x) && cell.y < uint(words.cells.y);
    float lit = 0.0;
    if (inside && dot.x < 5 && dot.y < 7) {
        uint letter = cell.y * uint(words.cells.x) + cell.x;
        uint bit = dot.y * 5 + dot.x;
        uint bits = words.letters[letter * 2 + bit / 20];
        lit = float((bits >> (bit % 20)) & 1);
    }
    return float4(float3(lit), mix(0.55, 0.95, lit));
}
