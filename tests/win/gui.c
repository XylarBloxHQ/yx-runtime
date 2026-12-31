#define UNICODE

#include <windows.h>
#include <math.h>

#define W 640
#define H 400

static unsigned px[W * H];
static int t, mx = 320, my = 200, keys;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_CREATE:
        SetTimer(h, 1, 16, 0);
        return 0;
    case WM_TIMER:
        t++;
        InvalidateRect(h, 0, FALSE);
        return 0;
    case WM_MOUSEMOVE:
        mx = (short)LOWORD(l);
        my = (short)HIWORD(l);
        return 0;
    case WM_LBUTTONDOWN:
        t += 50;
        return 0;
    case WM_KEYDOWN:
        keys++;
        if (w == VK_ESCAPE)
            DestroyWindow(h);
        return 0;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(h, &ps);
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++) {
                float dx = x - mx, dy = y - my, d = sqrtf(dx * dx + dy * dy) + 1,
                      a = d * 0.05f - t * 0.1f;
                int r = (int)(127 + 127 * sinf(a)), g = (int)(127 + 127 * sinf(a + 2)),
                    b = (int)(127 + 127 * sinf(a + 4));
                float k = d < 40 ? 0 : 1;
                px[y * W + x] = (int)(r * k) << 16 | (int)(g * k) << 8 | (int)(b * k);
            }
        BITMAPINFO bi = {0};
        bi.bmiHeader.biSize = sizeof(bi.bmiHeader);
        bi.bmiHeader.biWidth = W;
        bi.bmiHeader.biHeight = -H;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        StretchDIBits(dc, 0, 0, W, H, 0, 0, W, H, px, &bi, DIB_RGB_COLORS, SRCCOPY);
        RECT r = {10, 10, 60, 30};
        HBRUSH br = CreateSolidBrush(RGB(255, 40, 40));
        FillRect(dc, &r, br);
        DeleteObject(br);
        EndPaint(h, &ps);
        return 0;
    }
    case WM_DESTROY:
        PostQuitMessage(keys);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

int WINAPI WinMain(HINSTANCE i, HINSTANCE p, LPSTR c, int s) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = i;
    wc.lpszClassName = L"fallen";
    wc.hCursor = LoadCursorW(0, IDC_ARROW);
    RegisterClassW(&wc);
    RECT r = {0, 0, W, H};
    AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
    HWND h = CreateWindowExW(0, L"fallen", L"Windows app on yx", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                             CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, 0, 0,
                             i, 0);
    ShowWindow(h, s);
    UpdateWindow(h);
    MSG m;
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    return (int)m.wParam;
}
