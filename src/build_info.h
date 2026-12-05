/**
 * @file src/build_info.h
 * @brief The version and source identity of this build.
 *
 * cmake/targets/build_info.cmake force-includes this header into every C++ file of the sunshine
 * target and compiles the values from a generated build_info.cpp. Before, the values were compile
 * definitions of the whole target, so every new CI run number or commit changed the compile
 * command of every file and rebuilt all of them. Now a new version or commit recompiles one file.
 *
 * The macro names stay the ones the sources already use.
 */
#pragma once

namespace build_info {
  extern const char *const version;  ///< Full version, e.g. 0.1.0 or 0.1.0-ci.42.
  extern const char *const prerelease;  ///< Prerelease part of the version, e.g. -ci.42; may be empty.
  extern const char *const channel;  ///< Build channel: stable, prerelease, nightly or legacy.
  extern const char *const commit;  ///< Full commit hash the build came from.
  extern const char *const branch;  ///< Branch the build came from, or unknown.
  extern const char *const release_date;  ///< ISO 8601 date of the commit.
}  // namespace build_info

#define PROJECT_VERSION ::build_info::version
#define PROJECT_VERSION_PRERELEASE ::build_info::prerelease
#define PROJECT_BUILD_CHANNEL ::build_info::channel
#define PROJECT_VERSION_COMMIT ::build_info::commit
#define PROJECT_VERSION_BRANCH ::build_info::branch
#define PROJECT_RELEASE_DATE ::build_info::release_date
