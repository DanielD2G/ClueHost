/**
 * @file tests/unit/test_config_store.cpp
 * @brief Pure config store tests: text merge and apply decision.
 */
#include "src/config_store.h"

#include <gtest/gtest.h>

using config_store::apply_result;
using config_store::decide_apply;
using config_store::merge_config_text;
using config_store::patch_t;

namespace {
  constexpr std::string_view kOriginal = "# head\nb = 2\nzz_unknown = x\na = 1\n";

  void expect_result(const apply_result &result, bool applied_now, bool deferred, bool restart_required) {
    EXPECT_EQ(result.applied_now, applied_now);
    EXPECT_EQ(result.deferred, deferred);
    EXPECT_EQ(result.restart_required, restart_required);
  }
}  // namespace

TEST(ConfigStoreMerge, merge_preserves_comments_order_and_unknown_keys) {
  EXPECT_EQ(merge_config_text(kOriginal, patch_t {{"a", "5"}}), "# head\nb = 2\nzz_unknown = x\na = 5\n");
}

TEST(ConfigStoreMerge, merge_appends_new_keys_at_end) {
  EXPECT_EQ(merge_config_text(kOriginal, patch_t {{"c", "3"}}), std::string {kOriginal} + "c = 3\n");
}

TEST(ConfigStoreMerge, merge_removes_key_on_nullopt) {
  EXPECT_EQ(merge_config_text(kOriginal, patch_t {{"b", std::nullopt}}), "# head\nzz_unknown = x\na = 1\n");
}

// config::parse_config inserts with unordered_map::emplace, so the FIRST
// occurrence of a duplicate key is the effective one. The merge changes that
// line, so the saved value is the one read back.
TEST(ConfigStoreMerge, merge_updates_effective_duplicate) {
  EXPECT_EQ(merge_config_text("a = 1\na = 2\n", patch_t {{"a", "9"}}), "a = 9\na = 2\n");
}

TEST(ConfigStoreMerge, merge_removes_every_duplicate_on_nullopt) {
  EXPECT_EQ(merge_config_text("a = 1\nb = 2\na = 3\n", patch_t {{"a", std::nullopt}}), "b = 2\n");
}

TEST(ConfigStoreMerge, merge_handles_crlf_and_missing_trailing_newline) {
  EXPECT_EQ(merge_config_text("a = 1\r\nb = 2\r\n", patch_t {{"a", "5"}}), "a = 5\r\nb = 2\r\n");
  EXPECT_EQ(merge_config_text("a = 1\r\nb = 2", patch_t {{"c", "3"}}), "a = 1\r\nb = 2\r\nc = 3\r\n");
  EXPECT_EQ(merge_config_text("a = 1\r\nb = 2", patch_t {{"b", "5"}}), "a = 1\r\nb = 5\r\n");
  EXPECT_EQ(merge_config_text("a = 1", patch_t {{"c", "3"}}), "a = 1\nc = 3\n");
  EXPECT_EQ(merge_config_text("", patch_t {{"c", "3"}}), "c = 3\n");
}

TEST(ConfigStoreMerge, merge_matches_normalized_key) {
  EXPECT_EQ(merge_config_text("x = 1\n  sunshine_name=Old\ny = 2\n", patch_t {{"sunshine_name", "New"}}), "x = 1\nsunshine_name = New\ny = 2\n");
}

TEST(ConfigStoreMerge, merge_keeps_trailing_comment_and_multiline_list) {
  EXPECT_EQ(
    merge_config_text("a = 1 # note\nlist = [\n  one,\n  two\n]\nb = 2\n", patch_t {{"a", "5"}}),
    "a = 5 # note\nlist = [\n  one,\n  two\n]\nb = 2\n"
  );
  EXPECT_EQ(
    merge_config_text("a = 1\nlist = [\n  b = 7\n]\nb = 2\n", patch_t {{"list", "[]"}, {"b", "3"}}),
    "a = 1\nlist = []\nb = 3\n"
  );
}

TEST(ConfigStoreMerge, merge_keeps_utf8_bom) {
  EXPECT_EQ(merge_config_text("\xEF\xBB\xBF" "a = 1\n", patch_t {{"a", "2"}}), "\xEF\xBB\xBF" "a = 2\n");
}

TEST(ConfigStoreDecide, decide_apply_now_when_idle) {
  expect_result(decide_apply({"max_bitrate"}, false), true, false, false);
}

TEST(ConfigStoreDecide, decide_apply_defers_while_streaming) {
  expect_result(decide_apply({"max_bitrate"}, true), false, true, false);
}

TEST(ConfigStoreDecide, decide_restart_required_wins) {
  expect_result(decide_apply({"port", "max_bitrate"}, false), false, false, true);
  expect_result(decide_apply({"port", "max_bitrate"}, true), false, false, true);
}

// The real key is `hardware_metrics` (config.cpp bool_f); the brief's
// `hardware_metrics_enabled` is not a config key.
TEST(ConfigStoreDecide, decide_hot_apply_keys_apply_during_stream) {
  expect_result(decide_apply({"hardware_metrics"}, true), true, false, false);
  expect_result(decide_apply({"realtime_stats_enabled", "rtx_hdr_contrast"}, true), true, false, false);
  expect_result(decide_apply({"hardware_metrics", "max_bitrate"}, true), false, true, false);
  expect_result(decide_apply({"session_history_enabled"}, true), false, true, false);
}

TEST(ConfigStoreDecide, normalized_keys_match_what_the_merge_writes) {
  const config_store::patch_t patch {{" port", "1"}, {"-max_bitrate", "5"}, {"hardware_metrics", std::nullopt}, {"  ", "x"}};
  EXPECT_EQ(config_store::normalized_keys(patch), (std::set<std::string> {"port", "max_bitrate", "hardware_metrics"}));
  // A key the merge writes as "port" still needs a restart.
  expect_result(decide_apply(config_store::normalized_keys({{" port", "1"}}), false), false, false, true);
}
