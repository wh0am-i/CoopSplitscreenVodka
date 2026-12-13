// SPDX-License-Identifier: GPL-3.0-or-later
#include "dual_view.hpp"
#include "player_profile.hpp"
#include "story_state.hpp"

#include <windows.h>
#include <shvi/natives_full.hpp>
#include <shvi/shvi.hpp>

#include <array>
#include <cstdio>

namespace {
namespace N = shvi::nativedb;
using N::Vec3;

// The Rust module publishes input and accepts one result for each menu request.
struct PlayerInput {
    std::uint8_t slot, connected, left_trigger, right_trigger;
    std::uint16_t buttons;
    std::int16_t left_x, left_y, right_x, right_y;
    std::uint16_t reserved;
};
struct InputFrame {
    std::uint32_t sequence, focused;
    std::array<PlayerInput, 4> players;
};
static_assert(sizeof(InputFrame) == 72);
using ReadInputs = int (*)(InputFrame*, std::uint32_t);
using ReportStatus = void (*)(std::uint16_t, std::uint16_t);
using ToggleMenu = void (*)();

enum class Status : std::uint16_t {
    Idle = 1, Adding, Preparing, Split, Removing, NeedStory,
    DeviceLost, SpawnFailed, CameraFailed, LeftStory, Paused, Recovering, ProfileFailed,
};

constexpr auto kBuild = 1794606036u;
constexpr auto kCameraType = 0x019286A9u;          // default_scripted_camera
ReadInputs read_inputs{};
ReportStatus report_status{};
ToggleMenu toggle_menu{};
std::atomic<bool> event_key_held{};
std::atomic<std::uint64_t> last_menu_press{};
const std::uint8_t* game_image{};

coop::Point point(Vec3 v) { return {v.x, v.y, v.z}; }
Vec3 vec(coop::Point p) { return {p.x, p.y, p.z}; }
bool finite(coop::Point p) { return std::isfinite(p.x) && std::isfinite(p.y) && std::isfinite(p.z); }
bool present(shvi_entity_ref ped) { return (ped.lo || ped.hi) && N::ENTITY::DOES_ENTITY_EXIST(ped); }

void log(const char* text) { shvi::api()->log(text); }
enum class Scene { Gameplay, Pause, Frontend };

Scene scene() {
    // Same read-only Story Mode gates as VODKA v0.7.0. The DLL is accepted
    // only for this known game image before these bytes are read.
    const auto* state = static_cast<const volatile std::uint8_t*>(game_image);
    if (state[0x09848c01]) return Scene::Frontend;
    if (state[0x0abbe2e0] || state[0x0abbe2e1] || state[0x07446278]) return Scene::Pause;
    return Scene::Gameplay;
}

bool find_input_module() {
    wchar_t path[32768];
    const DWORD count = GetEnvironmentVariableW(L"COOP_SPLITSCREEN_INPUT_MODULE", path, DWORD(std::size(path)));
    if (count == 0 || count >= std::size(path)) return false;
    const HMODULE module = GetModuleHandleW(path);
    if (!module) return false;
    read_inputs = reinterpret_cast<ReadInputs>(GetProcAddress(module, "coop_splitscreen_vodka_read_inputs_v1"));
    report_status = reinterpret_cast<ReportStatus>(GetProcAddress(module, "coop_splitscreen_vodka_report_story_v1"));
    coop::read_menu = reinterpret_cast<coop::ReadMenu>(GetProcAddress(module, "coop_splitscreen_vodka_read_menu_v1"));
    toggle_menu = reinterpret_cast<ToggleMenu>(GetProcAddress(module, "coop_splitscreen_vodka_toggle_menu_v1"));
    return read_inputs && report_status && coop::read_menu && toggle_menu && coop::RegisterProfileApi(module);
}

void menu_press() {
    const auto now = GetTickCount64();
    auto last = last_menu_press.load();
    // The window event and the present-time poll can see the same press.
    if (now < last || now - last < 150 || !last_menu_press.compare_exchange_strong(last, now)) return;
    toggle_menu();
    log("split: F8 received by game module");
}

void on_key(std::uint32_t vk, int down, void*) {
    if (vk == VK_F8 && !event_key_held.exchange(down != 0) && down) menu_press();
}

class PlayerTwo {
public:
    bool active() const { return camera_ > 0; }
    Status status() const {
        if (status_ == Status::Preparing && coop::composed.load()) return Status::Split;
        return status_;
    }

    void start(std::uint16_t slot, std::uint16_t appearance) {
        const auto p1 = N::PLAYER::PLAYER_PED_ID();
        if (scene() != Scene::Gameplay || !present(p1) || !N::CAM::IS_GAMEPLAY_CAM_RENDERING()) {
            log("split: enter free-roam gameplay before adding P2");
            status_ = Status::NeedStory;
            return;
        }
        const auto position = point(N::ENTITY::GET_ENTITY_COORDS(p1, true));
        const auto forward = point(N::ENTITY::GET_ENTITY_FORWARD_VECTOR(p1));
        const auto heading = N::ENTITY::GET_ENTITY_HEADING(p1);
        const auto spawn = position + coop::Point{forward.y, -forward.x, 0} * 2.5f;
        if (!finite(spawn) || !std::isfinite(heading)) { status_ = Status::SpawnFailed; return; }
        if (!profile_.open(slot, appearance)) {
            log("split: could not open the independent P2 profile for the selected story slot");
            status_ = Status::ProfileFailed;
            return;
        }
        const int result = shvi::api()->ped_create(profile_.model(), spawn.x, spawn.y, spawn.z, heading, 7000, &actor_);
        if (result != SHVI_OK || !present(actor_) || (actor_.lo == p1.lo && actor_.hi == p1.hi)) {
            actor_ = {};
            profile_.abandon();
            char reason[96];
            std::snprintf(reason, sizeof(reason), "split: P2 creation failed (SDK status %d)", result);
            log(reason);
            status_ = Status::SpawnFailed;
            return;
        }
        log("split: new P2 character created");
        if (scene() != Scene::Gameplay) { stop(Status::LeftStory); return; }
        const auto until = GetTickCount64() + 3000;
        while (shvi::api()->script_owner_tick() != SHVI_OK) {
            if (GetTickCount64() >= until || scene() != Scene::Gameplay) {
                log("split: timed out waiting for a camera owner");
                stop(Status::CameraFailed);
                return;
            }
            shvi::wait(0);
        }
        camera_ = N::CAM::CREATE_CAMERA(kCameraType, false);
        if (camera_ <= 0) {
            log("split: P2 camera creation failed");
            stop(Status::CameraFailed);
            return;
        }
        N::PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(actor_, true);
        profile_.apply(actor_, p1);
        if (scene() != Scene::Gameplay) { stop(Status::LeftStory); return; }
        N::CAM::SET_CAM_FOV(camera_, 56.0f);
        orbit_.yaw = heading;
        last_tick_ = GetTickCount64();
        last_task_ = 0;
        retry_at_ = 0;
        recovery_attempts_ = 0;
        have_script_pose_ = false;
        begin_views(last_tick_);
        log("split: P2 orbit camera ready");
    }

    void stop(Status result) {
        result_ = result;
        restore_view();
        if (camera_ <= 0 && !(actor_.lo || actor_.hi)) { status_ = result_; return; }
        const auto until = GetTickCount64() + 2000;
        while (shvi::api()->script_owner_tick() != SHVI_OK && GetTickCount64() < until) shvi::wait(0);
        if (shvi::api()->script_owner_tick() == SHVI_OK) {
            if (camera_ > 0) N::CAM::DESTROY_CAM(camera_, false);
            profile_.save(actor_, true);
            if (present(actor_)) N::PED::DELETE_PED(shvi_p2u(&actor_));
        } else {
            log("split: cleanup will be retried when the game assigns a script owner");
            cleanup_pending_ = true;
            status_ = Status::Removing;
            return;
        }
        camera_ = 0;
        actor_ = {};
        moving_ = false;
        cleanup_pending_ = false;
        status_ = result_;
    }

    void update() {
        if (cleanup_pending_) {
            if (shvi::api()->script_owner_tick() == SHVI_OK) stop(result_);
            return;
        }
        if (!active()) return;
        const auto current_scene = scene();
        if (current_scene == Scene::Pause) {
            if (status_ != Status::Paused) {
                restore_view();
                pause_movement();
                status_ = Status::Paused;
            }
            return;
        }
        if (current_scene != Scene::Gameplay || !present(N::PLAYER::PLAYER_PED_ID()) ||
            !present(actor_) || N::PED::IS_PED_DEAD_OR_DYING(actor_, false)) {
            stop(Status::LeftStory);
            return;
        }
        const auto now = GetTickCount64();
        coop::heartbeat.store(now);
        const auto dt = std::min(0.1f, static_cast<float>(now - last_tick_) * 0.001f);
        last_tick_ = now;
        if (status_ == Status::Paused || status_ == Status::Recovering) {
            if (now < retry_at_) return;
            const auto view = observe_view(false);
            if (view.scripted) {
                release_script_camera();
                retry_at_ = now + 500;
                return;
            }
            if (!view.matches(false)) return;
            begin_views(now);
        }
        InputFrame frame{};
        if (read_inputs(&frame, sizeof(frame)) == 0 || !frame.focused || !frame.players[1].connected) {
            frame = {};
        }
        const auto& input = frame.players[1];
        const bool aim = input.left_trigger > 30;
        coop::p2_aiming.store(aim);
        const auto feet = point(N::ENTITY::GET_ENTITY_COORDS(actor_, true));
        if (!finite(feet)) {
            recover_view(now, "P2 position unavailable");
            return;
        }
        orbit_.look(coop::stick(input.right_x), coop::stick(input.right_y), dt);
        walk(input, feet, now);
        profile_.update(actor_, feet, orbit_, aim, input.right_trigger > 30,
            (input.buttons & 0x8000) != 0, now);

        if (coop::captured.load() == ticket_) {
            if (recovery_attempts_ && ++stable_captures_ == 8) {
                recovery_attempts_ = 0;
                log("split: both views recovered with P2 still present");
            }
            select_next_view(feet);
            return;
        }
        const auto view = observe_view(requested_p2_);
        coop::confirmed.store(view.matches(requested_p2_) ? ticket_ : 0);
        const auto frames = coop::presents.load(std::memory_order_relaxed);
        if (deadline_.expired(now, frames)) {
            char reason[180];
            std::snprintf(reason, sizeof(reason),
                "%s view unconfirmed after %llu presents (scripted=%d, gameplay=%d, pose errors squared P1=%.2f P2=%.2f)",
                requested_p2_ ? "P2" : "P1", static_cast<unsigned long long>(deadline_.frames(frames)),
                int(view.scripted), int(view.gameplay), static_cast<double>(view.gameplay_error),
                static_cast<double>(view.scripted_error));
            recover_view(now, reason);
        }
    }

    bool pending() const { return cleanup_pending_; }
    void reject_device() { status_ = Status::DeviceLost; }

private:
    struct ViewObservation {
        bool gameplay{}, scripted{};
        float gameplay_error{-1.0f}, scripted_error{-1.0f};

        bool matches(bool second) const {
            if (second) return scripted && scripted_error >= 0.0f && scripted_error < 4.0f;
            return coop::gameplay_view_matches(gameplay, scripted, gameplay_error, scripted_error);
        }
    };

    ViewObservation observe_view(bool second) const {
        ViewObservation view;
        view.scripted = N::CAM::IS_CAM_RENDERING(camera_);
        view.gameplay = !second && N::CAM::IS_GAMEPLAY_CAM_RENDERING();
        if (second || (!view.gameplay && !view.scripted && have_script_pose_)) {
            const auto rendered = point(N::CAM::GET_FINAL_RENDERED_CAM_COORD());
            view.scripted_error = coop::distance_squared(rendered, requested_eye_);
            if (!second) view.gameplay_error = coop::distance_squared(rendered,
                point(N::CAM::GET_GAMEPLAY_CAM_COORD()));
        }
        return view;
    }

    void release_script_camera() {
        N::CAM::RENDER_SCRIPT_CAMS(false, false, 0, true, false, 0);
        N::CAM::SET_CAM_ACTIVE(camera_, false);
    }

    void restore_view() {
        coop::display.store(false);
        coop::composed.store(false);
        coop::p2_aiming.store(false);
        coop::confirmed.store(0);
        if (camera_ > 0 && (requested_p2_ || N::CAM::IS_CAM_RENDERING(camera_))) release_script_camera();
        requested_p2_ = false;
    }

    void pause_movement() {
        if (moving_ && present(actor_)) N::TASK::TASK_STAND_STILL(actor_, 250);
        moving_ = false;
    }

    void recover_view(std::uint64_t now, const char* reason) {
        char message[248];
        std::snprintf(message, sizeof(message), "split: %s; restoring P1 and retrying with P2 retained", reason);
        log(message);
        restore_view();
        pause_movement();
        status_ = Status::Recovering;
        retry_at_ = now + (450u << std::min(recovery_attempts_, 3u));
        recovery_attempts_ = std::min(recovery_attempts_ + 1, 4u);
    }

    void select_next_view(coop::Point feet) {
        coop::confirmed.store(0);
        requested_p2_ = !requested_p2_;
        if (requested_p2_) {
            // Hold this exact pose until the renderer acknowledges its ticket.
            requested_eye_ = orbit_.eye(feet);
            have_script_pose_ = true;
            N::CAM::SET_CAM_COORD(camera_, vec(requested_eye_), false);
            N::CAM::POINT_CAM_AT_COORD(camera_, vec(orbit_.focus(feet)));
            N::CAM::SET_CAM_ACTIVE(camera_, true);
            N::CAM::RENDER_SCRIPT_CAMS(true, false, 0, true, false, 0);
        } else {
            release_script_camera();
        }
        next_ticket(GetTickCount64());
    }

    void begin_views(std::uint64_t now) {
        stable_captures_ = 0;
        next_ticket(now);
        status_ = Status::Preparing;
        coop::composed.store(false);
        coop::session.fetch_add(1);
        coop::display.store(true);
    }

    void next_ticket(std::uint64_t now) {
        coop::confirmed.store(0);
        ticket_ = (++generation_ << 1) | std::uint64_t(requested_p2_);
        deadline_.begin(now, coop::presents.load(std::memory_order_relaxed));
    }

    void walk(PlayerInput input, coop::Point feet, std::uint64_t now) {
        const float x = coop::stick(input.left_x), y = coop::stick(input.left_y);
        const float amount = std::hypot(x, y);
        if (amount < 0.04f) {
            if (moving_) N::TASK::TASK_STAND_STILL(actor_, 250);
            moving_ = false;
            return;
        }
        if (moving_ && now - last_task_ < 95) return;
        const float pace = (input.buttons & 0x0040) ? 2.8f : std::max(0.8f, std::min(1.0f, amount) * 1.9f);
        const auto direction = (orbit_.right() * x + orbit_.forward() * y) * (1.0f / amount);
        N::TASK::TASK_GO_TO_COORD_ANY_MEANS(actor_, vec(feet + direction * 2.75f), pace, {}, false, 0, 0.0f);
        last_task_ = now;
        moving_ = true;
    }

    shvi_entity_ref actor_{};
    std::int32_t camera_{};
    std::uint64_t ticket_{}, generation_{}, last_tick_{}, last_task_{}, retry_at_{};
    unsigned recovery_attempts_{}, stable_captures_{};
    bool requested_p2_{}, moving_{}, cleanup_pending_{}, have_script_pose_{};
    Status status_{Status::Idle}, result_{Status::Idle};
    coop::Orbit orbit_{};
    coop::PlayerProfile profile_{};
    coop::Point requested_eye_{};
    coop::ViewDeadline deadline_{};
};

void script(void*) {
    PlayerTwo p2;
    std::uint16_t last_command = 0;
    log("split: use the F8 co-op menu to add or remove P2 in free roam");
    const auto publish = [](std::uint16_t token, Status state) {
        report_status(token, static_cast<std::uint16_t>(state));
    };
    publish(0, Status::Idle);
    for (;;) {
        shvi::wait(0);
        InputFrame frame{};
        if (read_inputs(&frame, sizeof(frame)) != 0 && frame.focused) {
            const auto token = frame.players[1].reserved;
            if ((token >> 1) != 0 && token != last_command) {
                last_command = token;
                if ((token & 1) == 0) {
                    publish(token, Status::Removing);
                    p2.stop(Status::Idle);
                } else if (!p2.active() && !p2.pending()) {
                    const auto& p1 = frame.players[0];
                    const auto& p2_input = frame.players[1];
                    if (p1.slot && p2_input.slot && p1.slot != p2_input.slot &&
                        p1.connected && p2_input.connected) {
                        publish(token, Status::Adding);
                        p2.start(frame.players[2].reserved, frame.players[3].reserved);
                    } else {
                        p2.reject_device();
                    }
                }
            }
        }
        p2.update();
        publish(last_command, p2.status());
    }
}
void poll_menu_input() {
    static bool was_down = false;
    DWORD pid = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &pid);
    const bool down = pid == GetCurrentProcessId() && GetAsyncKeyState(VK_F8) < 0;
    if (down && !was_down) menu_press();
    was_down = down;
}
}

extern "C" SHVI_PLUGIN_EXPORT int shvi_plugin_load(const shvi_api* api) {
    if (!shvi_api_compatible(api) || !SHVI_API_HAS(api, game_image) ||
        !SHVI_API_HAS(api, ped_create) || !SHVI_API_HAS(api, script_owner_tick) ||
        !SHVI_API_HAS(api, present_register) || api->game_build() != kBuild) {
        return SHVI_E_UNSUPPORTED;
    }
    shvi::api() = api;
    std::size_t image_size = 0;
    game_image = static_cast<const std::uint8_t*>(api->game_image(&image_size));
    if (!game_image || image_size != 184995840) return SHVI_E_UNSUPPORTED;
    if (!find_input_module()) {
        log("split: input ABI export unavailable");
        return SHVI_E_NOT_READY;
    }
    if (!coop::ProfileNativesAvailable(api)) {
        log("split: native inventory or damage API unavailable");
        return SHVI_E_UNSUPPORTED;
    }
    coop::poll_menu_key = poll_menu_input;
    for (const char* name : {
        "PLAYER_PED_ID", "DOES_ENTITY_EXIST", "GET_ENTITY_COORDS", "GET_ENTITY_FORWARD_VECTOR",
        "GET_ENTITY_HEADING", "IS_GAMEPLAY_CAM_RENDERING", "CREATE_CAMERA", "SET_CAM_ACTIVE",
        "SET_CAM_COORD", "SET_CAM_FOV", "POINT_CAM_AT_COORD", "RENDER_SCRIPT_CAMS", "DESTROY_CAM",
        "IS_CAM_RENDERING", "GET_FINAL_RENDERED_CAM_COORD", "GET_GAMEPLAY_CAM_COORD",
        "DELETE_PED", "IS_PED_DEAD_OR_DYING",
        "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", "TASK_GO_TO_COORD_ANY_MEANS", "TASK_STAND_STILL",
    }) {
        if (!api->native_exists(shvi::sdk::EngineHash(name))) {
            char message[140];
            std::snprintf(message, sizeof(message), "split: native unavailable: %s", name);
            log(message);
            return SHVI_E_UNSUPPORTED;
        }
    }
    const int result = api->present_register(coop::Present, nullptr);
    if (result != SHVI_OK) return result;
    const int registered = api->script_register(SHVI_THIS_MODULE, script, nullptr);
    if (registered != SHVI_OK) {
        api->present_unregister(coop::Present, nullptr);
        return registered;
    }
    if (api->keyboard_register(on_key, nullptr) != SHVI_OK) {
        log("split: using present-time F8 input");
    }
    return SHVI_OK;
}
