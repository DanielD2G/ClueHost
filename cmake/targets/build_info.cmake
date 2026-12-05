# The version and source identity of the sunshine target, compiled from one generated source.
#
# src/build_info.h declares the values and maps the PROJECT_VERSION* macros the sources use to
# them; it is force-included into every C++ file of the target, so its compile commands no longer
# change with the version or the commit. configure_file only rewrites build_info.cpp when a value
# changes, and then only that file recompiles.

# A C string literal for value: backslashes and double quotes escaped.
function(sunshine_build_info_c_string output_variable value)
    string(REPLACE "\\" "\\\\" value "${value}")
    string(REPLACE "\"" "\\\"" value "${value}")
    set(${output_variable} "${value}" PARENT_SCOPE)
endfunction()

sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_VERSION_C "${PROJECT_VERSION_FULL}")
sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_PRERELEASE_C "${PROJECT_VERSION_PRERELEASE}")
sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_CHANNEL_C "${PROJECT_BUILD_CHANNEL}")
sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_COMMIT_C "${SUNSHINE_BUILD_INFO_COMMIT}")
sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_BRANCH_C "${PROJECT_VERSION_BRANCH}")
sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_RELEASE_DATE_C "${PROJECT_RELEASE_DATE_ISO}")

set(SUNSHINE_BUILD_INFO_HEADER "${CMAKE_SOURCE_DIR}/src/build_info.h")
set(SUNSHINE_BUILD_INFO_SOURCE "${CMAKE_BINARY_DIR}/generated/build_info.cpp")
configure_file("${CMAKE_SOURCE_DIR}/src/build_info.cpp.in" "${SUNSHINE_BUILD_INFO_SOURCE}" @ONLY)

target_sources(sunshine PRIVATE "${SUNSHINE_BUILD_INFO_SOURCE}")
target_compile_options(sunshine PRIVATE
        "$<$<COMPILE_LANGUAGE:CXX>:SHELL:-include \"${SUNSHINE_BUILD_INFO_HEADER}\">")
