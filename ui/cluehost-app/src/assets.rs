//! Recursos embebidos en el binario: íconos Material Symbols rellenos.
//! Los genera `assets/make_assets.py`. Lo demás lo resuelve el paquete de gpui-component.

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

macro_rules! embedded {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../assets/", $path)) as &[u8])),*]
    };
}

static FILES: &[(&str, &[u8])] = embedded![
    "icons/link.svg",
    "icons/apps.svg",
    "icons/monitor.svg",
    "icons/esports.svg",
    "icons/tune.svg",
    "icons/description.svg",
    "icons/build.svg",
    "icons/more.svg",
    "icons/warning.svg",
    "icons/check.svg",
    "icons/tablet.svg",
    "icons/edit.svg",
    "icons/linkoff.svg",
    "icons/cloudoff.svg",
    "icons/minimize.svg",
    "icons/maximize.svg",
    "icons/restore.svg",
    "icons/close.svg",
    "icons/expand.svg",
    "icons/arrowup.svg",
    "icons/arrowdown.svg",
    "icons/delete.svg",
    "icons/image.svg",
    "icons/search.svg",
    "icons/add.svg",
    "icons/refresh.svg",
    "icons/download.svg",
    "icons/settings.svg",
    "icons/power.svg",
    "icons/info.svg",
    "icons/tick.svg",
    "icons/play.svg",
    "icons/videocam.svg",
    "icons/volume.svg",
    "icons/keyboard.svg",
    "icons/tv.svg",
    "icons/laptop.svg",
    "icons/schedule.svg",
    "icons/speed.svg",
    "icons/lan.svg",
    "icons/copy.svg",
    "icons/hourglass.svg",
    "icons/desktop.svg",
];

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match FILES.iter().find(|(p, _)| *p == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = FILES
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect();
        out.extend(gpui::assets::Assets.list(path)?);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_icons() {
        let svg = AppAssets.load("icons/link.svg").unwrap().unwrap();
        assert!(svg.starts_with(b"<svg"));
        let expand = AppAssets
            .load(crate::widgets::Icon::Expand.path())
            .unwrap()
            .unwrap();
        assert!(expand.starts_with(b"<svg"));
        for glyph in [
            crate::widgets::Icon::ArrowUp,
            crate::widgets::Icon::ArrowDown,
            crate::widgets::Icon::Delete,
            crate::widgets::Icon::Image,
            crate::widgets::Icon::Search,
            crate::widgets::Icon::Add,
            crate::widgets::Icon::Refresh,
            crate::widgets::Icon::Download,
            crate::widgets::Icon::Settings,
            crate::widgets::Icon::Power,
            crate::widgets::Icon::Info,
            crate::widgets::Icon::Tick,
            crate::widgets::Icon::Play,
            crate::widgets::Icon::Videocam,
            crate::widgets::Icon::Volume,
            crate::widgets::Icon::Keyboard,
            crate::widgets::Icon::Tv,
            crate::widgets::Icon::Laptop,
            crate::widgets::Icon::Schedule,
            crate::widgets::Icon::Speed,
            crate::widgets::Icon::Lan,
            crate::widgets::Icon::Copy,
            crate::widgets::Icon::Hourglass,
            crate::widgets::Icon::Desktop,
        ] {
            let svg = AppAssets.load(glyph.path()).unwrap().unwrap();
            assert!(svg.starts_with(b"<svg"));
        }
    }
}
