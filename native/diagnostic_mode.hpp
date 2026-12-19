// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <cstdint>
#include <string_view>

namespace coop {
enum class DiagnosticMode { Off, Routed, Actor, Duplicate, Same, SameReset, Turn, Offset, OffsetSplit, Invalid };

constexpr auto diagnostic_mode(std::wstring_view name) {
    if (name.empty()) return DiagnosticMode::Off;
    if (name == L"routed") return DiagnosticMode::Routed;
    if (name == L"actor") return DiagnosticMode::Actor;
    if (name == L"duplicate") return DiagnosticMode::Duplicate;
    if (name == L"same") return DiagnosticMode::Same;
    if (name == L"same-reset") return DiagnosticMode::SameReset;
    if (name == L"turn") return DiagnosticMode::Turn;
    if (name == L"offset") return DiagnosticMode::Offset;
    if (name == L"offset-split") return DiagnosticMode::OffsetSplit;
    return DiagnosticMode::Invalid;
}

constexpr bool uses_viewport(DiagnosticMode mode) {
    return mode == DiagnosticMode::Same || mode == DiagnosticMode::SameReset ||
        mode == DiagnosticMode::Turn || mode == DiagnosticMode::Offset || mode == DiagnosticMode::OffsetSplit;
}

constexpr bool draws_split(DiagnosticMode mode) {
    return mode == DiagnosticMode::Duplicate || mode == DiagnosticMode::Same ||
        mode == DiagnosticMode::SameReset || mode == DiagnosticMode::OffsetSplit;
}

enum class PoseChange { None, Replace, Turn, Offset };
constexpr PoseChange diagnostic_pose(DiagnosticMode mode) {
    if (mode == DiagnosticMode::Turn) return PoseChange::Turn;
    if (mode == DiagnosticMode::Offset || mode == DiagnosticMode::OffsetSplit) return PoseChange::Offset;
    return PoseChange::None;
}

// Presentation-side age is measured from the copy command, since the SDK
// supplies neither a world tick nor the originating render submission.
struct PresentationSample {
    std::uint64_t generation{}, present{}, at_ms{};
    bool belongs_to(std::uint64_t expected) const { return present && generation == expected; }
};
}
