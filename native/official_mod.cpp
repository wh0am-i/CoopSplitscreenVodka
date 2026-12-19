// SPDX-License-Identifier: GPL-3.0-or-later
#include <windows.h>
#include <strsafe.h>

namespace {
bool present(const wchar_t* folder, const wchar_t* relative) {
    wchar_t path[MAX_PATH];
    if (FAILED(StringCchPrintfW(path, MAX_PATH, L"%s\\%s", folder, relative))) return false;
    const auto attr = GetFileAttributesW(path);
    return attr != INVALID_FILE_ATTRIBUTES && !(attr & FILE_ATTRIBUTE_DIRECTORY);
}

// VODKA loads the mods synchronously before it resolves its gamepad backend.
// Only configure this process here. SDL and the input helper start later.
bool configure(HMODULE self) {
    if (GetEnvironmentVariableW(L"COOP_SPLITSCREEN_INPUT_MODULE", nullptr, 0)) return true;
    wchar_t folder[MAX_PATH], adapter[MAX_PATH], module[MAX_PATH];
    const DWORD size = GetModuleFileNameW(self, folder, MAX_PATH);
    if (!size || size >= MAX_PATH) return false;
    auto* file = wcsrchr(folder, L'\\');
    if (!file) return false;
    *file = 0;
    if (!present(folder, L"ScriptHookVI.dll") ||
        !present(folder, L"shvi\\plugins\\CoopSplitscreenStory.asi") ||
        !present(folder, L"shvi\\natives\\1794606036.json") ||
        !present(folder, L"CoopSplitscreen\\coop-splitscreen-vodka-launcher.exe") ||
        !present(folder, L"CoopSplitscreen\\SDL3.dll")) return false;
    if (FAILED(StringCchPrintfW(adapter, MAX_PATH, L"%s\\CoopSplitscreen", folder)) ||
        FAILED(StringCchPrintfW(module, MAX_PATH, L"%s\\SDL3.dll", adapter))) return false;
    return SetEnvironmentVariableW(L"COOP_SPLITSCREEN_INPUT_MODULE", module) &&
        SetEnvironmentVariableW(L"COOP_SPLITSCREEN_OFFICIAL", L"1") &&
        SetEnvironmentVariableW(L"LARP_SDL_PATH", adapter) &&
        SetEnvironmentVariableW(L"LARP_DUALSENSE", L"0") &&
        SetEnvironmentVariableW(L"LARP_MNK", L"0") &&
        SetEnvironmentVariableW(L"LARP_FRAME_GENERATION", L"off");
}
}

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID) {
    return reason != DLL_PROCESS_ATTACH || configure(self);
}
