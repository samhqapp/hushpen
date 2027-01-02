//! Embedded fonts and icons.

use gpui_kit::assets::{Assets as KitAssets, icon_assets};
use gpui_kit::{App, AssetSource, SharedString};
use std::borrow::Cow;

macro_rules! app_icon {
    ($pixels:literal) => {
        (
            $pixels,
            concat!("images/app-icon-", $pixels, ".png"),
            include_bytes!(concat!("../../../assets/app-icons/", $pixels, ".png")),
        )
    };
}

/// The app icon as its pixels wide, its asset path, and its PNG: one picture for each size and
/// display scale the window draws, made by `harness/icons.sh`. The window does not smooth a picture
/// it shrinks a lot, so one large picture drawn small would break its thin lines up.
const APP_ICONS: [(u32, &str, &[u8]); 7] = [
    app_icon!(32),
    app_icon!(48),
    app_icon!(64),
    app_icon!(84),
    app_icon!(104),
    app_icon!(168),
    app_icon!(208),
];

/// The asset path, for `img()`, of the app icon drawn `points` wide on a display of `scale`: the
/// picture with exactly those pixels, else the next larger one.
pub fn app_icon(points: f32, scale: f32) -> &'static str {
    let pixels = (points * scale).round() as u32;
    APP_ICONS
        .iter()
        .find(|(width, _, _)| *width >= pixels)
        .unwrap_or(&APP_ICONS[APP_ICONS.len() - 1])
        .1
}
/// Two pixels for each point of the 96 px icon, so a Retina screen draws it without scaling.
pub(crate) const APP_ICON_PNG: &[u8] = APP_ICONS[APP_ICONS.len() - 1].2;

pub const INTER_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");

/// The font files store their names as UTF-16, which plain `strings` does not
/// show, so the binary also carries the notice as ASCII.
pub const INTER_NOTICE: &str =
    "Inter, Copyright (c) 2016 The Inter Project Authors, SIL Open Font License 1.1";

/// Load Inter (weights 500 and 600). The app never depends on a system copy.
pub fn register_fonts(cx: &App) {
    let fonts = vec![Cow::Borrowed(INTER_MEDIUM), Cow::Borrowed(INTER_SEMIBOLD)];
    match cx.text_system().add_fonts(fonts) {
        Ok(()) => log::info!("embedded font loaded: {INTER_NOTICE}"),
        Err(error) => log::error!("could not load the embedded Inter font: {error}"),
    }
}

icon_assets!(
    ShellIcons,
    [
        House,
        Clock,
        BookA,
        NotebookPen,
        Users,
        Files,
        Speech,
        Bot,
        PenLine,
        MessageCircleQuestionMark,
        Terminal,
        FolderOpen,
        RotateCw,
        Cpu,
        Smartphone,
        Settings,
        Info,
        X,
        Close,
        Minus,
        Plus,
        Mic,
        Keyboard,
        Shield,
        Check,
        CircleAlert,
        Square,
        SquareCheck,
        Monitor,
        Download,
        // The views name these too; the coverage test below scans the sources for
        // every icon a view uses.
        ExternalLink,
        Globe,
        ChevronDown,
        Search,
        AudioLines,
        ClipboardPaste,
        RotateCcw,
        Copy,
        ClipboardClock,
        Undo2,
        Share,
        RefreshCw,
        Trash,
        Star,
        Pencil,
        Play,
        Pause,
        Volume2,
        Server,
        Laptop,
        ChevronUp,
        ChevronRight,
        GripVertical,
        Circle,
        LoaderCircle,
        TextAlignStart,
        Gauge,
        Flame,
        Hourglass,
        File,
        // The Settings pages in the sidebar.
        ToggleLeft,
        AudioWaveform,
        Type,
        ShieldCheck,
        SlidersHorizontal,
        ChevronLeft,
        // Online cleanup in Devices.
        Cloud,
        CircleDot,
        // Shows and hides the sync key in Devices.
        Eye,
        EyeOff
    ]
);

#[cfg(test)]
mod icon_coverage_tests {
    use super::*;
    use gpui_kit::assets::IconName;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn sources(folder: &Path, found: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let mut rest = text.as_str();
                while let Some(at) = rest.find("IconName::") {
                    rest = &rest[at + "IconName::".len()..];
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric())
                        .collect();
                    if !name.is_empty() && name.chars().next().is_some_and(char::is_uppercase) {
                        found.insert(name);
                    }
                }
            }
        }
    }

    /// An icon that only the kit defaults provide loads but draws nothing, and no check fails.
    /// Every icon a view names must be in `ShellIcons`.
    #[test]
    fn every_icon_a_view_names_is_in_shell_icons() {
        let mut named = BTreeSet::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut named,
        );
        named.remove("ALL");
        assert!(named.len() > 15, "the scan found {named:?}");
        let missing: Vec<_> = named
            .iter()
            .filter(|name| {
                let icon = IconName::ALL
                    .iter()
                    .find(|icon| format!("{icon:?}") == **name)
                    .unwrap_or_else(|| panic!("IconName::{name} does not exist"));
                ShellIcons.load(&icon.path()).unwrap().is_none()
            })
            .collect();
        assert!(missing.is_empty(), "missing from ShellIcons: {missing:?}");
    }
}

macro_rules! provider {
    ($file:literal, $($prefix:literal),+) => {
        (&[$($prefix),+], concat!("icons/providers/", $file, ".svg"),
         include_bytes!(concat!("../../../assets/icons/providers/", $file, ".svg")))
    };
}

type ProviderIcon = (&'static [&'static str], &'static str, &'static [u8]);
const PROVIDERS: &[ProviderIcon] = &[
    provider!("telegram", "TinyASR "),
    provider!("nvidia", "Nemotron ", "Parakeet "),
    provider!("cohere", "Cohere "),
    provider!("openai", "Whisper "),
    provider!("qwen", "Qwen3"),
    provider!("generic", ""),
];

macro_rules! pill {
    ($($name:ident = $file:literal),+) => {
        /// The filled marks of the player on Talk back, and the marks of the flow bar: the icons of the app, with a heavier line and their weight
        /// in the middle of the box, because they are 11.5 px small in a circle.
        pub(crate) mod pill {
            $(pub const $name: &str = concat!("icons/pill/", $file, ".svg");)+
        }
        const PILL: &[(&str, &[u8])] = &[
            $((pill::$name, include_bytes!(concat!("../../../assets/icons/pill/", $file, ".svg")))),+
        ];
    };
}

pill!(
    CROSS = "x",
    CHECK = "check",
    UNDO = "undo",
    CLOCK = "clock",
    STOP = "stop",
    DOT = "dot",
    PLAY = "play",
    PAUSE = "pause"
);

pub(crate) fn model_icon(name: &str) -> &'static str {
    PROVIDERS
        .iter()
        .find(|(prefixes, _, _)| prefixes.iter().any(|prefix| name.starts_with(prefix)))
        .expect("the empty prefix matches every model")
        .1
}

/// The app icon and the app's own icons first, then the GPUI Kit defaults its controls use.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, _, data)) = APP_ICONS.iter().find(|(_, icon, _)| *icon == path) {
            return Ok(Some(Cow::Borrowed(*data)));
        }
        if let Some((_, _, data)) = PROVIDERS.iter().find(|(_, icon, _)| *icon == path) {
            return Ok(Some(Cow::Borrowed(*data)));
        }
        if let Some((_, data)) = PILL.iter().find(|(icon, _)| *icon == path) {
            return Ok(Some(Cow::Borrowed(*data)));
        }
        match ShellIcons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => KitAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut listed = ShellIcons.list(path)?;
        listed.extend(
            PROVIDERS
                .iter()
                .filter(|(_, icon, _)| icon.starts_with(path))
                .map(|(_, icon, _)| SharedString::from(*icon)),
        );
        listed.extend(
            PILL.iter()
                .filter(|(icon, _)| icon.starts_with(path))
                .map(|(icon, _)| SharedString::from(*icon)),
        );
        listed.extend(KitAssets.list(path)?);
        Ok(listed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_icons_load_offline_and_unknown_models_use_the_waveform() {
        for (name, provider) in [
            ("TinyASR English", "telegram"),
            ("Parakeet v3 Q4", "nvidia"),
            ("Nemotron 3 Diarization", "nvidia"),
            ("Cohere Transcribe 2 Nano", "cohere"),
            ("Whisper Base Q5", "openai"),
            ("Qwen3.5 2B", "qwen"),
            ("S1-mini by Superwhisper", "generic"),
        ] {
            let path = model_icon(name);
            assert_eq!(path, format!("icons/providers/{provider}.svg"));
            assert!(AppAssets.load(path).unwrap().unwrap().starts_with(b"<svg"));
        }
    }

    #[test]
    fn inter_is_embedded_with_its_license_beside_it() {
        assert!(INTER_MEDIUM.starts_with(&[0, 1, 0, 0]), "TrueType header");
        assert!(INTER_SEMIBOLD.starts_with(&[0, 1, 0, 0]), "TrueType header");
        let license = include_str!("../../../assets/fonts/OFL.txt");
        assert!(license.contains("SIL OPEN FONT LICENSE Version 1.1"));
        assert!(license.contains("The Inter Project Authors"));
    }

    #[test]
    fn shell_icons_load_before_kit_defaults() {
        for icon in [
            "icons/house.svg",
            "icons/clock.svg",
            "icons/x.svg",
            "icons/close.svg",
            "icons/chevron-down.svg",
        ] {
            assert!(AppAssets.load(icon).unwrap().is_some(), "{icon}");
        }
        assert!(AppAssets.load("icons/missing.svg").is_err());
    }

    #[test]
    fn every_place_draws_the_app_icon_at_its_own_pixels() {
        use crate::theme::{about, size};
        for points in [size::SIDEBAR_BADGE, about::HERO_ICON, about::WINDOW_ICON] {
            for scale in [1.0, 2.0] {
                let bytes = AppAssets.load(app_icon(points, scale)).unwrap().unwrap();
                let picture = image::load_from_memory(&bytes).unwrap().to_rgba8();
                let pixels = (points * scale) as u32;
                assert_eq!(
                    picture.dimensions(),
                    (pixels, pixels),
                    "{points} at {scale}x"
                );
                assert_eq!(picture.get_pixel(0, 0)[3], 0, "the corner is round");
            }
            // Between two whole scales the next larger picture shrinks by less than half, which
            // the window still smooths.
            for scale in [1.25, 1.5, 1.75] {
                let bytes = AppAssets.load(app_icon(points, scale)).unwrap().unwrap();
                let width = image::load_from_memory(&bytes).unwrap().width() as f32;
                let shrinks = width / (points * scale);
                assert!(
                    (1.0..2.0).contains(&shrinks),
                    "{points} at {scale}x: {shrinks}"
                );
            }
        }
        assert_eq!(app_icon(104.0, 3.0), "images/app-icon-208.png");
    }
}
