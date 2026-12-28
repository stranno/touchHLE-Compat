/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <mfapi.h>
#include <evr.h>
#include <mfplay.h>
#include <SDL.h>
#include <SDL_syswm.h>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <new>

// MFPlay is an OS-provided Media Foundation player. No decoder DLLs or
// alternative player process are shipped. All window operations run on the
// SDL window thread; the callback only publishes playback state.
namespace {
class Callback final : public IMFPMediaPlayerCallback {
    std::atomic<ULONG> refs{1};
public:
    std::atomic<int> state{0};
    std::atomic<HRESULT> error{S_OK};

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid == __uuidof(IUnknown) || iid == __uuidof(IMFPMediaPlayerCallback)) {
            *out = static_cast<IMFPMediaPlayerCallback*>(this);
            AddRef();
            return S_OK;
        }
        return E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() override {
        ULONG remaining = --refs;
        if (!remaining) delete this;
        return remaining;
    }

    void publish(int value) {
        int old = state.load();
        // Completion, skip and failure are terminal.
        while (old >= 0 && old < 3 && !state.compare_exchange_weak(old, value)) {}
    }

    void STDMETHODCALLTYPE OnMediaPlayerEvent(MFP_EVENT_HEADER* event) override {
        if (FAILED(event->hrEvent) || event->eEventType == MFP_EVENT_TYPE_ERROR) {
            error.store(event->hrEvent);
            publish(-1);
        } else if (event->eEventType == MFP_EVENT_TYPE_PLAYBACK_ENDED) {
            publish(3);
        } else if (event->eEventType == MFP_EVENT_TYPE_PLAY) {
            publish(1);
        } else if (event->eEventType == MFP_EVENT_TYPE_PAUSE) {
            publish(2);
        }
    }
};

struct Session {
    HWND parent = nullptr;
    HWND video = nullptr;
    HWND skip = nullptr;
    IMFPMediaPlayer* player = nullptr;
    Callback* callback = nullptr;
    bool uninit_com = false;
    bool mf_started = false;
    decltype(&MFShutdown) shutdown_mf = nullptr;
    int width = 0, height = 0;

    ~Session() {
        if (player) {
            player->Shutdown();
            player->Release();
        }
        if (video) {
            SetWindowLongPtrW(video, GWLP_USERDATA, 0);
            DestroyWindow(video);
        }
        if (callback) callback->Release();
        if (mf_started && shutdown_mf) shutdown_mf();
        if (uninit_com) CoUninitialize();
    }

    void resize() {
        RECT rect{};
        if (!GetClientRect(parent, &rect)) return;
        int w = rect.right - rect.left, h = rect.bottom - rect.top;
        if (w <= 0 || h <= 0 || (w == width && h == height)) return;
        width = w; height = h;
        SetWindowPos(video, HWND_TOP, 0, 0, w, h, SWP_NOACTIVATE);
        if (skip) {
            const int bw = 72, bh = 26;
            SetWindowPos(skip, HWND_TOP, w > bw + 8 ? w - bw - 8 : 0,
                         8, bw, bh, SWP_NOACTIVATE);
        }
        if (player) player->UpdateVideo();
    }
};

LRESULT CALLBACK movie_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    auto* movie = reinterpret_cast<Session*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    switch (msg) {
        case WM_COMMAND:
            if (movie && LOWORD(wp) == 1) {
                movie->callback->publish(4);
                return 0;
            }
            break;
        case WM_KEYDOWN:
            if (movie && wp == VK_ESCAPE) {
                movie->callback->publish(4);
                return 0;
            }
            break;
        case WM_PAINT: {
            PAINTSTRUCT ps;
            BeginPaint(hwnd, &ps);
            if (movie && movie->player) movie->player->UpdateVideo();
            else FillRect(ps.hdc, &ps.rcPaint, reinterpret_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)));
            EndPaint(hwnd, &ps);
            return 0;
        }
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}
} // namespace

extern "C" void* touchhle_movie_start(SDL_Window* window, const uint16_t* path, size_t) {
    SDL_SysWMinfo info{};
    SDL_VERSION(&info.version);
    if (!SDL_GetWindowWMInfo(window, &info) || info.subsystem != SDL_SYSWM_WINDOWS)
        return nullptr;

    auto* movie = new (std::nothrow) Session;
    if (!movie) return nullptr;
    movie->parent = info.info.win.window;
    HRESULT hr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    if (SUCCEEDED(hr)) movie->uninit_com = true;
    else if (hr != RPC_E_CHANGED_MODE) { delete movie; return nullptr; }
    // Resolve Media Foundation at runtime so Windows N without Media Feature
    // Pack can still run the emulator and use simulated movie completion.
    // Keep the DLLs loaded for the process so an asynchronous COM callback
    // can never return into an unloaded module after a movie is closed.
    static HMODULE mfplat = LoadLibraryExW(L"mfplat.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    static HMODULE mfplay = LoadLibraryExW(L"mfplay.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!mfplat || !mfplay) { delete movie; return nullptr; }
    auto startup = reinterpret_cast<decltype(&MFStartup)>(GetProcAddress(mfplat, "MFStartup"));
    movie->shutdown_mf = reinterpret_cast<decltype(&MFShutdown)>(GetProcAddress(mfplat, "MFShutdown"));
    auto create_player = reinterpret_cast<decltype(&MFPCreateMediaPlayer)>(
        GetProcAddress(mfplay, "MFPCreateMediaPlayer"));
    if (!startup || !movie->shutdown_mf || !create_player ||
        FAILED(startup(MF_VERSION, MFSTARTUP_FULL))) { delete movie; return nullptr; }
    movie->mf_started = true;
    movie->callback = new (std::nothrow) Callback;
    if (!movie->callback) { delete movie; return nullptr; }

    HINSTANCE inst = GetModuleHandleW(nullptr);
    WNDCLASSW cls{};
    cls.hInstance = inst;
    cls.lpszClassName = L"touchHLE_native_movie";
    cls.lpfnWndProc = movie_proc;
    cls.hbrBackground = reinterpret_cast<HBRUSH>(GetStockObject(BLACK_BRUSH));
    cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    if (!RegisterClassW(&cls) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
        delete movie; return nullptr;
    }
    movie->video = CreateWindowExW(0, cls.lpszClassName, L"", WS_CHILD | WS_VISIBLE |
        WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 1, 1, movie->parent, nullptr, inst, nullptr);
    if (!movie->video) { delete movie; return nullptr; }
    SetWindowLongPtrW(movie->video, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(movie));
    movie->skip = CreateWindowExW(0, L"BUTTON", L"Skip", WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
        0, 0, 72, 26, movie->video, reinterpret_cast<HMENU>(static_cast<INT_PTR>(1)), inst, nullptr);
    movie->resize();

    static_assert(sizeof(wchar_t) == sizeof(uint16_t), "Windows requires UTF-16 paths");
    hr = create_player(reinterpret_cast<const wchar_t*>(path), TRUE,
                              MFP_OPTION_NONE, movie->callback, movie->video, &movie->player);
    if (FAILED(hr) || !movie->player) {
        SDL_Log("Native movie: MFPlay start failed (0x%08lx)", static_cast<unsigned long>(hr));
        delete movie; return nullptr;
    }
    movie->player->SetAspectRatioMode(MFVideoARMode_PreservePicture);
    movie->player->SetBorderColor(RGB(0, 0, 0));
    return movie;
}

extern "C" int touchhle_movie_poll(void* handle) {
    auto* movie = static_cast<Session*>(handle);
    movie->resize();
    if (GetForegroundWindow() == movie->parent && (GetAsyncKeyState(VK_ESCAPE) & 0x8000))
        movie->callback->publish(4);
    int status = movie->callback->state.load();
    if (status < 0)
        SDL_Log("Native movie: MFPlay error (0x%08lx)", static_cast<unsigned long>(movie->callback->error.load()));
    return status;
}

extern "C" void touchhle_movie_pause(void* handle, int paused) {
    auto* movie = static_cast<Session*>(handle);
    if (movie->callback->state.load() >= 3 || movie->callback->state.load() < 0) return;
    if (paused) movie->player->Pause();
    else movie->player->Play();
}

extern "C" void touchhle_movie_stop(void* handle) {
    delete static_cast<Session*>(handle);
}
