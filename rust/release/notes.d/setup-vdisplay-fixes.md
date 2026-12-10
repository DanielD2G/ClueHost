# Setup and virtual display fixes
- **Setup commands keep their timeout.** When a driver script's helper keeps the output pipe open, setup now returns the timeout error instead of waiting forever.
- **Uninstall no longer deletes under a running service.** If the Rubylight service cannot be stopped, uninstall stops with an explanation and leaves the installation intact instead of deleting files around a service that then restarts.
- **Driver setup waits its turn.** When another setup is already installing drivers, driver setup now skips with a note for the service's next repair pass instead of running the scripts unlocked at the same time.
- **A stuck virtual display driver times out cleanly.** A control request to a wedged display driver now reports a timeout instead of hanging the host's capture thread.
- **Virtual display GPU priority matches the rest of the host.** The D3D11 virtual display path no longer forces realtime GPU priority on NVIDIA adapters (AMD only, as elsewhere), and its workers notice a removed GPU right away instead of freezing on a still image.
- **Update recovery restores what it can.** When an interrupted update is rolled back at service start, one file that cannot be put back no longer blocks every file after it.
