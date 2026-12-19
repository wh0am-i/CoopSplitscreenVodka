// SPDX-License-Identifier: GPL-3.0-or-later
// Run beside a staged mods/ directory. No title, ScriptHook or VODKA process.
#include <windows.h>
#include <cstdio>
#include <cstdint>
#include <cstring>

struct Menu { std::uint32_t revision, selected; char lines[7][80]; };
static_assert(sizeof(Menu) == 568);

int main(int argc, char**) {
    SetEnvironmentVariableW(L"COOP_SPLITSCREEN_INPUT_MODULE", nullptr);
    SetEnvironmentVariableW(L"COOP_SPLITSCREEN_VODKA_INPUT", nullptr);
    SetEnvironmentVariableW(L"COOP_SPLITSCREEN_OFFICIAL", nullptr);
    if (argc > 1) SetEnvironmentVariableW(L"COOP_SPLITSCREEN_INPUT_MODULE", L"external");
    if (!LoadLibraryW(L".\\mods\\CoopSplitscreen.dll")) return 1;
    wchar_t path[MAX_PATH]{};
    if (!GetEnvironmentVariableW(L"COOP_SPLITSCREEN_INPUT_MODULE", path, MAX_PATH)) return 2;
    if (argc > 1) return wcscmp(path, L"external") == 0 &&
        !GetEnvironmentVariableW(L"COOP_SPLITSCREEN_OFFICIAL", nullptr, 0) ? 0 : 3;
    wchar_t folder[MAX_PATH]{};
    if (!GetEnvironmentVariableW(L"LARP_SDL_PATH", folder, MAX_PATH) ||
        wcsncmp(folder, path, wcslen(folder)) || wcscmp(path + wcslen(folder), L"\\SDL3.dll")) return 4;
    const auto module = LoadLibraryW(path);
    if (!module) return 5;
    auto init = reinterpret_cast<bool (*)(unsigned)>(GetProcAddress(module, "SDL_Init"));
    auto toggle = reinterpret_cast<void (*)()>(GetProcAddress(module, "coop_splitscreen_vodka_toggle_menu_v1"));
    auto report = reinterpret_cast<void (*)(std::uint16_t, std::uint16_t)>(
        GetProcAddress(module, "coop_splitscreen_vodka_report_story_v1"));
    auto read = reinterpret_cast<int (*)(Menu*, unsigned)>(
        GetProcAddress(module, "coop_splitscreen_vodka_read_menu_v1"));
    if (!init || !read || !toggle || !report) return 6;
    report(0, 1); // ScriptHook can be ready before the first SDL poll.
    if (!init(0x2000)) return 7;
    Menu menu{};
    // A menu snapshot is invalid until the helper publishes its first heartbeat.
    const auto ready = GetTickCount64() + 10000;
    while (!read(&menu, sizeof(menu))) {
        if (GetTickCount64() >= ready) return 8;
        Sleep(20);
    }
    if (menu.selected) return 11;
    for (int i = 0; i < 4; ++i) {
        toggle();
        const auto end = GetTickCount64() + 6000;
        do {
            Sleep(20);
            if (read(&menu, sizeof(menu)) && bool(menu.selected) == !(i & 1)) break;
            if (GetTickCount64() > end) return 9;
        } while (true);
        if (!(i & 1) && (!std::strstr(menu.lines[2], "Test P2") ||
                         !std::strstr(menu.lines[5], "Single view"))) return 10;
        std::printf("toggle %d, selected=%u, action=%s\n", i + 1, menu.selected, menu.lines[2]);
    }
    return 0;
}
