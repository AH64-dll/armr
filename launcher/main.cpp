// ArmrLauncher — native Dear ImGui launcher for the Armr runtime.
//
// Enumerates games/*.profile manifests, renders one card per game, launches
// the profile's probe as `<exe> --game <id> ...`, and streams the child's
// stdout/stderr into a realtime log view inside the same window.
//
// The native UI uses Rust-owned child supervision shared with the CLI.
// It polls bounded log chunks; no independent Win32 spawn/pipe lifetimes.

#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <d3d11.h>
#include <dxgi.h>

#include "imgui.h"
#include "imgui_impl_win32.h"
#include "imgui_impl_dx11.h"
#include "profile_model.h"

#include <algorithm>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <deque>
#include <string>
#include <vector>

#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dwmapi.lib")

extern IMGUI_IMPL_API LRESULT ImGui_ImplWin32_WndProcHandler(
    HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam);

namespace {

// ---------------------------------------------------------------- D3D11 ----

ID3D11Device* g_device = nullptr;
ID3D11DeviceContext* g_context = nullptr;
IDXGISwapChain* g_swapchain = nullptr;
ID3D11RenderTargetView* g_rtv = nullptr;
UINT g_resize_w = 0, g_resize_h = 0;

bool CreateDeviceD3D(HWND hwnd) {
    DXGI_SWAP_CHAIN_DESC sd{};
    sd.BufferCount = 2;
    sd.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.BufferDesc.RefreshRate.Numerator = 60;
    sd.BufferDesc.RefreshRate.Denominator = 1;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.OutputWindow = hwnd;
    sd.SampleDesc.Count = 1;
    sd.Windowed = TRUE;
    sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    const UINT flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    const D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_0,
                                        D3D_FEATURE_LEVEL_10_0};
    D3D_FEATURE_LEVEL got{};
    if (D3D11CreateDeviceAndSwapChain(
            nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, flags, levels, 2,
            D3D11_SDK_VERSION, &sd, &g_swapchain, &g_device, &got,
            &g_context) != S_OK)
        return false;
    ID3D11Texture2D* back = nullptr;
    g_swapchain->GetBuffer(0, IID_PPV_ARGS(&back));
    g_device->CreateRenderTargetView(back, nullptr, &g_rtv);
    back->Release();
    return true;
}

void CleanupDeviceD3D() {
    if (g_rtv) { g_rtv->Release(); g_rtv = nullptr; }
    if (g_swapchain) { g_swapchain->Release(); g_swapchain = nullptr; }
    if (g_context) { g_context->Release(); g_context = nullptr; }
    if (g_device) { g_device->Release(); g_device = nullptr; }
}

void ResizeSwapchain() {
    if (g_resize_w == 0 || g_resize_h == 0) return;
    if (g_rtv) { g_rtv->Release(); g_rtv = nullptr; }
    g_swapchain->ResizeBuffers(0, g_resize_w, g_resize_h,
                               DXGI_FORMAT_UNKNOWN, 0);
    g_resize_w = g_resize_h = 0;
    ID3D11Texture2D* back = nullptr;
    g_swapchain->GetBuffer(0, IID_PPV_ARGS(&back));
    g_device->CreateRenderTargetView(back, nullptr, &g_rtv);
    back->Release();
}

// ------------------------------------------------------------- profiles ----

using GameProfile = armr_launcher::Profile;

// ------------------------------------------------------------ log buffer ---

struct LogLine {
    std::string text;
    bool err = false;
};

struct LogBuffer {
    void Push(std::string line, bool err) {
        constexpr std::size_t kMaxLine = 4096;
        if (line.size() > kMaxLine) {
            line.resize(kMaxLine);
            line += " [clipped]";
        }
        bytes_ += line.size();
        lines_.push_back({std::move(line), err});
        while (lines_.size() > kMaxLines || bytes_ > kMaxBytes) {
            bytes_ -= lines_.front().text.size();
            lines_.pop_front();
        }
        ++version_;
    }
    void Clear() {
        lines_.clear();
        bytes_ = 0;
        ++version_;
    }
    std::uint64_t Version() const { return version_; }
    template <typename F> void ForEach(F&& fn) const {
        for (const LogLine& l : lines_) fn(l);
    }

    static constexpr std::size_t kMaxLines = 2000;
    static constexpr std::size_t kMaxBytes = 2 * 1024 * 1024;
    std::deque<LogLine> lines_;
    std::size_t bytes_ = 0;
    std::uint64_t version_ = 0;
};

// The native UI owns an opaque Rust session, not raw process handles or pipe
// reader threads. The CLI can observe/stop this same recorded host.
struct ChildProcess {
    bool Launch(const std::string& root, const std::string& id,
                const char* timeout, const char* extra,
                std::string& error) {
        if (running_) { error = "A game is already running."; return false; }
        session_.Reset();
        poll_error_.clear();
        running_ = session_.Start(root, id, timeout, extra, error);
        return running_;
    }

    bool Stop(std::string& error) {
        return running_ && session_.Stop(error);
    }

    void Poll(LogBuffer* log, std::string& status) {
        if (!running_) return;
        armr_launcher::SessionPoll result;
        std::string error;
        if (!session_.Poll(result, error)) {
            if (error != poll_error_) {
                log->Push("ERROR: " + error, true);
                poll_error_ = error;
            }
            return;
        }
        poll_error_.clear();
        for (auto& line : result.lines) log->Push(std::move(line.text), line.error);
        if (!result.running) {
            running_ = false;
            status = "Game exited (code " + std::to_string(result.exit_code) + ").";
            log->Push(status, result.exit_code != 0);
            session_.Reset();
        }
    }
    bool running_ = false;

private:
    armr_launcher::Session session_;
    std::string poll_error_;
};

// ------------------------------------------------------------ win32 glue ---

LRESULT WINAPI WndProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (ImGui_ImplWin32_WndProcHandler(hwnd, msg, wp, lp)) return true;
    switch (msg) {
    case WM_SIZE:
        if (g_device != nullptr && wp != SIZE_MINIMIZED) {
            g_resize_w = LOWORD(lp);
            g_resize_h = HIWORD(lp);
        }
        return 0;
    case WM_DESTROY:
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

ImVec4 Rgb(std::uint32_t hex) {
    return ImVec4(((hex >> 16) & 0xff) / 255.f, ((hex >> 8) & 0xff) / 255.f,
                  (hex & 0xff) / 255.f, 1.f);
}

void ApplyTheme() {
    ImGui::StyleColorsDark();
    ImGuiStyle& s = ImGui::GetStyle();
    s.WindowRounding = 8.f;
    s.ChildRounding = 8.f;
    s.FrameRounding = 6.f;
    s.FramePadding = ImVec2(10, 6);
    s.ItemSpacing = ImVec2(10, 8);
    ImVec4* c = s.Colors;
    c[ImGuiCol_WindowBg] = Rgb(0x1E1E2E);
    c[ImGuiCol_ChildBg] = Rgb(0x181825);
    c[ImGuiCol_FrameBg] = Rgb(0x313244);
    c[ImGuiCol_FrameBgHovered] = Rgb(0x45475A);
    c[ImGuiCol_FrameBgActive] = Rgb(0x585B70);
    c[ImGuiCol_Button] = Rgb(0x313244);
    c[ImGuiCol_ButtonHovered] = Rgb(0x45475A);
    c[ImGuiCol_ButtonActive] = Rgb(0x585B70);
    c[ImGuiCol_Text] = Rgb(0xCDD6F4);
    c[ImGuiCol_TextDisabled] = Rgb(0x9399B2);
    c[ImGuiCol_Border] = Rgb(0x45475A);
    c[ImGuiCol_Header] = Rgb(0x313244);
    c[ImGuiCol_HeaderHovered] = Rgb(0x45475A);
    c[ImGuiCol_HeaderActive] = Rgb(0x585B70);
    c[ImGuiCol_ScrollbarBg] = Rgb(0x11111B);
    c[ImGuiCol_ScrollbarGrab] = Rgb(0x45475A);
}

}  // namespace

// ------------------------------------------------------------------ main ---

int WINAPI wWinMain(HINSTANCE inst, HINSTANCE, LPWSTR, int) {
    // Give spawned probes the relocated-heap fast path by default: both entry
    // probes read ARMR_GUEST_HEAP_BASE and move the guest arena into the
    // direct page-table window (~12x faster startup on pvz1). An explicit
    // value already present in the launcher's environment wins, so the
    // variable remains an override for A/B runs from a shell.
    if (GetEnvironmentVariableW(L"ARMR_GUEST_HEAP_BASE", nullptr, 0) == 0)
        SetEnvironmentVariableW(L"ARMR_GUEST_HEAP_BASE", L"0x40000000");

    WNDCLASSEXW wc{sizeof(wc),
                   CS_CLASSDC,
                   WndProc,
                   0, 0,
                   inst,
                   nullptr, nullptr, nullptr, nullptr,
                   L"ArmrLauncher", nullptr};
    RegisterClassExW(&wc);
    HWND hwnd = CreateWindowW(
        wc.lpszClassName, L"ARMR - native Windows game runtime",
        WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 1160, 720,
        nullptr, nullptr, inst, nullptr);
    if (!CreateDeviceD3D(hwnd)) {
        CleanupDeviceD3D();
        UnregisterClassW(wc.lpszClassName, inst);
        return 1;
    }
    ShowWindow(hwnd, SW_SHOWDEFAULT);
    UpdateWindow(hwnd);

    IMGUI_CHECKVERSION();
    ImGui::CreateContext();
    ImGuiIO& io = ImGui::GetIO();
    io.IniFilename = nullptr;
    io.ConfigFlags |= ImGuiConfigFlags_NavEnableKeyboard;
    ApplyTheme();
    ImFont* ui_font = io.Fonts->AddFontDefault();
    ImFont* mono = io.Fonts->AddFontFromFileTTF(
        "C:\\Windows\\Fonts\\consola.ttf", 14.0f);
    if (mono == nullptr) mono = ui_font;

    ImGui_ImplWin32_Init(hwnd);
    ImGui_ImplDX11_Init(g_device, g_context);

    armr_launcher::Library library;
    std::string error;
    const bool have_library = armr_launcher::ReadLibrary(library, error);
    auto& games = library.games;
    std::string status = have_library ? "Ready." : error;
    int selected = games.empty() ? -1 : 0;
    char timeout_buf[32] = {};
    char args_buf[512] = {};
    bool autoscroll = true;
    LogBuffer log;
    for (const auto& diagnostic : library.diagnostics) log.Push(diagnostic, true);
    ChildProcess child;
    std::uint64_t last_log_version = 0;

    if (!games.empty())
        std::snprintf(timeout_buf, sizeof(timeout_buf), "%llu",
                      static_cast<unsigned long long>(
                          games[0].render_timeout));

    bool done = false;
    while (!done) {
        MSG msg;
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if (msg.message == WM_QUIT) done = true;
        }
        if (done) break;
        ResizeSwapchain();
        child.Poll(&log, status);

        ImGui_ImplDX11_NewFrame();
        ImGui_ImplWin32_NewFrame();
        ImGui::NewFrame();

        const ImGuiViewport* vp = ImGui::GetMainViewport();
        ImGui::GetBackgroundDrawList()->AddRectFilled(
            vp->WorkPos,
            ImVec2(vp->WorkPos.x + vp->WorkSize.x,
                   vp->WorkPos.y + vp->WorkSize.y),
            IM_COL32(0x1E, 0x1E, 0x2E, 0xFF));
        ImGui::SetNextWindowPos(vp->WorkPos);
        ImGui::SetNextWindowSize(vp->WorkSize);
        ImGui::Begin("##root", nullptr,
                     ImGuiWindowFlags_NoDecoration |
                         ImGuiWindowFlags_NoMove |
                         ImGuiWindowFlags_NoBringToFrontOnFocus |
                         ImGuiWindowFlags_NoSavedSettings);

        // Header
        ImGui::TextColored(Rgb(0xF5C2E7), "ARMR");
        ImGui::SameLine();
        ImGui::TextDisabled("native Windows game runtime");
        ImGui::SameLine();
        ImGui::Dummy(ImVec2(ImGui::GetContentRegionAvail().x - 1, 0));
        ImGui::Separator();

        const float side_w = 330.f;
        // ------------------------------ left: game cards -----------------
        ImGui::BeginChild("##games", ImVec2(side_w, 0), true);
        ImGui::TextDisabled("GAMES");
        ImGui::Spacing();
        for (int i = 0; i < static_cast<int>(games.size()); ++i) {
            const GameProfile& g = games[i];
            const bool sel = selected == i;
            if (sel) {
                ImGui::PushStyleColor(ImGuiCol_Border, Rgb(0xF5C2E7));
                ImGui::PushStyleVar(ImGuiStyleVar_ChildBorderSize, 2.f);
            }
            ImGui::PushID(i);
            if (ImGui::Selectable("##card", sel,
                                  ImGuiSelectableFlags_AllowOverlap,
                                  ImVec2(0, 74))) {
                selected = i;
                std::snprintf(timeout_buf, sizeof(timeout_buf), "%llu",
                              static_cast<unsigned long long>(
                                  g.render_timeout));
            }
            ImVec2 p = ImGui::GetItemRectMin();
            ImDrawList* dl = ImGui::GetWindowDrawList();
            dl->AddText(ImVec2(p.x + 10, p.y + 8), IM_COL32(0xCD, 0xD6, 0xF4, 0xFF),
                        g.name.c_str());
            dl->AddText(ImVec2(p.x + 10, p.y + 30),
                        g.staged ? IM_COL32(0xA6, 0xE3, 0xA1, 0xFF)
                                 : IM_COL32(0xF3, 0x8B, 0xA8, 0xFF),
                        g.staged ? "ready" : "not imported");
            const std::string sub =
                g.desc.empty() ? g.driver : g.desc;
            dl->AddText(ImVec2(p.x + 10, p.y + 50),
                        IM_COL32(0x93, 0x99, 0xB2, 0xFF), sub.c_str());
            ImGui::PopID();
            if (sel) {
                ImGui::PopStyleVar();
                ImGui::PopStyleColor();
            }
        }
        if (games.empty())
            ImGui::TextWrapped("No games found. Drop a manifest under "
                               "games/<id>.profile.");
        ImGui::EndChild();

        ImGui::SameLine();

        // ------------------------- right: options + log ------------------
        ImGui::BeginChild("##main", ImVec2(0, 0), false);

        ImGui::BeginChild("##opts", ImVec2(0, 118), true);
        const GameProfile* g =
            (selected >= 0 && selected < (int)games.size())
                ? &games[selected]
                : nullptr;
        if (g) {
            ImGui::Text("%s", g->name.c_str());
            ImGui::SameLine();
            ImGui::TextDisabled("id=%s  %s=%s  lib=%s", g->id.c_str(),
                                g->driver.empty() ? "host" : "driver",
                                g->driver.empty() ? g->exe.c_str()
                                                  : g->driver.c_str(),
                                g->root_lib.c_str());
            if (!g->staged) {
                ImGui::TextColored(ImVec4(0.95f, 0.55f, 0.66f, 1.0f),
                                   "Not imported. Run: windows\\Import-ArmrGame.ps1 "
                                   "-Game %s -Package <your .apk/.xapk>",
                                   g->id.c_str());
            }
        } else {
            ImGui::TextDisabled("Select a game.");
        }
        ImGui::SetNextItemWidth(110);
        ImGui::InputText("Render timeout", timeout_buf, sizeof(timeout_buf),
                         ImGuiInputTextFlags_CharsDecimal);
        ImGui::SameLine();
        // Leave room for the label to the right of the field.
        ImGui::SetNextItemWidth(-(ImGui::CalcTextSize("Extra probe args").x +
                                  ImGui::GetStyle().ItemInnerSpacing.x + 4.0f));
        ImGui::InputText("Extra probe args", args_buf, sizeof(args_buf));

        const bool running = child.running_;
        ImGui::BeginDisabled(running || g == nullptr || !g->staged);
        if (ImGui::Button("Launch", ImVec2(120, 30))) {
            log.Clear();
            // Re-read the manifest so profile edits (heap, args, mirrors) take
            // effect on the next launch without restarting the launcher;
            // `games` is otherwise the startup snapshot.
            const std::string want_id = g->id;
            std::string why;
            if (!armr_launcher::ReadLibrary(library, why)) {
                status = why;
                log.Push("ERROR: " + why, true);
            } else {
                for (const auto& diagnostic : library.diagnostics)
                    log.Push(diagnostic, true);
                g = nullptr;
                selected = -1;
                for (int index = 0; index < static_cast<int>(games.size()); ++index) {
                    if (games[index].id == want_id) {
                        selected = index;
                        g = &games[index];
                        break;
                    }
                }
                if (g == nullptr) {
                    status = "Profile removed or invalid: " + want_id;
                    log.Push("ERROR: " + status, true);
                } else {
                    if (child.Launch(library.root, g->id, timeout_buf, args_buf, why)) {
                        status = "Running " + g->id + " ...";
                        log.Push("--- launching " + g->id + " via " + g->exe +
                                 " ---", false);
                    } else {
                        status = why;
                        log.Push("ERROR: " + why, true);
                    }
                }
            }
        }
        ImGui::EndDisabled();
        ImGui::SameLine();
        ImGui::BeginDisabled(!running);
        if (ImGui::Button("Stop", ImVec2(90, 30))) {
            std::string why;
            if (child.Stop(why)) status = "Stopping...";
            else {
                status = why.empty() ? "Game is not running." : why;
                log.Push(status, true);
            }
        }
        ImGui::EndDisabled();
        ImGui::SameLine();
        ImGui::BeginDisabled(running);
        if (ImGui::Button("Refresh games")) {
            const std::string old_id = g ? g->id : std::string();
            std::string why;
            if (armr_launcher::ReadLibrary(library, why)) {
                selected = games.empty() ? -1 : 0;
                for (int index = 0; index < static_cast<int>(games.size()); ++index)
                    if (games[index].id == old_id) selected = index;
                if (selected >= 0)
                    std::snprintf(timeout_buf, sizeof(timeout_buf), "%llu",
                        static_cast<unsigned long long>(games[selected].render_timeout));
                for (const auto& diagnostic : library.diagnostics)
                    log.Push(diagnostic, true);
                status = "Games refreshed.";
            } else {
                status = why;
                log.Push("ERROR: " + why, true);
            }
        }
        ImGui::EndDisabled();
        ImGui::SameLine();
        ImGui::Checkbox("Auto-scroll", &autoscroll);
        ImGui::SameLine();
        if (ImGui::Button("Clear log")) log.Clear();
        ImGui::EndChild();

        // ----------------------------- realtime log ----------------------
        ImGui::BeginChild("##log", ImVec2(0, -30), true,
                          ImGuiWindowFlags_HorizontalScrollbar);
        ImGui::PushFont(mono);
        const std::uint64_t ver = log.Version();
        const bool follow =
            autoscroll && ImGui::GetScrollY() >= ImGui::GetScrollMaxY() - 4.f;
        log.ForEach([](const LogLine& l) {
            if (l.err)
                ImGui::TextColored(Rgb(0xF38BA8), "%s", l.text.c_str());
            else
                ImGui::TextColored(Rgb(0xA6E3A1), "%s", l.text.c_str());
        });
        if (ver != last_log_version && follow) ImGui::SetScrollHereY(1.f);
        last_log_version = ver;
        ImGui::PopFont();
        ImGui::EndChild();

        // ------------------------------ status bar -----------------------
        ImGui::TextDisabled("%s", status.c_str());
        if (running) {
            ImGui::SameLine();
            ImGui::TextColored(Rgb(0xA6E3A1), "  [running]");
        }
        ImGui::EndChild();
        ImGui::End();

        ImGui::Render();
        const float clear[4] = {0x1E / 255.f, 0x1E / 255.f, 0x2E / 255.f, 1.f};
        g_context->OMSetRenderTargets(1, &g_rtv, nullptr);
        g_context->ClearRenderTargetView(g_rtv, clear);
        ImGui_ImplDX11_RenderDrawData(ImGui::GetDrawData());
        g_swapchain->Present(1, 0);
    }

    ImGui_ImplDX11_Shutdown();
    ImGui_ImplWin32_Shutdown();
    ImGui::DestroyContext();
    CleanupDeviceD3D();
    DestroyWindow(hwnd);
    UnregisterClassW(wc.lpszClassName, inst);
    return 0;
}
