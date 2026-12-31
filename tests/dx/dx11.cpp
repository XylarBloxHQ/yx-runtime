#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <math.h>
#include <string.h>
#include "shaders.h"

static int bad;
static ID3D11Device *D;
static ID3D11DeviceContext *C;

static void ok(const char *n, bool v) {
    printf("%s %s\n", v ? "ok  " : "FAIL", n);
    if (!v)
        bad++;
    fflush(stdout);
}

#define HR(x)                                  \
    do {                                       \
        HRESULT h_ = (x);                      \
        if (FAILED(h_)) {                      \
            printf("FAIL %s = %lx\n", #x, h_); \
            exit(100);                         \
        }                                      \
    } while (0)

struct V {
    float p[3], uv[2];
    unsigned char c[4];
};

struct Frame {
    float m[16], tint[4];
    int opt[4];
};

struct Target {
    ID3D11Texture2D *t, *s;
    ID3D11RenderTargetView *v;
    int w, h;
    unsigned char px[64 * 64 * 4];

    Target(int w, int h, DXGI_FORMAT f = DXGI_FORMAT_R8G8B8A8_UNORM) : w(w), h(h) {
        D3D11_TEXTURE2D_DESC d = {(UINT)w,
                                  (UINT)h,
                                  1,
                                  1,
                                  f,
                                  {1, 0},
                                  D3D11_USAGE_DEFAULT,
                                  D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE};
        HR(D->CreateTexture2D(&d, 0, &t));
        HR(D->CreateRenderTargetView(t, 0, &v));
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        HR(D->CreateTexture2D(&d, 0, &s));
    }

    void use(ID3D11DepthStencilView *z = 0) {
        D3D11_VIEWPORT p = {0, 0, (float)w, (float)h, 0, 1};
        C->RSSetViewports(1, &p);
        C->OMSetRenderTargets(1, &v, z);
        float k[4] = {0, 0, 0, 0};
        C->ClearRenderTargetView(v, k);
    }

    void read() {
        C->CopyResource(s, t);
        D3D11_MAPPED_SUBRESOURCE m;
        HR(C->Map(s, 0, D3D11_MAP_READ, 0, &m));
        for (int y = 0; y < h; y++)
            memcpy(px + y * w * 4, (char *)m.pData + y * m.RowPitch, w * 4);
        C->Unmap(s, 0);
    }

    bool is(int x, int y, int r, int g, int b, int a, int e = 2) {
        unsigned char *p = px + (y * w + x) * 4;
        bool k =
            abs(p[0] - r) <= e && abs(p[1] - g) <= e && abs(p[2] - b) <= e && abs(p[3] - a) <= e;
        if (!k)
            printf("     pixel %d,%d is %d %d %d %d, wanted %d %d %d %d\n", x, y, p[0], p[1], p[2],
                   p[3], r, g, b, a);
        return k;
    }
};

static ID3D11Buffer *buf(const void *p, UINT n, UINT bind, D3D11_USAGE u = D3D11_USAGE_DEFAULT,
                         UINT misc = 0, UINT stride = 0) {
    D3D11_BUFFER_DESC d = {n,
                           u,
                           bind,
                           u == D3D11_USAGE_DYNAMIC   ? (UINT)D3D11_CPU_ACCESS_WRITE
                           : u == D3D11_USAGE_STAGING ? (UINT)D3D11_CPU_ACCESS_READ
                                                      : 0,
                           misc,
                           stride};
    D3D11_SUBRESOURCE_DATA s = {p};
    ID3D11Buffer *b = 0;
    HR(D->CreateBuffer(&d, p ? &s : 0, &b));
    return b;
}

static ID3D11VertexShader *VS, *VF;
static ID3D11InputLayout *IL;

static ID3D11PixelShader *pix(const void *p, SIZE_T n) {
    ID3D11PixelShader *s = 0;
    HR(D->CreatePixelShader(p, n, 0, &s));
    return s;
}

#define PS(x) pix(x##_code, sizeof x##_code)

static void setup() {
    HR(D->CreateVertexShader(vs_code, sizeof vs_code, 0, &VS));
    HR(D->CreateVertexShader(vs_full_code, sizeof vs_full_code, 0, &VF));
    D3D11_INPUT_ELEMENT_DESC e[] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, D3D11_INPUT_PER_VERTEX_DATA, 0},
        {"TEXCOORD", 0, DXGI_FORMAT_R32G32_FLOAT, 0, D3D11_APPEND_ALIGNED_ELEMENT,
         D3D11_INPUT_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R8G8B8A8_UNORM, 0, D3D11_APPEND_ALIGNED_ELEMENT,
         D3D11_INPUT_PER_VERTEX_DATA, 0}};
    HR(D->CreateInputLayout(e, 3, vs_code, sizeof vs_code, &IL));
}

static void frame(ID3D11Buffer *b, const float *m) {
    D3D11_MAPPED_SUBRESOURCE k;
    HR(C->Map(b, 0, D3D11_MAP_WRITE_DISCARD, 0, &k));
    Frame *f = (Frame *)k.pData;
    for (int i = 0; i < 4; i++)
        for (int j = 0; j < 4; j++)
            f->m[i * 4 + j] = m[j * 4 + i];
    for (int i = 0; i < 4; i++)
        f->tint[i] = 1;
    C->Unmap(b, 0);
}

static const float ID[16] = {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1};

static ID3D11SamplerState *sampler(D3D11_FILTER f,
                                   D3D11_COMPARISON_FUNC c = D3D11_COMPARISON_NEVER) {
    D3D11_SAMPLER_DESC d = {f,
                            D3D11_TEXTURE_ADDRESS_WRAP,
                            D3D11_TEXTURE_ADDRESS_WRAP,
                            D3D11_TEXTURE_ADDRESS_WRAP,
                            0,
                            1,
                            c,
                            {0, 0, 0, 0},
                            0,
                            D3D11_FLOAT32_MAX};
    ID3D11SamplerState *s;
    HR(D->CreateSamplerState(&d, &s));
    return s;
}

static void test() {
    UINT st = sizeof(V), off = 0;
    Target T(16, 16);
    ID3D11Buffer *cb = buf(0, sizeof(Frame), D3D11_BIND_CONSTANT_BUFFER, D3D11_USAGE_DYNAMIC);
    frame(cb, ID);
    C->VSSetConstantBuffers(0, 1, &cb);
    C->PSSetConstantBuffers(0, 1, &cb);

    V q[] = {{{-1, 1, .5f}, {0, 0}, {255, 0, 0, 255}},
             {{0, 1, .5f}, {1, 0}, {255, 0, 0, 255}},
             {{-1, 0, .5f}, {0, 1}, {255, 0, 0, 255}},
             {{0, 0, .5f}, {1, 1}, {255, 0, 0, 255}}};
    unsigned short ix[] = {0, 1, 2, 2, 1, 3};
    ID3D11Buffer *vb = buf(q, sizeof q, D3D11_BIND_VERTEX_BUFFER),
                 *ib = buf(ix, sizeof ix, D3D11_BIND_INDEX_BUFFER);
    C->IASetInputLayout(IL);
    C->IASetVertexBuffers(0, 1, &vb, &st, &off);
    C->IASetIndexBuffer(ib, DXGI_FORMAT_R16_UINT, 0);
    C->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    C->VSSetShader(VS, 0, 0);
    C->PSSetShader(PS(ps_flat), 0, 0);
    T.use();
    C->DrawIndexed(6, 0, 0);
    T.read();
    ok("quad in the top left, front faces", T.is(2, 2, 255, 0, 0, 255) &
                                                T.is(7, 7, 255, 0, 0, 255) &
                                                T.is(8, 8, 0, 0, 0, 0) & T.is(2, 12, 0, 0, 0, 0));

    unsigned tx[16], m1[4], m2[1] = {0xff808080};
    for (int i = 0; i < 16; i++)
        tx[i] = 0xff000000 | (i * 16) | (255 - i * 16) << 8;
    for (int i = 0; i < 4; i++)
        m1[i] = 0xff00ff00;
    D3D11_TEXTURE2D_DESC td = {4,
                               4,
                               3,
                               1,
                               DXGI_FORMAT_R8G8B8A8_UNORM,
                               {1, 0},
                               D3D11_USAGE_DEFAULT,
                               D3D11_BIND_SHADER_RESOURCE};
    D3D11_SUBRESOURCE_DATA sd[3] = {{tx, 16}, {m1, 8}, {m2, 4}};
    ID3D11Texture2D *t2;
    HR(D->CreateTexture2D(&td, sd, &t2));
    ID3D11ShaderResourceView *sv;
    HR(D->CreateShaderResourceView(t2, 0, &sv));
    ID3D11SamplerState *point = sampler(D3D11_FILTER_MIN_MAG_MIP_POINT);
    C->PSSetShaderResources(0, 1, &sv);
    C->PSSetSamplers(0, 1, &point);
    C->PSSetShader(PS(ps), 0, 0);
    V full[4];
    memcpy(full, q, sizeof q);
    for (int i = 0; i < 4; i++) {
        full[i].p[0] = full[i].p[0] < 0 ? -1 : 1;
        full[i].p[1] = full[i].p[1] > 0 ? 1 : -1;
        memset(full[i].c, 255, 4);
    }

    C->UpdateSubresource(vb, 0, 0, full, 0, 0);
    T.use();
    C->DrawIndexed(6, 0, 0);
    T.read();
    ok("texture the right way up", T.is(1, 1, 0, 255, 0, 255) & T.is(13, 1, 48, 207, 0, 255) &
                                       T.is(1, 13, 192, 63, 0, 255) &
                                       T.is(14, 14, 240, 15, 0, 255));
    Target S(2, 2);
    S.use();
    C->DrawIndexed(6, 0, 0);
    S.read();
    ok("smaller copy chosen from the mips",
       S.is(0, 0, 0, 255, 0, 255) & S.is(1, 1, 0, 255, 0, 255));

    C->VSSetShader(VF, 0, 0);
    C->IASetInputLayout(0);
    C->PSSetShader(PS(ps_math), 0, 0);
    T.use();
    C->Draw(3, 0);
    T.read();
    bool g = true;
    float arr[4] = {.1f, .2f, .4f, .8f};
    for (int y = 0; y < 16; y++)
        for (int x = 0; x < 16; x++) {
            float a = 0;
            for (int k = 0; k < 10; k++) {
                if (k == x)
                    break;
                if (k & 1)
                    continue;
                a += arr[k & 3];
            }

            unsigned b = ((unsigned)x * 2654435761u) >> 24;
            b ^= __builtin_ctz(x + 1) + __builtin_popcount(y);
            float s = (y & 3) == 0   ? .25f
                      : (y & 3) == 1 ? .5f
                                     : 1,
                  w = (x / 3) * .25f + (y % 5) * .1f;
            g &= T.is(x, y, (int)(fminf(a / 2, 1) * 255 + .5f), b & 255, (int)(s * 255 + .5f),
                      (int)((w - floorf(w)) * 255 + .5f));
            if (!g)
                break;
        }
    ok("numbers, loops, switch, arrays, bits", g);
    C->PSSetShader(PS(ps_load), 0, 0);
    T.use();
    C->Draw(3, 0);
    T.read();
    ok("reading single pixels and sizes",
       T.is(0, 0, 0, 255, 0, 48) & T.is(3, 3, 240, 15, 0, 48) & T.is(5, 0, 16, 239, 0, 48));

    D3D11_TEXTURE2D_DESC dd = {16,
                               16,
                               1,
                               1,
                               DXGI_FORMAT_R24G8_TYPELESS,
                               {1, 0},
                               D3D11_USAGE_DEFAULT,
                               D3D11_BIND_DEPTH_STENCIL | D3D11_BIND_SHADER_RESOURCE};
    ID3D11Texture2D *zt;
    HR(D->CreateTexture2D(&dd, 0, &zt));
    D3D11_DEPTH_STENCIL_VIEW_DESC zd = {DXGI_FORMAT_D24_UNORM_S8_UINT,
                                        D3D11_DSV_DIMENSION_TEXTURE2D};
    ID3D11DepthStencilView *zv;
    HR(D->CreateDepthStencilView(zt, &zd, &zv));
    C->ClearDepthStencilView(zv, D3D11_CLEAR_DEPTH | D3D11_CLEAR_STENCIL, 1, 0);
    C->IASetInputLayout(IL);
    C->VSSetShader(VS, 0, 0);
    C->PSSetShader(PS(ps_flat), 0, 0);
    V z[4];
    memcpy(z, q, sizeof q);
    for (int i = 0; i < 4; i++)
        z[i].p[2] = .25f;
    C->UpdateSubresource(vb, 0, 0, z, 0, 0);
    T.use(zv);
    C->DrawIndexed(6, 0, 0);
    for (int i = 0; i < 4; i++) {
        z[i] = full[i];
        z[i].p[2] = .75f;
        z[i].c[0] = 0;
    }

    C->UpdateSubresource(vb, 0, 0, z, 0, 0);
    C->DrawIndexed(6, 0, 0);
    T.read();
    ok("near things cover far things", T.is(3, 3, 255, 0, 0, 255) & T.is(12, 12, 0, 255, 255, 255));
    D3D11_SHADER_RESOURCE_VIEW_DESC sr = {DXGI_FORMAT_R24_UNORM_X8_TYPELESS,
                                          D3D11_SRV_DIMENSION_TEXTURE2D};
    sr.Texture2D.MipLevels = 1;
    ID3D11ShaderResourceView *zs;
    HR(D->CreateShaderResourceView(zt, &sr, &zs));
    ID3D11SamplerState *cs =
        sampler(D3D11_FILTER_COMPARISON_MIN_MAG_MIP_POINT, D3D11_COMPARISON_LESS_EQUAL);
    C->OMSetRenderTargets(0, 0, 0);
    C->PSSetShaderResources(1, 1, &zs);
    C->PSSetSamplers(1, 1, &cs);
    C->VSSetShader(VF, 0, 0);
    C->IASetInputLayout(0);
    C->PSSetShader(PS(ps_shadow), 0, 0);
    T.use();
    C->Draw(3, 0);
    T.read();
    ok("shadow map test", T.is(3, 3, 0, 0, 0, 255) & T.is(12, 12, 255, 255, 255, 255));

    D3D11_BLEND_DESC bd = {};
    bd.RenderTarget[0] = {TRUE,
                          D3D11_BLEND_SRC_ALPHA,
                          D3D11_BLEND_INV_SRC_ALPHA,
                          D3D11_BLEND_OP_ADD,
                          D3D11_BLEND_ONE,
                          D3D11_BLEND_ZERO,
                          D3D11_BLEND_OP_ADD,
                          7};
    ID3D11BlendState *bs;
    HR(D->CreateBlendState(&bd, &bs));
    for (int i = 0; i < 4; i++) {
        z[i] = full[i];
        z[i].c[3] = 128;
        z[i].c[1] = 0;
    }

    C->UpdateSubresource(vb, 0, 0, z, 0, 0);
    C->IASetInputLayout(IL);
    C->VSSetShader(VS, 0, 0);
    C->PSSetShader(PS(ps_flat), 0, 0);
    T.use();
    float blue[4] = {0, 1, 0, 1};
    C->ClearRenderTargetView(T.v, blue);
    C->OMSetBlendState(bs, 0, ~0u);
    C->DrawIndexed(6, 0, 0);
    C->OMSetBlendState(0, 0, ~0u);
    T.read();
    ok("see-through blending and colour mask", T.is(5, 5, 128, 127, 128, 255));

    ID3D11GeometryShader *gs;
    HR(D->CreateGeometryShader(gs_code, sizeof gs_code, 0, &gs));
    V pt = {{.5f, .5f, .5f}, {0, 0}, {0, 0, 255, 255}};
    C->UpdateSubresource(vb, 0, 0, &pt, 0, 0);
    D3D11_BOX one = {0, 0, 0, sizeof pt, 1, 1};
    C->UpdateSubresource(vb, 0, &one, &pt, 0, 0);
    C->GSSetShader(gs, 0, 0);
    C->PSSetShader(PS(ps_gs), 0, 0);
    C->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_POINTLIST);
    T.use();
    C->Draw(1, 0);
    C->GSSetShader(0, 0, 0);
    C->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    T.read();
    ok("geometry shader",
       T.is(12, 4, 0, 0, 255, 255) & T.is(12, 9, 0, 0, 0, 0) & T.is(4, 4, 0, 0, 0, 0));

    struct R {
        unsigned n;
        float v[2];
    } in[16];

    for (int i = 0; i < 16; i++)
        in[i] = {(unsigned)i, {(float)(i * i), 4}};
    ID3D11Buffer *si = buf(in, sizeof in, D3D11_BIND_SHADER_RESOURCE, D3D11_USAGE_DEFAULT,
                           D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, 12),
                 *so = buf(0, sizeof in, D3D11_BIND_UNORDERED_ACCESS, D3D11_USAGE_DEFAULT,
                           D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, 12),
                 *rw = buf(0, 256, D3D11_BIND_UNORDERED_ACCESS, D3D11_USAGE_DEFAULT,
                           D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS),
                 *rb = buf(0, 256, 0, D3D11_USAGE_STAGING);
    ID3D11ShaderResourceView *siv;
    HR(D->CreateShaderResourceView(si, 0, &siv));
    ID3D11UnorderedAccessView *uv[3];
    HR(D->CreateUnorderedAccessView(so, 0, &uv[0]));
    D3D11_UNORDERED_ACCESS_VIEW_DESC ud = {DXGI_FORMAT_R32_TYPELESS, D3D11_UAV_DIMENSION_BUFFER};
    ud.Buffer = {0, 64, D3D11_BUFFER_UAV_FLAG_RAW};
    HR(D->CreateUnorderedAccessView(rw, &ud, &uv[1]));
    td = {16,
          16,
          1,
          1,
          DXGI_FORMAT_R8G8B8A8_UNORM,
          {1, 0},
          D3D11_USAGE_DEFAULT,
          D3D11_BIND_UNORDERED_ACCESS};
    ID3D11Texture2D *it;
    HR(D->CreateTexture2D(&td, 0, &it));
    HR(D->CreateUnorderedAccessView(it, 0, &uv[2]));
    UINT zero[4] = {0, 0, 0, 0};
    C->ClearUnorderedAccessViewUint(uv[1], zero);
    ID3D11ComputeShader *c;
    HR(D->CreateComputeShader(cs_code, sizeof cs_code, 0, &c));
    C->CSSetShader(c, 0, 0);
    C->CSSetShaderResources(0, 1, &siv);
    C->CSSetUnorderedAccessViews(0, 3, uv, 0);
    C->Dispatch(2, 1, 1);
    D3D11_MAPPED_SUBRESOURCE m;
    bool k = true;
    unsigned sum = 0;
    C->CopySubresourceRegion(rb, 0, 0, 0, 0, so, 0, 0);
    HR(C->Map(rb, 0, D3D11_MAP_READ, 0, &m));
    R *r = (R *)m.pData;
    for (int i = 0; i < 16; i++) {
        unsigned w = i * 3 + (i < 8 ? 28 : 92);
        sum += w;
        if (r[i].n != w || fabsf(r[i].v[0] - 2 * i) > .01f || r[i].v[1] != 2.5f) {
            k = false;
            printf("     item %d: %u %g %g\n", i, r[i].n, r[i].v[0], r[i].v[1]);
        }
    }

    C->Unmap(rb, 0);
    ok("compute shader", k);
    C->CopyResource(rb, rw);
    HR(C->Map(rb, 0, D3D11_MAP_READ, 0, &m));
    unsigned *w = (unsigned *)m.pData;
    float f5 = ((float *)m.pData)[2 + 5];
    ok("adding from many threads at once", w[0] == sum && w[1] == 105 && fabsf(f5 - 10) < .01f);
    C->Unmap(rb, 0);
    C->CopyResource(T.t, it);
    T.read();
    ok("compute shader draws a picture", T.is(8, 0, 128, 128, 255, 255));

    D3D11_BOX b = {4, 4, 0, 8, 8, 1};
    T.use();
    C->CopySubresourceRegion(T.t, 0, 10, 2, 0, it, 0, &b);
    T.read();
    ok("copying nothing but the box", T.is(9, 2, 0, 0, 0, 0));
    td.Usage = D3D11_USAGE_DYNAMIC;
    td.BindFlags = D3D11_BIND_SHADER_RESOURCE;
    td.CPUAccessFlags = D3D11_CPU_ACCESS_WRITE;
    ID3D11Texture2D *dt;
    HR(D->CreateTexture2D(&td, 0, &dt));
    HR(C->Map(dt, 0, D3D11_MAP_WRITE_DISCARD, 0, &m));
    for (int y = 0; y < 16; y++)
        for (int x = 0; x < 16; x++)
            ((unsigned *)((char *)m.pData + y * m.RowPitch))[x] = 0xff000000 | x << 4 | y << 12;
    C->Unmap(dt, 0);
    C->CopyResource(T.t, dt);
    T.read();
    ok("textures changed by the CPU", T.is(3, 9, 48, 144, 0, 255));
    D3D11_QUERY_DESC qd = {D3D11_QUERY_OCCLUSION};
    ID3D11Query *oq;
    HR(D->CreateQuery(&qd, &oq));
    C->UpdateSubresource(vb, 0, 0, q, 0, 0);
    C->PSSetShader(PS(ps_flat), 0, 0);
    T.use();
    C->Begin(oq);
    C->DrawIndexed(6, 0, 0);
    C->End(oq);
    UINT64 n = 0;
    while (C->GetData(oq, &n, 8, 0) == S_FALSE)
        Sleep(0);
    ok("counting visible pixels", n == 64);

    td = {16,
          16,
          1,
          1,
          DXGI_FORMAT_R8G8B8A8_UNORM,
          {4, 0},
          D3D11_USAGE_DEFAULT,
          D3D11_BIND_RENDER_TARGET};
    ID3D11Texture2D *mt;
    HR(D->CreateTexture2D(&td, 0, &mt));
    ID3D11RenderTargetView *mv;
    HR(D->CreateRenderTargetView(mt, 0, &mv));
    T.use();
    C->OMSetRenderTargets(1, &mv, 0);
    float k0[4] = {0, 0, 0, 1};
    C->ClearRenderTargetView(mv, k0);
    C->Draw(3, 0);
    C->ResolveSubresource(T.t, 0, mt, 0, DXGI_FORMAT_R8G8B8A8_UNORM);
    T.read();
    int mid = 0;
    for (int i = 0; i < 256; i++)
        mid += T.px[i * 4] > 20 && T.px[i * 4] < 235;
    ok("smooth edges", mid >= 4 && T.is(1, 1, 255, 0, 0, 255));
    HRESULT e = D->CreatePixelShader("nonsense", 8, 0, (ID3D11PixelShader **)&k);
    ok("bad shader is refused", FAILED(e));
    IUnknown *q1 = 0;
    ok("asking for other interfaces",
       t2->QueryInterface(__uuidof(ID3D11Resource), (void **)&q1) == S_OK && q1 &&
           t2->QueryInterface(__uuidof(ID3D11Buffer), (void **)&q1) == E_NOINTERFACE);

    HANDLE th[4];
    for (auto &h : th)
        h = CreateThread(
            0, 0,
            [](void *) -> DWORD {
                for (int i = 0; i < 200; i++) {
                    unsigned p[16];
                    memset(p, i, sizeof p);
                    D3D11_TEXTURE2D_DESC d = {4,
                                              4,
                                              1,
                                              1,
                                              DXGI_FORMAT_R8G8B8A8_UNORM,
                                              {1, 0},
                                              D3D11_USAGE_DEFAULT,
                                              D3D11_BIND_SHADER_RESOURCE};
                    D3D11_SUBRESOURCE_DATA s = {p, 16};
                    ID3D11Texture2D *t;
                    ID3D11ShaderResourceView *v;
                    if (D->CreateTexture2D(&d, &s, &t) || D->CreateShaderResourceView(t, 0, &v))
                        return 1;
                    v->Release();
                    t->Release();
                }

                return 0;
            },
            0, 0, 0);
    for (int i = 0; i < 300; i++) {
        T.use();
        C->DrawIndexed(6, 0, 0);
    }
    DWORD code, all = 0;
    for (auto h : th) {
        WaitForSingleObject(h, INFINITE);
        GetExitCodeThread(h, &code);
        all += code;
    }

    T.read();
    ok("loading on other threads", all == 0 && T.is(2, 2, 255, 0, 0, 255));
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_DESTROY || (m == WM_KEYDOWN && w == VK_ESCAPE))
        PostQuitMessage(0);
    return DefWindowProcA(h, m, w, l);
}

static int window(int frames) {
    WNDCLASSA wc = {};
    wc.lpfnWndProc = proc;
    wc.lpszClassName = "dx11";
    RegisterClassA(&wc);
    HWND h = CreateWindowA("dx11", "yx DirectX 11", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 960,
                           600, 0, 0, 0, 0);
    IDXGIFactory *f;
    HR(CreateDXGIFactory(__uuidof(IDXGIFactory), (void **)&f));
    DXGI_SWAP_CHAIN_DESC sd = {};
    sd.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.SampleDesc.Count = 1;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.BufferCount = 2;
    sd.OutputWindow = h;
    sd.Windowed = TRUE;
    IDXGISwapChain *sc;
    HR(f->CreateSwapChain(D, &sd, &sc));
    V v[24];
    unsigned short ix[36];
    int n = 0;
    for (int a = 0; a < 3; a++)
        for (int s = -1; s < 2; s += 2) {
            int b = n * 4;
            for (int i = 0; i < 4; i++) {
                float u = i & 1 ? 1 : -1, w = i & 2 ? 1 : -1;
                V &x = v[b + i];
                x.p[a] = s;
                x.p[(a + 1) % 3] = u;
                x.p[(a + 2) % 3] = w;
                x.uv[0] = (u + 1) / 2;
                x.uv[1] = (w + 1) / 2;
                for (int c = 0; c < 3; c++)
                    x.c[c] = c == a ? 255 : s > 0 ? 160 : 60;
                x.c[3] = 255;
            }

            int o[6] = {0, 1, 2, 2, 1, 3};
            for (int i = 0; i < 6; i++)
                ix[n * 6 + i] = b + (s > 0 ? o[i] : o[5 - i]);
            n++;
        }
    ID3D11Buffer *vb = buf(v, sizeof v, D3D11_BIND_VERTEX_BUFFER),
                 *ib = buf(ix, sizeof ix, D3D11_BIND_INDEX_BUFFER),
                 *cb = buf(0, sizeof(Frame), D3D11_BIND_CONSTANT_BUFFER, D3D11_USAGE_DYNAMIC);
    static unsigned tx[64 * 64];
    for (int i = 0; i < 4096; i++)
        tx[i] = ((i / 8 ^ i / 512) & 1) ? 0xffffffff : 0xffb0b0b0;
    D3D11_TEXTURE2D_DESC td = {64,
                               64,
                               1,
                               1,
                               DXGI_FORMAT_R8G8B8A8_UNORM,
                               {1, 0},
                               D3D11_USAGE_DEFAULT,
                               D3D11_BIND_SHADER_RESOURCE};
    D3D11_SUBRESOURCE_DATA d = {tx, 256};
    ID3D11Texture2D *t;
    HR(D->CreateTexture2D(&td, &d, &t));
    ID3D11ShaderResourceView *sv;
    HR(D->CreateShaderResourceView(t, 0, &sv));
    ID3D11SamplerState *lin = sampler(D3D11_FILTER_MIN_MAG_MIP_LINEAR);
    ID3D11PixelShader *ps = PS(ps);
    ID3D11RenderTargetView *rt = 0;
    ID3D11DepthStencilView *zv = 0;
    int W = 0, H = 0;
    LARGE_INTEGER q, a, b;
    QueryPerformanceFrequency(&q);
    QueryPerformanceCounter(&a);
    int i = 0;
    for (; frames == 0 || i < frames; i++) {
        MSG m;
        while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) {
            if (m.message == WM_QUIT)
                goto end;
            TranslateMessage(&m);
            DispatchMessageA(&m);
        }

        RECT r;
        GetClientRect(h, &r);
        if (r.right != W || r.bottom != H) {
            W = r.right;
            H = r.bottom;
            if (rt) {
                rt->Release();
                zv->Release();
            }
            HR(sc->ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, 0));
            ID3D11Texture2D *bb, *z;
            HR(sc->GetBuffer(0, __uuidof(ID3D11Texture2D), (void **)&bb));
            HR(D->CreateRenderTargetView(bb, 0, &rt));
            bb->Release();
            D3D11_TEXTURE2D_DESC zd = {(UINT)W,
                                       (UINT)H,
                                       1,
                                       1,
                                       DXGI_FORMAT_D32_FLOAT,
                                       {1, 0},
                                       D3D11_USAGE_DEFAULT,
                                       D3D11_BIND_DEPTH_STENCIL};
            HR(D->CreateTexture2D(&zd, 0, &z));
            HR(D->CreateDepthStencilView(z, 0, &zv));
            z->Release();
        }

        QueryPerformanceCounter(&b);
        float s = (float)(b.QuadPart - a.QuadPart) / q.QuadPart;
        D3D11_VIEWPORT p = {0, 0, (float)W, (float)H, 0, 1};
        C->RSSetViewports(1, &p);
        C->OMSetRenderTargets(1, &rt, zv);
        float bg[4] = {.05f, .06f, .12f, 1};
        C->ClearRenderTargetView(rt, bg);
        C->ClearDepthStencilView(zv, D3D11_CLEAR_DEPTH, 1, 0);
        UINT st = sizeof(V), o = 0;
        C->IASetInputLayout(IL);
        C->IASetVertexBuffers(0, 1, &vb, &st, &o);
        C->IASetIndexBuffer(ib, DXGI_FORMAT_R16_UINT, 0);
        C->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        C->VSSetShader(VS, 0, 0);
        C->PSSetShader(ps, 0, 0);
        C->VSSetConstantBuffers(0, 1, &cb);
        C->PSSetConstantBuffers(0, 1, &cb);
        C->PSSetShaderResources(0, 1, &sv);
        C->PSSetSamplers(0, 1, &lin);
        for (int k = 0; k < 9; k++) {
            float x = (k % 3 - 1) * 3.2f, y = (k / 3 - 1) * 3.2f, g = s + k, c = cosf(g),
                  n = sinf(g), c2 = cosf(g * .7f), n2 = sinf(g * .7f), as = (float)H / W * 1.6f;
            float R[3][3] = {{c, 0, n}, {n2 * n, c2, -n2 * c}, {-c2 * n, n2, c2 * c}}, z = 13,
                  near_ = 1, far_ = 50, A = far_ / (far_ - near_), B = -near_ * A;
            float M[16] = {R[0][0] * as,   R[0][1] * as,   R[0][2] * as,   x * as,
                           R[1][0] * 1.6f, R[1][1] * 1.6f, R[1][2] * 1.6f, y * 1.6f,
                           R[2][0] * A,    R[2][1] * A,    R[2][2] * A,    z * A + B,
                           R[2][0],        R[2][1],        R[2][2],        z};
            frame(cb, M);
            C->DrawIndexed(36, 0, 0);
        }

        HR(sc->Present(0, 0));
    }

end:
    QueryPerformanceCounter(&b);
    printf("%d frames, %.0f per second\n", i, i * (double)q.QuadPart / (b.QuadPart - a.QuadPart));
    return 0;
}

int main(int n, char **a) {
    D3D_FEATURE_LEVEL l;
    HR(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &D, &l, &C));
    IDXGIFactory1 *f;
    HR(CreateDXGIFactory1(__uuidof(IDXGIFactory1), (void **)&f));
    IDXGIAdapter1 *ad;
    HR(f->EnumAdapters1(0, &ad));
    DXGI_ADAPTER_DESC1 ds;
    ad->GetDesc1(&ds);
    printf("%ls, %d MB, level %x\n", ds.Description, (int)(ds.DedicatedVideoMemory >> 20), l);
    setup();
    if (n > 1 && !strcmp(a[1], "window"))
        return window(n > 2 ? atoi(a[2]) : 0);
    test();
    printf(bad ? "%d tests failed\n" : "all good\n", bad);
    fflush(stdout);
    return bad ? 1 : 0;
}
