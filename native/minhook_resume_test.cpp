// SPDX-License-Identifier: GPL-3.0-or-later
#include <windows.h>
#include <MinHook.h>

#include <cstdint>
#include <cstring>

namespace {
using Function = int (*)();
Function original{};
int detour() { return original() + 7; }
}

int main(int argc, char**) {
    // An original function whose first full instruction covers the entry
    // jump, followed by VZEROUPPER. MinHook must resume at the AVX instruction.
    constexpr std::uint8_t code[]{
        0x48, 0x81, 0xec, 0xa0, 0, 0, 0,  // sub rsp, 0xa0
        0xc5, 0xf8, 0x77,                  // vzeroupper
        0x48, 0x81, 0xc4, 0xa0, 0, 0, 0,  // add rsp, 0xa0
        0xb8, 11, 0, 0, 0, 0xc3,           // return 11
    };
    void* target = VirtualAlloc(nullptr, sizeof(code), MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    if (!target) return 1;
    std::memcpy(target, code, sizeof(code));
    DWORD previous = 0;
    if (!VirtualProtect(target, sizeof(code), PAGE_EXECUTE_READ, &previous) ||
        !FlushInstructionCache(GetCurrentProcess(), target, sizeof(code))) return 2;
    if (MH_Initialize() != MH_OK) return 3;
    const auto created = MH_CreateHook(target, reinterpret_cast<void*>(detour),
        reinterpret_cast<void**>(&original));
    if (argc > 1) return created == MH_ERROR_UNSUPPORTED_FUNCTION ? 0 : 4;
    if (created != MH_OK || !original) return 5;
    if (MH_EnableHook(target) != MH_OK) return 6;
    const auto run = reinterpret_cast<Function>(target);
    if (IsProcessorFeaturePresent(PF_AVX_INSTRUCTIONS_AVAILABLE) && run() != 18) return 7;
    if (MH_DisableHook(target) != MH_OK) return 8;
    if (IsProcessorFeaturePresent(PF_AVX_INSTRUCTIONS_AVAILABLE) && run() != 11) return 9;
    if (MH_Uninitialize() != MH_OK) return 10;
    return VirtualFree(target, 0, MEM_RELEASE) ? 0 : 11;
}
