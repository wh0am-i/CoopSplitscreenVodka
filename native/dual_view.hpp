// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <algorithm>
#include <cmath>
#include <cstdint>

namespace coop {
struct Point {
    float x{}, y{}, z{};
};

inline Point operator+(Point a, Point b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
inline Point operator*(Point p, float scale) { return {p.x * scale, p.y * scale, p.z * scale}; }
inline float distance_squared(Point a, Point b) {
    const auto dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z;
    return dx * dx + dy * dy + dz * dz;
}

inline Point shoulder_focus(Point origin, Point head) {
    const float height = head.z - origin.z;
    const float offset = height >= -0.1f && height <= 2.2f && distance_squared(origin, head) < 5.0f
        ? height - 0.22f : 0.65f;
    return origin + Point{0, 0, offset};
}

struct Orbit {
    static constexpr float radius = 4.1f;
    float yaw{};
    float pitch{0.14f};

    void look(float horizontal, float vertical, float seconds) {
        yaw = std::remainder(yaw - horizontal * seconds * 2.25f, 6.2831853f);
        pitch = std::clamp(pitch - vertical * seconds * 1.65f, -0.45f, 1.05f);
    }
    Point forward() const { return {-std::sin(yaw), std::cos(yaw), 0}; }
    Point right() const { return {std::cos(yaw), std::sin(yaw), 0}; }
    Point eye(Point focus) const {
        return focus + forward() * (-radius * std::cos(pitch)) + Point{0, 0, radius * std::sin(pitch)};
    }
};

enum class RenderView : unsigned { Story, P1, P2 };

// A native upscaler context is reused by the game across both views. P1
// and ordinary Story Mode use the same camera and can share its history.
inline bool history_cut(RenderView before, RenderView after) {
    return (before == RenderView::P2) != (after == RenderView::P2);
}

inline float stick(std::int16_t raw) {
    const float n = std::clamp(static_cast<float>(raw) / 32767.0f, -1.0f, 1.0f);
    return std::copysign(std::max(0.0f, (std::abs(n) - 0.18f) / 0.82f), n);
}

struct Slice {
    unsigned top{}, height{};
};
inline Slice horizontal(unsigned height, unsigned side) {
    const unsigned split = height / 2;
    return side == 0 ? Slice{0, split} : Slice{split, height - split};
}

// A stalled render cannot spend the frame budget while there are no presents.
// The longer limit still lets the script release a camera when output stops.
class ViewDeadline {
public:
    void begin(std::uint64_t time, std::uint64_t presents) {
        start_time_ = time;
        start_presents_ = presents;
    }

    std::uint64_t frames(std::uint64_t presents) const { return presents - start_presents_; }

    bool expired(std::uint64_t time, std::uint64_t presents) const {
        const auto elapsed = time - start_time_;
        return elapsed >= 4500 || (elapsed >= 1050 && frames(presents) >= 24);
    }

private:
    std::uint64_t start_time_{}, start_presents_{};
};

// Present samples are eligible only after the script confirmed the expected
// camera and that same ticket was visible to two consecutive present callbacks.
// A fresh ticket always invalidates an observation of the prior camera.
class CaptureGate {
public:
    void reset() { ticket_ = 0; sample_for_ = 0; seen_ = 0; }
    void require_another_frame() { sample_for_ = 0; seen_ = 0; }
    bool ready(std::uint64_t ticket) {
        if (!ticket) { reset(); return false; }
        if (ticket != ticket_) { ticket_ = ticket; seen_ = 0; }
        if (sample_for_ == ticket) return false;
        return ++seen_ >= 2;
    }
    void captured() { sample_for_ = ticket_; }

private:
    std::uint64_t ticket_{}, sample_for_{};
    unsigned seen_{};
};
}
