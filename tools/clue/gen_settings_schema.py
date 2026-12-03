#!/usr/bin/env python3
"""Generate src_assets/common/assets/clue/settings_schema.json.

The native app renders its settings pages from this schema (served by the host
over the control pipe as `settings.schema`). The field list below mirrors the
web UI's `settingsCategories` (src_assets/common/assets/web/configs/), reduced
to Windows and to the simple kinds the app renders. English labels come from
the web's English locale files; defaults come from the web's defaults,
cross-checked against the `default_*` structs in src/config.cpp (config.cpp
wins where they disagree, see CONFIG_DEFAULT_OVERRIDES).

Run from the repository root:
    C:/msys64/ucrt64/bin/python3.exe tools/clue/gen_settings_schema.py
"""

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
WEB = ROOT / "src_assets/common/assets/web"
OUT = ROOT / "src_assets/common/assets/clue/settings_schema.json"

UI_LOCALE = json.loads((WEB / "public/assets/locale/ui/en.json").read_text(encoding="utf-8"))
LOCALE = json.loads((WEB / "public/assets/locale/en.json").read_text(encoding="utf-8"))


# ---------------------------------------------------------------- text lookup

def lookup(key):
    """A dotted locale key from ui/en.json, then locale/en.json; None when absent."""
    for root in (UI_LOCALE, LOCALE):
        node = root
        for part in key.split("."):
            if not isinstance(node, dict) or part not in node:
                node = None
                break
            node = node[part]
        if isinstance(node, str):
            # vue-i18n linked messages: "@:other.key"
            return re.sub(r"@:([A-Za-z0-9_.]+)", lambda m: lookup(m.group(1)) or m.group(0), node)
    return None


def clean(text):
    text = re.sub(r"\b(Vibepollo|Vibeshine|Apollo|Sunshine)\b", "ClueHost", text, flags=re.I)
    text = re.sub(r"<br\s*/?>", " ", text)
    text = re.sub(r"<[^>]+>", "", text)
    text = re.sub(r"\s+", " ", text).strip()
    return text


# ---------------------------------------------------------------- sentence case
#
# App copy is US English sentence case. Field and group labels from the web
# locale are often Title Case, so they are rewritten: the first word keeps a
# capital, later words are lowercased unless they are in KEEP_WORDS, part of a
# KEEP_PHRASES phrase, or all caps in the source (two or more letters).
# Option labels are left alone (they are mostly product names).

KEEP_WORDS = {
    "ClueHost", "Windows", "Steam", "Xbox", "DualSense", "DualShock", "Switch", "Pro",
    "Intel", "AMD", "NVIDIA", "NVENC", "AMF", "HEVC", "AV1", "H.264", "HDR", "SDR", "RTX",
    "VSYNC", "VRR", "RTSS", "Reflex", "DS4", "IP", "IPv4", "IPv6", "LAN", "UPnP", "FPS",
    "Hz", "KiB", "MiB", "VHF", "DXGI", "DDX", "ViGEm", "UI", "ID", "Home/Guide",
    "Back/Select", "Alt", "PIN", "AC-3",
    # Product names that appear in the current labels.
    "OpenGL", "Vulkan", "PyroWave", "SyncLimiter", "Moonlight", "GPU", "CPU",
}
# Words kept capitalized only inside these phrases ("Quick" and "Sync" alone are ordinary words).
KEEP_PHRASES = [
    ("Intel", "Quick", "Sync"),
    ("Lossless", "Scaling"),
    ("Remote", "Monitor"),  # feature and app-tile names
    ("Remote", "Input"),
]
WORD_MAP = {"Id": "ID"}

# Explicit labels for anything the rule gets wrong; keyed by setting key or "group:<id>".
LABEL_OVERRIDES = {
    "nvenc_realtime_hags": "Use realtime priority in hardware-accelerated GPU scheduling",
    "sw_preset": "Software preset",
    "sw_tune": "Software tune",
}

_EDGE = re.compile(r"^([^A-Za-z0-9]*)(.*?)([^A-Za-z0-9]*)$")


def _keep_case(core):
    letters = re.sub(r"[^A-Za-z]", "", core)
    return core in KEEP_WORDS or (len(letters) >= 2 and letters.isupper())


def _case_word(core):
    """A non-first word: kept, mapped, or lowercased (parts split on '/' and '-')."""
    if core in WORD_MAP:
        return WORD_MAP[core]
    if _keep_case(core):
        return core
    parts = re.split(r"([/-])", core)
    if len(parts) > 1:
        return "".join(p if p in "/-" else _case_word(p) for p in parts)
    return core.lower()


def _phrase_kept(cores):
    """Indexes of words that sit inside a KEEP_PHRASES phrase."""
    kept = set()
    for phrase in KEEP_PHRASES:
        n = len(phrase)
        for i in range(len(cores) - n + 1):
            if tuple(cores[i:i + n]) == phrase:
                kept.update(range(i, i + n))
    return kept


def sentence_case(text):
    words = text.split(" ")
    split = [_EDGE.match(w).groups() for w in words]
    kept = _phrase_kept([core for _, core, _ in split])
    out = []
    for i, (lead, core, trail) in enumerate(split):
        if i not in kept:
            core = _case_word(core)
        out.append(lead + core + trail)
    result = " ".join(out)
    return result[:1].upper() + result[1:]


def label_problems(text):
    """Capitalized non-first words that the keep rules do not allow (the self-check)."""
    split = [_EDGE.match(w).groups()[1] for w in text.split(" ")]
    kept = _phrase_kept(split)
    bad = []
    for i, core in enumerate(split):
        if i == 0 or i in kept:
            continue
        for part in ([core] if _keep_case(core) else re.split(r"[/-]", core)):
            if part[:1].isupper() and not _keep_case(part):
                bad.append(part)
    return bad


def self_check():
    """The sentence-case rule on known inputs; raises SystemExit on a mismatch."""
    cases = {
        "Maximum Bitrate": "Maximum bitrate",
        "HEVC Support": "HEVC support",
        "Display Id": "Display ID",
        "Audio Sink": "Audio sink",
        "Remote Monitor": "Remote Monitor",
        "Mute Audio On Remote Input": "Mute audio on Remote Input",
        "Remote Desktop": "Remote desktop",
        "Map Right Alt key to Windows key": "Map right Alt key to Windows key",
        "Home/Guide Button Emulation Timeout": "Home/Guide button emulation timeout",
        "Native Pen/Touch Support": "Native pen/touch support",
        "Session History DB Size Limit (MiB)": "Session history DB size limit (MiB)",
        "Use legacy Lossless Scaling detection": "Use legacy Lossless Scaling detection",
        "Intel Quick Sync Support": "Intel Quick Sync support",
        "Quick Sync": "Quick sync",
        "Auto-Activate ClueHost Display": "Auto-activate ClueHost display",
    }
    for given, want in cases.items():
        got = sentence_case(given)
        if got != want:
            raise SystemExit(f"sentence_case({given!r}) = {got!r}, want {want!r}")
        if label_problems(got):
            raise SystemExit(f"self-check flags {got!r}: {label_problems(got)}")


def field_label(key, label_key=None):
    if key in LABEL_OVERRIDES:
        return LABEL_OVERRIDES[key]
    for candidate in ([label_key] if label_key else []) + [
        f"ui.settings.fields.{key}.label",
        f"config.{key}",
    ]:
        text = lookup(candidate)
        if text:
            return sentence_case(clean(text))
    raise SystemExit(f"no English label for {key}")


# Written for ClueHost where the web text only makes sense for the web UI or other platforms.
DESCRIPTION_OVERRIDES = {
    "port": "Choose the base TCP and UDP port that Moonlight connects to.",
    "frame_limiter_provider": "Used by manual limiting and automatic virtual-screen game smoothness. "
                              "Automatic prefers RTSS, then NVIDIA Control Panel.",
    "minimum_fps_target": "Controls idle-frame timing. Defaults to 20 FPS. Zero uses the stream frame "
                          "interval in asynchronous encoders, including PyroWave. Actual frame delivery "
                          "depends on the capture and encoder path.",
    "pyrowave": "Allows PyroWave-capable clients to request PyroWave, an intra-only GPU wavelet codec. "
                "Each frame is coded on its own in well under a millisecond and a lost frame never needs "
                "a keyframe, but a clean picture needs hundreds of Mbps, so use it on wired LANs only. "
                "Critical packets use the PyroWave Critical FEC Percentage setting. Requires a compatible "
                "Vulkan GPU.",
}

# Descriptions that name another setting by its old web label (Title Case, or renamed) name it
# by the app's label instead, lower-cased mid-sentence. check_descriptions flags the rest.
DESCRIPTION_REPLACEMENTS = [
    ("PyroWave Critical FEC Percentage", "PyroWave critical FEC percentage"),
    ("The FEC Percentage setting", "The network recovery (FEC) setting"),
    ("Audio Sink", "audio sink"),
    ("Ping Timeout", "the ping timeout"),
]

# Sentences about other platforms or the web UI do not apply to the Windows native app.
OFF_TOPIC_SENTENCE = re.compile(r"\b(Linux|macOS|Mac|ScreenCaptureKit|Wayland|KDE|Web UI|web UI|WebUI)\b")


def windows_only(text):
    sentences = re.split(r"(?<=[.!?])\s+", text)
    return " ".join(s for s in sentences if not OFF_TOPIC_SENTENCE.search(s)).strip()


def field_description(key, desc_key=None):
    return replace_old_labels(raw_field_description(key, desc_key))


def replace_old_labels(text):
    for old, new in DESCRIPTION_REPLACEMENTS:
        text = text.replace(old, new)
    return text


def raw_field_description(key, desc_key=None):
    if key in DESCRIPTION_OVERRIDES:
        return DESCRIPTION_OVERRIDES[key]
    for candidate in ([desc_key] if desc_key else []) + [
        f"ui.settings.fields.{key}.description_windows",
        f"ui.settings.fields.{key}.description",
        f"config.{key}_desc_windows",
        f"config.{key}_desc",
    ]:
        text = lookup(candidate)
        if text:
            return windows_only(clean(text))
    return ""


def option_label(key, value, label_key):
    if label_key.startswith("="):
        return label_key[1:]
    text = lookup(label_key)
    if text is None:
        raise SystemExit(f"no English label for option {key}={value} ({label_key})")
    return clean(text.replace("{value}", value))


def group_label(group_id, label):
    """An override wins, then an explicit label, then the web group's title."""
    if f"group:{group_id}" in LABEL_OVERRIDES:
        return LABEL_OVERRIDES[f"group:{group_id}"]
    if label:
        return sentence_case(label)
    text = lookup(f"ui.settings.groups.{group_id}.title")
    if not text:
        raise SystemExit(f"no English title for group {group_id}")
    return sentence_case(clean(text))


# ---------------------------------------------------------------- defaults

def parse_ts_defaults(path, name):
    """`key: value,` lines of a `export const <name> ... = { ... };` block."""
    text = path.read_text(encoding="utf-8")
    start = text.index(f"export const {name}")
    body = text[text.index("{", start) + 1:text.index("\n};", start)]
    values = {}
    for m in re.finditer(r"^\s{2}([a-z0-9_]+):\s*(.+?),\s*$", body, re.M):
        raw = m.group(2).strip()
        if raw in ("true", "false"):
            values[m.group(1)] = raw == "true"
        elif raw.startswith("'") and raw.endswith("'"):
            values[m.group(1)] = raw[1:-1]
        else:
            try:
                values[m.group(1)] = int(raw)
            except ValueError:
                try:
                    values[m.group(1)] = float(raw)
                except ValueError:
                    pass  # objects and arrays belong to complex kinds
    return values


DEFAULTS = {}
DEFAULTS.update(parse_ts_defaults(WEB / "configs/extendedSettings.ts", "extendedDefaults"))
DEFAULTS.update(parse_ts_defaults(WEB / "configs/settingsSchema.ts", "settingsDefaults"))

# The web has no default for these, or one that differs from src/config.cpp.
CONFIG_DEFAULT_OVERRIDES = {
    "sunshine_name": "",  # the host uses the computer name when the key is absent
    "dd_manual_refresh_rate": "",
    "dd_snapshot_restore_hotkey": "",
    "nvenc_intra_refresh": "disabled",
    "nvenc_spatial_aq": "disabled",
    "min_log_level": "2",  # release builds; pre-release builds log at debug (1)
}


def default_for(key, kind):
    if key in CONFIG_DEFAULT_OVERRIDES:
        return CONFIG_DEFAULT_OVERRIDES[key]
    if key not in DEFAULTS:
        raise SystemExit(f"no default for {key}")
    value = DEFAULTS[key]
    if kind == "bool":
        if isinstance(value, bool):
            return "enabled" if value else "disabled"
        if value in ("enabled", "disabled"):
            return value
        raise SystemExit(f"bool default for {key} is {value!r}")
    if isinstance(value, bool):
        raise SystemExit(f"non-bool {key} has a bool default")
    if isinstance(value, float):
        return f"{value:g}"
    return str(value)


# ---------------------------------------------------------------- field table

def F(key, kind, options=None, mn=None, mx=None, step=None, label=None, desc=None, vis=None):
    return dict(key=key, kind=kind, options=options, min=mn, max=mx, step=step,
                label=label, desc=desc, vis=vis)


def B(key, **kw):
    return F(key, "bool", **kw)


def I(key, mn=None, mx=None, step=None, **kw):
    return F(key, "int", mn=mn, mx=mx, step=step, **kw)


def T(key, **kw):
    return F(key, "text", **kw)


def S(key, options, **kw):
    return F(key, "select", options=options, **kw)


CODEC_OPTIONS = [
    ("0", "_common.auto"),
    ("1", "_common.disabled"),
    ("2", "ui.settings.options.codec.eight_bit"),
    ("3", "ui.settings.options.codec.hdr_ten_bit"),
]
DISPLAY_PREPARATION = [
    ("verify_only", "ui.settings.options.display_preparation.verify_only"),
    ("ensure_active", "ui.settings.options.display_preparation.ensure_active"),
    ("ensure_primary", "ui.settings.options.display_preparation.ensure_primary"),
    ("ensure_only_display", "ui.settings.options.display_preparation.ensure_only"),
    ("disabled", "_common.disabled"),
]
GAMEPADS_WINDOWS = [
    ("auto", "_common.auto"),
    ("x360", "config.gamepad_x360"),
    ("ds4", "config.gamepad_ds4"),
    ("vhf", "config.gamepad_vhf"),
    ("vhf_xbox", "config.gamepad_vhf_xbox"),
    ("vhf_xbox_one", "config.gamepad_vhf_xbox_one"),
    ("vhf_ds4", "config.gamepad_vhf_ds4"),
    ("vhf_ds5", "config.gamepad_vhf_ds5"),
    ("usbip_ds5", "config.gamepad_usbip_ds5"),
    ("vhf_switch", "config.gamepad_vhf_switch"),
    ("vhf_steam", "config.gamepad_vhf_steam"),
]
ENCRYPTION = [
    ("0", "_common.disabled"),
    ("1", "ui.settings.options.encryption.optional"),
    ("2", "ui.settings.options.encryption.required"),
]

# Fractional values (refresh rate, haptics gain, fps targets) are `text`: the
# app's `int` kind is integers only.
SECTIONS = [
    ("video", "Video", [
        ("codecs", "Codecs", [
            S("hevc_mode", CODEC_OPTIONS),
            S("av1_mode", CODEC_OPTIONS),
        ]),
        ("bitrate", "Bitrate", [
            I("max_bitrate", 0, None, 1),
        ]),
    ]),
    ("display", "Display", [
        ("target", "Target display", [
            S("dd_configuration_option", DISPLAY_PREPARATION, label="config.dd_configuration_option",
              desc="ui.settings.fields.dd_configuration_option.description"),
            F("output_name", "display_output"),
            F("adapter_name", "display_adapter"),
        ]),
        ("mode", "Resolution, refresh rate and HDR", [
            S("dd_resolution_option", [
                ("auto", "ui.settings.options.resolution.auto"),
                ("disabled", "ui.settings.options.resolution.preserve"),
                ("manual", "ui.settings.options.resolution.manual"),
            ]),
            T("dd_manual_resolution", vis=("dd_resolution_option", "manual")),
            S("dd_refresh_rate_option", [
                ("auto", "ui.settings.options.refresh.auto"),
                ("prefer_highest", "ui.settings.options.refresh.highest"),
                ("disabled", "ui.settings.options.refresh.preserve"),
                ("manual", "ui.settings.options.refresh.manual"),
            ]),
            T("dd_manual_refresh_rate", vis=("dd_refresh_rate_option", "manual")),
            S("dd_hdr_option", [
                ("auto", "ui.settings.options.hdr.auto"),
                ("disabled", "ui.settings.options.hdr.preserve"),
            ]),
        ]),
        ("recovery", "When the client disconnects", [
            B("dd_config_revert_on_disconnect",
              label="ui.settings.fields.dd_config_revert_on_disconnect.label",
              desc="ui.settings.fields.dd_config_revert_on_disconnect.description"),
        ]),
    ]),
    ("input", "Input", [
        ("devices", "Devices", [
            B("keyboard"),
            B("mouse"),
            B("controller"),
            S("gamepad", GAMEPADS_WINDOWS),
            B("forward_rumble"),
            T("dualsense_haptics_gain"),
            B("native_pen_touch"),
            B("high_resolution_scrolling"),
        ]),
    ]),
    ("audio", "Audio", [
        ("routing", "Routing", [
            B("stream_audio"),
            F("audio_sink", "audio_sink"),
            F("virtual_sink", "audio_sink"),
            B("keep_sink_default"),
            B("high_quality_audio"),
        ]),
    ]),
    ("advanced", "Advanced", [
        ("display_virtual", None, [
            S("virtual_display_mode", [
                ("disabled", "ui.settings.options.virtual_display_mode.physical"),
                ("per_client", "ui.settings.options.virtual_display_mode.per_client"),
                ("shared", "ui.settings.options.virtual_display_mode.shared"),
            ], label="ui.settings.fields.virtual_display_mode.label",
              desc="ui.settings.fields.virtual_display_mode.description"),
            S("virtual_display_layout", [
                ("exclusive", "ui.settings.options.virtual_display_layout.exclusive"),
                ("extended", "ui.settings.options.virtual_display_layout.extended"),
                ("extended_primary", "ui.settings.options.virtual_display_layout.extended_primary"),
                ("extended_isolated", "ui.settings.options.virtual_display_layout.extended_isolated"),
                ("extended_primary_isolated",
                 "ui.settings.options.virtual_display_layout.extended_primary_isolated"),
            ], label="ui.settings.fields.virtual_display_layout.label",
              desc="ui.settings.fields.virtual_display_layout.description"),
            S("dd_virtual_display_scale", [
                ("-1", "ui.settings.options.virtual_scale.recommended"),
                ("0", "ui.settings.options.virtual_scale.preserve"),
            ] + [(str(s), f"={s}%") for s in (100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500)],
              label="ui.settings.fields.dd_virtual_display_scale.label",
              desc="ui.settings.fields.dd_virtual_display_scale.description"),
            S("dd_hdr_request_override", [
                ("auto", "ui.settings.options.hdr_request.auto"),
                ("force_on", "ui.settings.options.hdr_request.force_on"),
                ("force_off", "ui.settings.options.hdr_request.force_off"),
            ]),
        ]),
        ("display_remote_monitor", None, [
            I("virtual_display_max_clients", 1, 8, 1),
            B("remote_monitor_confirm_app_replacement"),
            B("remote_monitor_mute_audio"),
            B("remote_monitor_disconnect_on_stream_end"),
            B("remote_monitor_disconnect_on_client_disconnect"),
            B("remote_monitor_terminate_on_first_request"),
        ]),
        ("display_driver", None, [
            B("dd_activate_virtual_display"),
            I("dd_virtual_display_permanent_count", 0, 4, 1),
            S("dd_display_helper_engine", [
                ("auto", "_common.auto"),
                ("v2", "ui.settings.options.display_engine.current"),
                ("legacy", "ui.settings.options.display_engine.legacy"),
            ]),
            B("vulkan_hdr_layer"),
            B("dd_wa_dummy_plug_hdr10", vis=("virtual_display_mode", "disabled")),
        ]),
        ("display_recovery", None, [
            T("fallback_mode"),
            B("dd_remove_virtual_display_after_restore"),
            I("dd_config_revert_delay", 0, None, 100,
              label="ui.settings.fields.dd_config_revert_delay.label",
              desc="ui.settings.fields.dd_config_revert_delay.description"),
            B("dd_always_restore_from_golden"),
            I("dd_paused_virtual_display_timeout_secs", 0, None, 1),
            T("dd_snapshot_restore_hotkey"),
            T("dd_snapshot_restore_hotkey_modifiers"),
            T("end_stream_hotkey"),
            T("end_stream_hotkey_modifiers"),
        ]),
        ("pacing_capture", None, [
            B("wgc_pacing_smoothing"),
            B("wgc_direct_encoder_input"),
        ]),
        ("pacing_limiter", None, [
            S("frame_limiter_provider", [
                ("auto", "_common.auto"),
                ("rtss", "ui.settings.options.frame_limiter_provider.rtss"),
                ("nvidia-control-panel", "ui.settings.options.frame_limiter_provider.nvidia"),
                ("none", "ui.settings.options.frame_limiter_provider.none"),
            ], desc="ui.settings.fields.frame_limiter_provider.description"),
            T("frame_limiter_fps_limit", desc="ui.settings.fields.frame_limiter_fps_limit.description"),
            S("frame_limiter_auto_virtual_framegen", [
                ("vrr", "ui.settings.options.frame_generation.vrr"),
                ("enabled", "ui.settings.options.frame_generation.automatic"),
                ("legacy", "ui.settings.options.frame_generation.compatibility"),
                ("disabled", "ui.settings.options.frame_generation.off"),
            ]),
            B("frame_limiter_disable_vsync"),
            B("limit_framerate"),
            B("rtss_allow_virtual_display_override"),
        ]),
        ("pacing_integrations", None, [
            S("rtss_frame_limit_type", [
                ("async", "ui.settings.options.rtss_type.async"),
                ("front edge sync", "ui.settings.options.rtss_type.front_edge"),
                ("back edge sync", "ui.settings.options.rtss_type.back_edge"),
                ("nvidia reflex", "ui.settings.options.rtss_type.reflex"),
            ], label="ui.settings.fields.rtss_frame_limit_type.label",
              desc="ui.settings.fields.rtss_frame_limit_type.description"),
            B("lossless_scaling_legacy_auto_detect"),
        ]),
        ("input_devices", None, [
            S("keyboard_mouse_backend", [
                ("auto", "config.keyboard_mouse_backend_auto"),
                ("sendinput", "config.keyboard_mouse_backend_sendinput"),
                ("vhf", "config.keyboard_mouse_backend_vhf"),
            ]),
            B("enable_input_only_mode"),
            B("legacy_ordering"),
            B("motion_as_ds4"),
            B("touchpad_as_ds4"),
            B("ds4_back_as_touchpad_click"),
            B("always_send_scancodes"),
        ]),
        ("input_repeat", None, [
            I("back_button_timeout", -1, None, 1),
            I("guide_button_key", 0, 255, 1),
            I("guide_button_controller", 0, 15, 1),
            B("key_rightalt_to_key_win"),
            I("key_repeat_delay", 0, None, 1),
            T("key_repeat_frequency"),
        ]),
        ("audio_routing", None, [
            B("auto_capture_sink"),
            S("audio_format", [
                ("opus", "config.audio_format_opus"),
                ("ac3", "config.audio_format_ac3"),
                ("eac3", "config.audio_format_eac3"),
            ]),
            B("audio_sink_capture_only"),
            B("install_steam_audio_drivers"),
        ]),
        ("video_rtx_hdr", None, [
            B("rtx_hdr"),
            B("rtx_hdr_force_sdr"),
            I("rtx_hdr_peak_brightness", 400, 2000, 1),
            I("rtx_hdr_sdr_brightness", 0, 100, 1),
            I("rtx_hdr_middle_gray", 10, 100, 1),
            I("rtx_hdr_contrast", -100, 100, 1),
            I("rtx_hdr_saturation", -100, 100, 1),
        ]),
        ("video_encoder", None, [
            S("encoder", [
                ("", "ui.settings.options.encoder.auto"),
                ("nvenc", "ui.settings.options.encoder.nvenc"),
                ("quicksync", "ui.settings.options.encoder.quicksync"),
                ("amdvce_ffmpeg", "ui.settings.options.encoder.amdvce_ffmpeg"),
                ("amdvce_experimental", "ui.settings.options.encoder.amdvce_experimental"),
                ("mediafoundation", "ui.settings.options.encoder.mediafoundation"),
                ("software", "ui.settings.options.encoder.software"),
            ], label="ui.settings.fields.encoder.label", desc="ui.settings.fields.encoder.description"),
            B("ignore_encoder_probe_failure"),
        ]),
        ("video_codecs", None, [
            B("pyrowave"),
        ]),
        ("video_quality", None, [
            T("minimum_fps_target"),
            I("min_threads", 1, None, 1),
            I("qp", 0, 51, 1),
            I("fec_percentage", 0, 255, 1,
              label="ui.settings.fields.fec_percentage.label",
              desc="ui.settings.fields.fec_percentage.description"),
            # The parser falls back to 64 for anything but 16, 32 or 64.
            S("video_max_batch_size_kb", [
                ("64", "=64 KiB (default)"),
                ("32", "=32 KiB"),
                ("16", "=16 KiB"),
            ]),
            I("pyrowave_critical_fec_percentage", 0, 255, 1),
        ]),
        ("encoder_nvenc", None, [
            S("nvenc_preset", [(str(p), f"ui.settings.options.nvenc_preset.p{p}") for p in range(1, 8)]),
            B("nvenc_intra_refresh"),
            B("nvenc_spatial_aq"),
            I("nvenc_vbv_increase", 0, 400, 1),
            B("nvenc_realtime_hags"),
            B("nvenc_latency_over_power"),
            B("nvenc_opengl_vulkan_on_dxgi"),
            B("nvenc_h264_cavlc"),
        ]),
        ("encoder_sw", None, [
            S("sw_preset", [(v, f"config.sw_preset_{v}") for v in (
                "ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow")]),
            S("sw_tune", [(v, f"config.sw_tune_{v}") for v in (
                "film", "animation", "grain", "stillimage", "fastdecode", "zerolatency")]),
        ]),
        ("network_access", None, [
            B("upnp"),
            B("enable_discovery"),
            S("address_family", [
                ("ipv4", "ui.settings.options.address_family.ipv4"),
                ("both", "ui.settings.options.address_family.both"),
            ]),
            I("port", 1029, 65514, 1, desc="ui.settings.fields.port.description"),
            T("bind_address"),
            T("external_ip"),
            I("ping_timeout", 0, None, 1),
            I("control_peer_timeout", 0, 86399999, 1),
        ]),
        ("network_security", "Stream security", [
            B("enable_pairing"),
            S("lan_encryption_mode", ENCRYPTION),
            S("wan_encryption_mode", ENCRYPTION),
        ]),
        ("host_identity", None, [
            T("sunshine_name"),
            B("envvar_compatibility_mode"),
            S("min_log_level", [
                ("0", "ui.settings.options.log_level.verbose"),
                ("1", "ui.settings.options.log_level.debug"),
                ("2", "ui.settings.options.log_level.info"),
                ("3", "ui.settings.options.log_level.warning"),
                ("4", "ui.settings.options.log_level.error"),
                ("5", "ui.settings.options.log_level.fatal"),
                ("6", "ui.settings.options.log_level.none"),
            ]),
        ]),
        ("host_history", None, [
            B("realtime_stats_enabled"),
            I("realtime_stats_poll_interval_ms", 250, 60000, 50, vis=("realtime_stats_enabled", "enabled")),
            I("realtime_stats_history_retention_seconds", 30, 3600, 30, vis=("realtime_stats_enabled", "enabled")),
            I("realtime_stats_max_history_points", 30, 2000, 10, vis=("realtime_stats_enabled", "enabled")),
            B("realtime_stats_pause_when_hidden", vis=("realtime_stats_enabled", "enabled")),
            B("realtime_stats_show_active_sessions", vis=("realtime_stats_enabled", "enabled")),
            B("realtime_stats_show_host_stats", vis=("realtime_stats_enabled", "enabled")),
            B("realtime_stats_show_host_charts", vis=("realtime_stats_enabled", "enabled")),
            B("realtime_stats_show_session_history", vis=("realtime_stats_enabled", "enabled")),
            B("session_history_enabled"),
            I("session_history_ttl_days", 0, None, 1, vis=("session_history_enabled", "enabled")),
            I("session_history_db_size_limit_mb", 0, None, 1, vis=("session_history_enabled", "enabled")),
            B("hardware_metrics"),
            I("hardware_metrics_interval", 500, 10000, 100, vis=("hardware_metrics", "enabled")),
        ]),
    ]),
]

RESTART_KEYS = {"port", "address_family", "upnp", "pkey", "cert"}

# Default/automatic entry for the device pickers; the app lists the devices.
DEVICE_KINDS = {"display_output", "display_adapter", "audio_sink"}


def build_field(spec):
    key, kind = spec["key"], spec["kind"]
    out = {
        "key": key,
        "kind": kind,
        "label": field_label(key, spec["label"]),
        "description": field_description(key, spec["desc"]),
        "default": default_for(key, kind) if kind not in DEVICE_KINDS else "",
    }
    if kind == "int":
        for name in ("min", "max", "step"):
            if spec[name] is not None:
                out[name] = spec[name]
    if kind == "select":
        out["options"] = [{"value": v, "label": option_label(key, v, lk)} for v, lk in spec["options"]]
        if out["default"] not in [o["value"] for o in out["options"]]:
            raise SystemExit(f"default {out['default']!r} of {key} is not an option")
    out["restart"] = key in RESTART_KEYS
    if spec["vis"]:
        out["visible_when"] = {"key": spec["vis"][0], "equals": spec["vis"][1]}
    return out


def check_labels(doc):
    """No field or group label has a capitalized non-first word outside the keep rules."""
    problems = []
    for section in doc["sections"]:
        for group in section["groups"]:
            labels = [("group " + group["id"], group["label"])]
            labels += [(field["key"], field["label"]) for field in group["fields"]]
            for where, label in labels:
                bad = label_problems(label)
                if bad:
                    problems.append(f"{where}: {label!r} ({', '.join(bad)})")
    if problems:
        raise SystemExit("labels are not sentence case (add an override or a keep word):\n  "
                         + "\n  ".join(problems))


def title_case(label):
    return " ".join(w[:1].upper() + w[1:] for w in label.split())


def check_descriptions(doc):
    """No description names a setting by the Title Case form of its label (the old web label)."""
    fields = [f for sec in doc["sections"] for g in sec["groups"] for f in g["fields"]]
    stale = {title_case(f["label"]) for f in fields if " " in f["label"] and title_case(f["label"]) != f["label"]}
    stale.add("FEC Percentage")  # renamed to "Network recovery (FEC)"
    problems = [f"{f['key']}: {old!r}" for f in fields for old in sorted(stale) if old in f["description"]]
    if problems:
        raise SystemExit("descriptions cite old labels (add a DESCRIPTION_REPLACEMENTS entry):\n  "
                         + "\n  ".join(problems))


def main():
    self_check()
    sections = []
    seen = set()
    for section_id, section_label, groups in SECTIONS:
        out_groups = []
        for group_id, fallback, fields in groups:
            built = []
            for spec in fields:
                if spec["key"] in seen:
                    raise SystemExit(f"duplicate key {spec['key']}")
                seen.add(spec["key"])
                built.append(build_field(spec))
            out_groups.append({"id": group_id, "label": group_label(group_id, fallback), "fields": built})
        sections.append({"id": section_id, "label": section_label, "groups": out_groups})
    doc = {"version": 1, "sections": sections}
    check_labels(doc)
    check_descriptions(doc)
    text = json.dumps(doc, indent=2, ensure_ascii=False) + "\n"
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {OUT.relative_to(ROOT)}: {len(seen)} keys")


if __name__ == "__main__":
    sys.exit(main())
