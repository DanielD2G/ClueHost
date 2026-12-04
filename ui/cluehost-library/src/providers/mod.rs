//! One module per store. Each `scan()` reads only local files and the registry, never signs
//! in, and returns an empty list when the store is not installed.

pub mod battlenet;
pub mod ea;
pub mod epic;
pub mod gog;
pub mod steam;
pub mod ubisoft;
pub mod xbox;

use crate::model::{Game, Source};

pub fn scan(source: Source) -> Vec<Game> {
    // A store whose files are odd must not take the others down.
    std::panic::catch_unwind(|| match source {
        Source::Steam => steam::scan(),
        Source::Xbox => xbox::scan(),
        Source::Epic => epic::scan(),
        Source::Gog => gog::scan(),
        Source::Battlenet => battlenet::scan(),
        Source::Ubisoft => ubisoft::scan(),
        Source::Ea => ea::scan(),
    })
    .unwrap_or_default()
}

pub fn scan_all() -> Vec<Game> {
    let handles: Vec<_> = Source::ALL.into_iter().map(|s| std::thread::spawn(move || scan(s))).collect();
    let mut games: Vec<Game> = handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect();
    games.sort_by(|a, b| a.source.cmp(&b.source).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    games
}

/// Trims ™ ® © and surrounding space, which stores sprinkle into names.
pub fn clean_name(name: &str) -> String {
    name.replace(['™', '®', '©'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn cleans_names() {
        assert_eq!(super::clean_name("  Returnal™ "), "Returnal");
        assert_eq!(super::clean_name("Diablo® IV"), "Diablo IV");
    }

    /// Lists this PC's games (run with `--ignored --nocapture`).
    #[test]
    #[ignore]
    fn live_scan() {
        for g in super::scan_all() {
            println!("{:<10} {:<40} {:?} cover={:?}", g.source.id(), g.name, g.launch, g.art.cover.is_some());
        }
    }
}
