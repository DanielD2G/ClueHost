# ClueHost's installer: ClueHostSetup-<version>.exe (ui/cluehost-setup), with the host, the
# desktop app and the drivers inside. Build everything first, then the installer:
#
#   cmake --build build
#   cmake --build build --target cluehost_setup
#
# The output goes to build/cluehost-setup/. packaging/windows/clue-setup/build.ps1 does the
# work and documents each step (it is the one way to build the installer: CI calls it too);
# docs/clue/installer.md covers the installer itself. The script picks the version:
# BUILD_VERSION if set, else the VERSION file, else 0.0.0-dev.

find_program(SUNSHINE_CARGO_EXECUTABLE cargo
    HINTS "$ENV{CARGO_HOME}/bin" "$ENV{USERPROFILE}/.cargo/bin"
    DOC "cargo, to build the Rust desktop app and the ClueHost installer")

if(SUNSHINE_CARGO_EXECUTABLE)
    add_custom_target(cluehost_setup
        COMMAND powershell -NoLogo -NonInteractive -NoProfile -ExecutionPolicy Bypass
                -File "${CMAKE_SOURCE_DIR}/packaging/windows/clue-setup/build.ps1"
                -BuildDir "${CMAKE_BINARY_DIR}"
                -OutDir "${CMAKE_BINARY_DIR}/cluehost-setup"
                -CMake "${CMAKE_COMMAND}"
                -Cargo "${SUNSHINE_CARGO_EXECUTABLE}"
                -NoDriverRefresh
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        COMMENT "Building the ClueHost installer"
        USES_TERMINAL
        VERBATIM)
    add_dependencies(cluehost_setup sunshine sunshinesvc)
    # The driver payload, prepared exactly as for the MSI and the portable zip (nothing is
    # installed on the build host): the pinned, signed virtual display driver with its x64
    # Vulkan HDR layer, the x86 layer built from the pinned source (MSVC x86), and the pinned
    # VHF gamepad package.
    if(TARGET refresh_sunshine_virtual_display_driver_assets AND SUNSHINE_VDD_REFRESH_BEFORE_MSI)
        add_dependencies(cluehost_setup refresh_sunshine_virtual_display_driver_assets)
    endif()
    if(TARGET refresh_sunshine_virtual_gamepad_driver_assets AND SUNSHINE_VHF_GAMEPAD_REFRESH_BEFORE_MSI)
        add_dependencies(cluehost_setup refresh_sunshine_virtual_gamepad_driver_assets)
    endif()
else()
    add_custom_target(cluehost_setup
        COMMAND ${CMAKE_COMMAND} -E echo "cargo was not found: install Rust (rustup) to build the ClueHost installer."
        COMMAND ${CMAKE_COMMAND} -E false
        VERBATIM)
endif()
