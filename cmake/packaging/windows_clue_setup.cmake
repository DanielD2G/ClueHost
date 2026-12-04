# ClueHost's installer: ClueHostSetup-<version>.exe (ui/cluehost-setup), with the host, the
# desktop app and the drivers inside. Build everything first, then the installer:
#
#   cmake --build build
#   cmake --build build --target cluehost_setup
#
# The output goes to build/cluehost-setup/. packaging/windows/clue-setup/build.ps1 does the
# work and documents each step; docs/clue/installer.md covers the installer itself.

find_program(SUNSHINE_CARGO_EXECUTABLE cargo
    HINTS "$ENV{CARGO_HOME}/bin" "$ENV{USERPROFILE}/.cargo/bin"
    DOC "cargo, to build the Rust desktop app and the ClueHost installer")

# A local tree is version 0.0.0: the script then stamps today's date.
set(_cluehost_setup_version "${PROJECT_VERSION}")
if("${_cluehost_setup_version}" VERSION_EQUAL "0.0.0")
    set(_cluehost_setup_version "")
endif()

if(SUNSHINE_CARGO_EXECUTABLE)
    add_custom_target(cluehost_setup
        COMMAND powershell -NoLogo -NonInteractive -NoProfile -ExecutionPolicy Bypass
                -File "${CMAKE_SOURCE_DIR}/packaging/windows/clue-setup/build.ps1"
                -BuildDir "${CMAKE_BINARY_DIR}"
                -OutDir "${CMAKE_BINARY_DIR}/cluehost-setup"
                -Version "${_cluehost_setup_version}"
                -CMake "${CMAKE_COMMAND}"
                -Cargo "${SUNSHINE_CARGO_EXECUTABLE}"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        COMMENT "Building the ClueHost installer"
        USES_TERMINAL
        VERBATIM)
    add_dependencies(cluehost_setup sunshine sunshinesvc)
else()
    add_custom_target(cluehost_setup
        COMMAND ${CMAKE_COMMAND} -E echo "cargo was not found: install Rust (rustup) to build the ClueHost installer."
        COMMAND ${CMAKE_COMMAND} -E false
        VERBATIM)
endif()
unset(_cluehost_setup_version)
