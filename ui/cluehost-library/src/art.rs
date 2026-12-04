//! Art for games whose store keeps none on disk: Steam's public store images, found by appid
//! or by name, cached under `%LOCALAPPDATA%\ClueHost\library\art\<key>`.

use crate::model::{Art, Game};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const CDN: &str = "https://cdn.cloudflare.steamstatic.com/steam/apps";
const SEARCH: &str = "https://store.steampowered.com/api/storesearch/";
/// How long a failed lookup is remembered before trying again.
const MISS_TTL: Duration = Duration::from_secs(7 * 24 * 3600);

fn cache_dir(key: &str) -> PathBuf {
    crate::paths::art_cache().join(crate::paths::key_dir_name(key))
}

fn existing(p: PathBuf) -> Option<PathBuf> {
    p.is_file().then_some(p)
}

/// The game's art: its store's local files first, then what the cache holds.
pub fn resolve(g: &Game) -> Art {
    let dir = cache_dir(&g.key());
    Art {
        cover: g.art.cover.clone().or_else(|| existing(dir.join("cover.jpg"))),
        hero: g.art.hero.clone().or_else(|| existing(dir.join("hero.jpg"))),
        logo: g.art.logo.clone().or_else(|| existing(dir.join("logo.png"))),
    }
}

/// Letters and digits only, lowercased, so "Persona 5 Royal" matches "Persona® 5 Royal".
pub fn normalize(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The appid of the store search result whose name is this game's.
pub fn pick_result(name: &str, results: &serde_json::Value) -> Option<u32> {
    let want = normalize(name);
    let items = results.get("items")?.as_array()?;
    items
        .iter()
        .find(|i| i.get("name").and_then(|n| n.as_str()).is_some_and(|n| normalize(n) == want))
        .and_then(|i| i.get("id")?.as_u64())
        .map(|id| id as u32)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("ClueHost")
        .build()
        .into()
}

fn search_appid(agent: &ureq::Agent, name: &str) -> Option<u32> {
    let v: serde_json::Value = agent
        .get(SEARCH)
        .query("term", name)
        .query("l", "english")
        .query("cc", "US")
        .call()
        .ok()?
        .body_mut()
        .read_json()
        .ok()?;
    pick_result(name, &v)
}

fn download(agent: &ureq::Agent, url: &str, to: &Path) -> bool {
    let Ok(mut resp) = agent.get(url).call() else { return false };
    let Ok(bytes) = resp.body_mut().with_config().limit(8 * 1024 * 1024).read_to_vec() else { return false };
    // A JPEG or PNG, not an error page.
    let image = bytes.starts_with(&[0xFF, 0xD8]) || bytes.starts_with(&[0x89, b'P', b'N', b'G']);
    image && std::fs::create_dir_all(to.parent().unwrap_or(Path::new("."))).is_ok() && {
        let tmp = to.with_extension("part");
        std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, to).is_ok()
    }
}

/// Fetches the cover and hero the game lacks (network); returns the art after it.
pub fn fetch_missing(g: &Game) -> Art {
    let have = resolve(g);
    if have.cover.is_some() && have.hero.is_some() {
        return have;
    }
    let dir = cache_dir(&g.key());
    let miss = dir.join("miss");
    let recent_miss = std::fs::metadata(&miss)
        .and_then(|m| m.modified())
        .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < MISS_TTL);
    if recent_miss {
        return have;
    }
    let agent = agent();
    let Some(appid) = g.steam_appid.or_else(|| search_appid(&agent, &g.name)) else {
        let _ = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&miss, b""));
        return have;
    };
    if have.cover.is_none() {
        let _ = download(&agent, &format!("{CDN}/{appid}/library_600x900_2x.jpg"), &dir.join("cover.jpg"))
            || download(&agent, &format!("{CDN}/{appid}/library_600x900.jpg"), &dir.join("cover.jpg"));
    }
    if have.hero.is_none() {
        download(&agent, &format!("{CDN}/{appid}/library_hero.jpg"), &dir.join("hero.jpg"));
    }
    let after = resolve(g);
    if after.cover.is_none() {
        let _ = std::fs::write(&miss, b"");
    }
    after
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_result_with_the_same_name() {
        let v = serde_json::json!({"items": [
            {"id": 1, "name": "Persona 5 Royal Soundtrack"},
            {"id": 1687950, "name": "Persona® 5 Royal"}
        ]});
        assert_eq!(pick_result("Persona 5 Royal", &v), Some(1687950));
        assert_eq!(pick_result("Something Else", &v), None);
        assert_eq!(pick_result("x", &serde_json::json!({})), None);
    }
}
