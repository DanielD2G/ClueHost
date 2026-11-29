## desktop
- Steam Deck: Keep built-in controls in Xbox mode under Automatic so XInput-only games receive input out of the box (#221); Steam Deck gyro and accelerometer sensors engage when the controller is pinned to PlayStation or Nintendo in Controller Studio.
- Linux: Automatic USB forwarding now queries polkit non-interactively and forwards devices that run `nightjar-usb-helper` without a password, such as DualSense controllers allowed by a local rule (#218).
- Windows: USB controller forwarding resolves each HID/gamepad path to its USB port and suspends SDL gamepad/DirectInput handles while `usbipd-win` claims the device so controllers such as the Steam Controller Puck detach cleanly even with Controllers off (#213).
