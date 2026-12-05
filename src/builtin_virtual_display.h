/**
 * @file src/builtin_virtual_display.h
 * @brief Construct the built-in launch modes (Desktop, Second screen, Mirror and Xbox mode) with
 * the same global hooks as configured apps.
 */
#pragma once

#include "launch_modes.h"
#include "process.h"

#include <string>

namespace proc {
  // Keep construction independent of driver availability so the Windows-only
  // catalog entries can be covered by deterministic tests on every platform.
  // xbox_helper is the program that switches Windows into and out of its Xbox mode; only the
  // Xbox mode uses it.
  template<class Expand>
  ctx_t make_builtin_launch_mode(const launch_modes::mode_e mode, const config::sunshine_t &global, Expand &&expand, const std::string_view xbox_helper = {}) {
    ctx_t ctx {};
    ctx.name = launch_modes::name(mode);
    if (mode == launch_modes::mode_e::mirror) {
      // The user's own monitor, as it is: no virtual screen and no layout change.
      ctx.uuid = MIRROR_MODE_UUID;
      ctx.id = std::to_string(launch_modes::mirror_id);
      ctx.image_path = expand("desktop.png");
      ctx.scale_factor = 100;
      ctx.auto_detach = true;
      ctx.exit_timeout = std::chrono::seconds(5);
    } else if (mode == launch_modes::mode_e::second_screen) {
      ctx.uuid = SECOND_SCREEN_MODE_UUID;
      ctx.id = std::to_string(launch_modes::second_screen_id);
      // Keeps the user's monitor on and adds this screen beside it.
      ctx.virtual_display_layout_override = config::video_t::virtual_display_layout_e::extended;
    } else if (mode == launch_modes::mode_e::xbox) {
      ctx.uuid = XBOX_MODE_UUID;
      ctx.id = std::to_string(launch_modes::xbox_id);
      // Like Desktop: Xbox mode shows on one screen only, so this one replaces the user's monitor.
      ctx.virtual_display_layout_override = config::video_t::virtual_display_layout_e::exclusive;
    } else {
      ctx.uuid = VIRTUAL_DISPLAY_UUID;
      ctx.id = std::to_string(launch_modes::desktop_id);
      // One screen that replaces the user's monitor.
      ctx.virtual_display_layout_override = config::video_t::virtual_display_layout_e::exclusive;
    }
    if (launch_modes::uses_virtual_screen(mode)) {
      ctx.image_path = expand("virtual_desktop.png");
      ctx.virtual_display = true;
      ctx.virtual_screen = true;
      ctx.output_name_override = "sunshine:virtual_display";
      ctx.scale_factor = 100;
      ctx.auto_detach = true;
      ctx.exit_timeout = std::chrono::seconds(5);
    }

    // Preparation belongs to the app lifetime, including rollback on failed
    // launch. State hooks belong to stream resume/pause. Retain the desktop
    // after pause, just like a configured desktop, so disconnect does not undo
    // preparation or remove the display before a later resume.
    ctx.prep_cmds.reserve(global.prep_cmds.size());
    for (const auto &cmd : global.prep_cmds) {
      ctx.prep_cmds.emplace_back(expand(cmd.do_cmd), expand(cmd.undo_cmd), bool(cmd.elevated));
    }
    ctx.state_cmds.reserve(global.state_cmds.size());
    for (const auto &cmd : global.state_cmds) {
      ctx.state_cmds.emplace_back(expand(cmd.do_cmd), expand(cmd.undo_cmd), bool(cmd.elevated));
    }
    if (mode == launch_modes::mode_e::xbox && !xbox_helper.empty()) {
      // Windows enters its Xbox mode as the last preparation, once the screen is ready and the
      // user's own commands ran, and leaves it first when the session ends. The helper runs as
      // the user, not elevated: the mode belongs to the user's desktop.
      const auto helper = '"' + std::string(xbox_helper) + '"';
      ctx.prep_cmds.emplace_back(helper + " enter", helper + " exit", false);
    }
    return ctx;
  }

  /** @brief The Desktop launch mode, which kept the former built-in Virtual Display's UUID. */
  template<class Expand>
  ctx_t make_builtin_virtual_display(const config::sunshine_t &global, Expand &&expand) {
    return make_builtin_launch_mode(launch_modes::mode_e::desktop, global, std::forward<Expand>(expand));
  }
}  // namespace proc
