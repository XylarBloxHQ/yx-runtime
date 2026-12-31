cbuffer Frame : register(b0) {
    float4x4 mvp;
    float4 tint;
    int4 opt;
}

Texture2D<float4> pic : register(t0);
SamplerState smp : register(s0);
Texture2D<float> shadow : register(t1);
SamplerComparisonState cmp : register(s1);

struct VI {
    float3 pos : POSITION;
    float2 uv : TEXCOORD0;
    float4 col : COLOR;
};

struct VO {
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;
    float4 col : COLOR0;
    nointerpolation uint id : TEXCOORD1;
};

VO vs(VI i, uint inst : SV_InstanceID, uint vid : SV_VertexID) {
    VO o;
    o.pos = mul(mvp, float4(i.pos, 1));
    o.uv = i.uv;
    o.col = i.col;
    o.id = inst * 100 + vid;
    return o;
}

float4 ps(VO i) : SV_Target {
    return pic.Sample(smp, i.uv) * i.col * tint;
}

float4 ps_flat(VO i) : SV_Target {
    return i.col;
}

VO vs_full(uint v : SV_VertexID) {
    VO o;
    float2 p = float2((v << 1) & 2, v & 2);
    o.pos = float4(p * float2(2, -2) + float2(-1, 1), 0.5, 1);
    o.uv = p;
    o.col = 1;
    o.id = v;
    return o;
}

float4 ps_math(VO i) : SV_Target {
    int x = (int)i.pos.x, y = (int)i.pos.y;
    float arr[4] = {0.1, 0.2, 0.4, 0.8};
    float a = 0;
    [loop] for (int k = 0; k < 10; k++) {
        if (k == x)
            break;
        if (k & 1)
            continue;
        a += arr[k & 3];
    }

    uint b = ((uint)x * 2654435761u) >> 24;
    b ^= firstbitlow((uint)(x + 1)) + countbits((uint)y);
    float s;
    [call] switch (y & 3) {
    case 0:
        s = 0.25;
        break;
    case 1:
        s = 0.5;
        break;
    default:
        s = 1;
        break;
    }
    return float4(a / 2, (b & 255) / 255.0, s, frac((x / 3) * 0.25 + (y % 5) * 0.1));
}

float4 ps_load(VO i) : SV_Target {
    uint w, h, m;
    pic.GetDimensions(0, w, h, m);
    float4 a = pic.Load(int3(i.pos.xy, 0) % int3(w, h, 1));
    return float4(a.rgb, m / 16.0) + pic.SampleLevel(smp, float2(0.5, 0.5), m) * 0;
}

float4 ps_shadow(VO i) : SV_Target {
    return float4(shadow.SampleCmpLevelZero(cmp, i.uv, 0.5).xxx, 1);
}

struct GO {
    float4 pos : SV_Position;
    float4 col : COLOR0;
};

[maxvertexcount(4)] void gs(point VO p[1], inout TriangleStream<GO> s) {
    for (int k = 0; k < 4; k++) {
        GO o;
        o.pos = p[0].pos + float4((k & 1) ? 0.25 : -0.25, (k & 2) ? -0.25 : 0.25, 0, 0);
        o.col = p[0].col;
        s.Append(o);
    }
} float4 ps_gs(GO i)
    : SV_Target {
    return i.col;
}

struct Rec {
    uint n;
    float2 v;
};

StructuredBuffer<Rec> src : register(t0);
RWStructuredBuffer<Rec> dst : register(u0);
RWByteAddressBuffer raw : register(u1);
RWTexture2D<float4> img : register(u2);

groupshared uint total;
[numthreads(8, 1, 1)] void cs(uint3 id : SV_DispatchThreadID, uint g : SV_GroupIndex) {
    if (g == 0)
        total = 0;
    GroupMemoryBarrierWithGroupSync();
    InterlockedAdd(total, id.x);
    GroupMemoryBarrierWithGroupSync();
    Rec r = src[id.x];
    r.n = r.n * 3 + total;
    r.v = sqrt(r.v) + float2(id.x, 0.5);
    dst[id.x] = r;
    uint old;
    raw.InterlockedAdd(0, r.n, old);
    raw.InterlockedMax(4, id.x * 7, old);
    raw.Store(8 + id.x * 4, asuint(r.v.x));
    img[id.xy] = float4(id.x / 16.0, 0.5, 1, 1);
}
