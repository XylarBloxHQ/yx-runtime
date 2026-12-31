#include <windows.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <stdlib.h>

typedef HRESULT(WINAPI *Fn)(LPCVOID, SIZE_T, LPCSTR, const D3D_SHADER_MACRO *, ID3DInclude *,
                            LPCSTR, LPCSTR, UINT, UINT, ID3DBlob **, ID3DBlob **);

int main(int n, char **a) {
    HMODULE m = LoadLibraryA("d3dcompiler_47.dll");
    if (!m) {
        printf("no compiler\n");
        return 1;
    }
    Fn f = (Fn)GetProcAddress(m, "D3DCompile");
    FILE *in = fopen(a[1], "rb"), *out = fopen(a[2], "wb");
    static char src[65536];
    size_t len = fread(src, 1, sizeof src, in);
    const char *l[][2] = {{"vs", "vs_5_0"},        {"ps", "ps_5_0"},      {"ps_flat", "ps_5_0"},
                          {"vs_full", "vs_5_0"},   {"ps_math", "ps_5_0"}, {"ps_load", "ps_5_0"},
                          {"ps_shadow", "ps_5_0"}, {"gs", "gs_5_0"},      {"ps_gs", "ps_5_0"},
                          {"cs", "cs_5_0"}};
    for (int i = 0; i < 10; i++) {
        ID3DBlob *b = 0, *e = 0;
        HRESULT r = f(src, len, "shaders", 0, 0, l[i][0], l[i][1], 0, 0, &b, &e);
        if (e)
            printf("%s: %s\n", l[i][0], (char *)e->lpVtbl->GetBufferPointer(e));
        if (r) {
            printf("%s failed %lx\n", l[i][0], r);
            return 2;
        }
        unsigned char *p = b->lpVtbl->GetBufferPointer(b);
        SIZE_T k = b->lpVtbl->GetBufferSize(b);
        fprintf(out, "static const unsigned char %s_code[] = {", l[i][0]);
        for (SIZE_T j = 0; j < k; j++)
            fprintf(out, "%d,", p[j]);
        fprintf(out, "};\n");
        printf("%s %d bytes\n", l[i][0], (int)k);
    }

    fclose(out);
    return 0;
}
