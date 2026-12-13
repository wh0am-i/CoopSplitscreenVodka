// SPDX-License-Identifier: GPL-3.0-or-later
#include "menu_bitmap.hpp"

#include <algorithm>
#include <cstring>

namespace coop {
namespace {
void fill(HDC canvas, RECT area, COLORREF color) {
    const HBRUSH brush = CreateSolidBrush(color);
    if (!brush) return;
    FillRect(canvas, &area, brush);
    DeleteObject(brush);
}

void label(HDC canvas, int y, const wchar_t* text, int length, COLORREF color) {
    RECT area{22, y, menu_width - 16, y + 24};
    SetTextColor(canvas, color);
    DrawTextW(canvas, text, length, &area, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
}

void label(HDC canvas, int y, const std::array<char, 80>& text, COLORREF color) {
    const auto length = static_cast<int>(std::find(text.begin(), text.end(), '\0') - text.begin());
    if (!length) return;
    wchar_t wide[80]{};
    const int count = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text.data(), length, wide, 80);
    if (count > 0) label(canvas, y, wide, count, color);
}
}

std::vector<std::uint32_t> MenuBitmap(const MenuFrame& menu) {
    BITMAPINFO info{};
    info.bmiHeader.biSize = sizeof(info.bmiHeader);
    info.bmiHeader.biWidth = menu_width;
    info.bmiHeader.biHeight = -static_cast<LONG>(menu_height);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    const HDC canvas = CreateCompatibleDC(nullptr);
    if (!canvas) return {};
    void* bits = nullptr;
    const HBITMAP bitmap = CreateDIBSection(canvas, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
    if (!bitmap) { DeleteDC(canvas); return {}; }
    const auto old_bitmap = SelectObject(canvas, bitmap);
    const auto title = CreateFontW(-25, 0, 0, 0, FW_SEMIBOLD, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH, L"Segoe UI");
    const auto body = CreateFontW(-17, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH, L"Segoe UI");
    const auto old_font = SelectObject(canvas, title ? title : GetStockObject(DEFAULT_GUI_FONT));

    constexpr auto white = RGB(239, 244, 248);
    constexpr auto muted = RGB(176, 192, 205);
    constexpr auto accent = RGB(109, 219, 204);
    fill(canvas, {0, 0, menu_width, menu_height}, RGB(20, 25, 34));
    fill(canvas, {0, 0, 4, menu_height}, RGB(74, 208, 188));
    fill(canvas, {4, 0, menu_width, 50}, RGB(29, 38, 48));
    SetBkMode(canvas, TRANSPARENT);
    label(canvas, 12, L"Local Co-op", -1, white);
    SelectObject(canvas, body ? body : GetStockObject(DEFAULT_GUI_FONT));
    for (unsigned row = 0; row < 3; ++row) {
        const int y = 60 + 32 * row;
        if (menu.selected == row + 1) fill(canvas, {14, y - 3, menu_width - 12, y + 25}, RGB(43, 65, 78));
        label(canvas, y, menu.lines[row], white);
    }
    label(canvas, 163, menu.lines[3], accent);
    label(canvas, 186, menu.lines[4], muted);
    label(canvas, 218, L"Arrows / D-pad: navigate or change device", -1, muted);
    label(canvas, 242, L"Enter / A: select    F8 / Esc / B: close", -1, muted);
    GdiFlush();
    std::vector<std::uint32_t> pixels(menu_width * menu_height);
    std::memcpy(pixels.data(), bits, pixels.size() * sizeof(pixels[0]));
    for (auto& pixel : pixels) pixel |= 0xff000000u;

    SelectObject(canvas, old_font);
    SelectObject(canvas, old_bitmap);
    if (body) DeleteObject(body);
    if (title) DeleteObject(title);
    DeleteObject(bitmap);
    DeleteDC(canvas);
    return pixels;
}
}
