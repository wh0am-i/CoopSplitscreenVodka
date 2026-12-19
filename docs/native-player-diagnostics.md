# Native player diagnostics

Use the launcher with `--diagnostic <mode>`. The same invocation with `--check` validates the package without starting the title. F8 lets you select the two devices. Close F8 and release its navigation buttons before the experiment. In free roam, F7 starts and stops the selected experiment. In `routed`, F7 writes an observation marker. Each launch starts with the experiment off. Launching with no arguments uses the existing prototype.

| Mode | What F7 changes |
|---|---|
| `routed` | Writes a marker while observing input and the primary player |
| `actor` | Spawns or removes the same Abel model used by the baseline. This actor follows the game's default entity behavior and has no Coop profile or control tasks |
| `duplicate` | Copies the same presented frame into both halves |
| `same` | Alternates capture tickets while passing the native camera through unchanged |
| `same-reset` | Repeats `same` with the legacy upscaler reset at view transitions |
| `turn` | Alternates the original viewport and a 90-degree turn, presented full screen |
| `offset` | Alternates the original viewport and a 12 m world-X offset, presented full screen |
| `offset-split` | Uses the `offset` sequence with split composition enabled |

In the split experiments the compositor draws only the captured image. Use a detailed stationary facade and repeat the same controlled turn across modes. Hold the aim input on each assigned device separately, then open and close F8. The second slot is sampled for diagnosis and has no gameplay consumer in these modes.

Compare the launcher's `coop-diag host` records with the ScriptHook log by sequence and monotonic uptime. The launcher records sampled and published triggers and the SDL adapter's ready flag. The ScriptHook log records routed samples and the latest P1 trigger values requested by the host through SDL as `value:sequence`. A value of `-1` indicates that no SDL read was observed. The probe also records the global aim camera flag, observations from the primary player and the temporary actor, and gameplay camera coordinates. The script records the other protagonist as a separate entity and queries only the player index reported by the engine. A missing optional native is recorded as unknown.

Viewport observations report the pose passed to the game's publication call and which hooks ran. Present records contain observed tickets and copy ages. The current callback does not expose the originating submission or world tick. Those fields remain unknown. The reset experiment counts requests seen or injected at dispatch. Effective history use by the backend remains unknown.
