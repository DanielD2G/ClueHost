# The version and source identity of the sunshine target, compiled from one generated source.
#
# src/build_info.h declares the values and maps the PROJECT_VERSION* macros the sources use to
# them; it is force-included into every C++ file of the target, so its compile commands no longer
# change with the version or the commit. configure_file only rewrites build_info.cpp when a value
# changes, and then only that file recompiles.
#
# Included in script mode (scripts/tests/test_build_channel.cmake) it only defines the function.

get_filename_component(SUNSHINE_BUILD_INFO_REPO_ROOT "${CMAKE_CURRENT_LIST_DIR}/../.." ABSOLUTE)

# A C string literal for value: backslashes and double quotes escaped.
function(sunshine_build_info_c_string output_variable value)
    string(REPLACE "\\" "\\\\" value "${value}")
    string(REPLACE "\"" "\\\"" value "${value}")
    set(${output_variable} "${value}" PARENT_SCOPE)
endfunction()

# Writes build_info.cpp to output_file from the variables cmake/prep/build_version.cmake sets.
function(sunshine_write_build_info output_file)
    sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_VERSION_C "${PROJECT_VERSION_FULL}")
    sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_PRERELEASE_C "${PROJECT_VERSION_PRERELEASE}")
    sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_CHANNEL_C "${PROJECT_BUILD_CHANNEL}")
    sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_COMMIT_C "${SUNSHINE_BUILD_INFO_COMMIT}")
    sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_BRANCH_C "${PROJECT_VERSION_BRANCH}")
    sunshine_build_info_c_string(SUNSHINE_BUILD_INFO_RELEASE_DATE_C "${PROJECT_RELEASE_DATE_ISO}")
    configure_file("${SUNSHINE_BUILD_INFO_REPO_ROOT}/src/build_info.cpp.in" "${output_file}" @ONLY)
endfunction()

if(TARGET sunshine)
    set(SUNSHINE_BUILD_INFO_SOURCE "${CMAKE_BINARY_DIR}/generated/build_info.cpp")
    sunshine_write_build_info("${SUNSHINE_BUILD_INFO_SOURCE}")
    target_sources(sunshine PRIVATE "${SUNSHINE_BUILD_INFO_SOURCE}")
    target_compile_options(sunshine PRIVATE
            "$<$<COMPILE_LANGUAGE:CXX>:SHELL:-include \"${SUNSHINE_BUILD_INFO_REPO_ROOT}/src/build_info.h\">")
endif()
