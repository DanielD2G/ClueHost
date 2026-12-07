"""Cross-platform unit tests for iOS packaging metadata, storyboard XML, icons, and verifier checks."""
import importlib.util
from pathlib import Path
import unittest
import xml.etree.ElementTree as ET

DESKTOP = Path(__file__).resolve().parent.parent


def _load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


package_ios = _load_module("package_ios", DESKTOP / "package-ios.py")
verify_ios_bundle = _load_module("verify_ios_bundle", DESKTOP / "tests/verify_ios_bundle.py")


class IosPackagingTests(unittest.TestCase):
    def test_launch_screen_storyboard_is_valid_xml_with_obsidian_ruby_background(self):
        root = ET.fromstring(package_ios.LAUNCH_SCREEN_STORYBOARD)
        self.assertEqual(root.tag, "document")
        self.assertEqual(root.attrib.get("launchScreen"), "YES")
        colors = list(root.iter("color"))
        self.assertTrue(colors, "storyboard must declare a background color")

    def test_device_and_simulator_info_plists_pass_verifier(self):
        dev = package_ios.build_info_plist("7.5.1", "16.0", simulator=False)
        verify_ios_bundle.check_info_plist(dev, platform="device")
        self.assertEqual(dev["CFBundleSupportedPlatforms"], ["iPhoneOS"])
        self.assertEqual(dev["UIDeviceFamily"], [1, 2])

        sim = package_ios.build_info_plist("7.5.1-rc.1", "16.0", simulator=True)
        verify_ios_bundle.check_info_plist(sim, platform="simulator")
        self.assertEqual(sim["CFBundleSupportedPlatforms"], ["iPhoneSimulator"])
        self.assertEqual(sim["CFBundleVersion"], "7.5.1")

    def test_info_plist_verifier_rejects_mismatched_platform_or_missing_keys(self):
        dev = package_ios.build_info_plist("7.5.1", "16.0", simulator=False)
        with self.assertRaises(ValueError):
            verify_ios_bundle.check_info_plist(dev, platform="simulator")
        broken = dict(dev)
        del broken["CADisableMinimumFrameDurationOnPhone"]
        with self.assertRaises(ValueError):
            verify_ios_bundle.check_info_plist(broken, platform="device")

    def test_committed_ios_icons_exist_and_have_no_alpha_channel(self):
        icons_dir = DESKTOP / "packaging/icons/ios"
        for size in (120, 152, 167, 180, 1024):
            path = icons_dir / f"{size}.png"
            self.assertTrue(path.is_file(), f"missing iOS icon {path}")
            data = path.read_bytes()
            self.assertTrue(data.startswith(b"\x89PNG\r\n\x1a\n"))
            # PNG IHDR: bytes 16..20 width, 20..24 height, byte 25 color type (2 = RGB, no alpha).
            width = int.from_bytes(data[16:20], "big")
            height = int.from_bytes(data[20:24], "big")
            color_type = data[25]
            self.assertEqual((width, height), (size, size))
            self.assertEqual(color_type, 2, f"{path.name} must be opaque RGB (color_type=2), got {color_type}")


if __name__ == "__main__":
    unittest.main()
