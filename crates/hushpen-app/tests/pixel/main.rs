//! Offscreen pixel tests: the real window at 1175x750 rendered by GPUI's wgpu
//! headless renderer (Mesa lavapipe), with no X server and no display.
//!
//! Linux containers only: `cargo test -p hushpen-app --features pixel-tests
//! -- --test-threads=2` (services.yaml `test-pixel`). Captures are at scale 2,
//! so a 1175x750 window is 2350x1500 pixels.
//!
//! Environment:
//! - `HUSHPEN_PIXEL_BASELINES`: folder with the approved PNGs. Default:
//!   `tests/pixel/baselines` in the crate.
//! - `HUSHPEN_PIXEL_OUT`: where actual and diff images and the scan reports go.
//!   Default: the temp folder (the container sets `TMPDIR` to the data drive).
//! - `HUSHPEN_PIXEL_UPDATE=1`: write the captures into the baselines folder
//!   instead of comparing. The repo mounts read-only in the container, so an
//!   update run points `HUSHPEN_PIXEL_BASELINES` at a writable folder first.
#![cfg(feature = "pixel-tests")]

mod compare;
mod scan;
mod scenes;

use compare::{Outcome, compare, diff_image};
use gpui_kit::{AppContext as _, HeadlessAppContext, px, size};
use gpui_wgpu::CosmicTextSystem;
use hushpen_app::assets::{AppAssets, register_fonts};
use hushpen_app::flow_bar::view::{
    CANCELLED_TEXT, Preview, Props, STARTING_TEXT, WAVE_BARS, at_rest, drawn_wave, margin,
    measure_in, size_of,
};
use hushpen_app::flow_bar::working::{LONG_WAIT_MS, Mix, Stage};
use hushpen_app::mic::{MicBackend, MicSession};
use hushpen_app::settings::SettingsPage;
use hushpen_app::shell::{Shell, TWO_COLUMNS};
use hushpen_app::theme::{self, Appearance, chrome, size, space};
use hushpen_app::views::View;
use hushpen_audio::{CaptureError, EventSink, InputDevice};
use hushpen_core::flow_bar::{Ask, BarState, learn_text, result_text};
use hushpen_core::meeting;
use hushpen_core::onboarding::Step;
use hushpen_core::permission::{Access, Preflight};
use image::RgbaImage;
use scenes::{AgentsShot, FilesShot, Scene, SettingsShot, Shot, TalkShot};
use std::path::PathBuf;
use std::sync::Arc;

fn baselines_dir() -> PathBuf {
    std::env::var_os("HUSHPEN_PIXEL_BASELINES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/pixel/baselines"))
}

fn out_dir() -> PathBuf {
    std::env::var_os("HUSHPEN_PIXEL_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("hushpen-pixel"))
}

fn updating() -> bool {
    std::env::var_os("HUSHPEN_PIXEL_UPDATE").is_some_and(|value| value == "1")
}

/// A headless app with the palette forced, so a capture does not depend on the desktop. Reduce
/// Motion is on, so every animation shows its final state and a capture is a settled frame.
fn headless_in(appearance: Appearance) -> HeadlessAppContext {
    // The fallback family is only for glyphs Inter lacks; the app embeds Inter.
    let text = Arc::new(CosmicTextSystem::new("DejaVu Sans"));
    let mut cx = HeadlessAppContext::with_platform(text, Arc::new(AppAssets), || {
        gpui_kit::platform::current_headless_renderer()
    });
    cx.update(|cx| {
        gpui_kit::init(cx);
        register_fonts(cx);
        theme::install(cx);
        theme::force(Some(appearance), cx);
        cx.set_reduce_motion(true);
    });
    cx
}

/// The pixels of a capture for one logical pixel.
const SCALE: u32 = 2;

/// A capture's size in pixels for a window `width` by `height` points.
fn pixels(width: f32, height: f32) -> (u32, u32) {
    (width as u32 * SCALE, height as u32 * SCALE)
}

/// Hex color at a point given in logical pixels.
fn hex_at(image: &RgbaImage, x: u32, y: u32) -> String {
    let [r, g, b, _] = image.get_pixel(x * SCALE, y * SCALE).0;
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Where the rows of the sidebar start: under the title bar strip and the icon with the name.
const NAV_TOP: f32 = space::SIDEBAR_TOP + size::SIDEBAR_BADGE + space::MD;

/// A point inside a sidebar row's fill, right of its label, in a window `height` points high.
/// Rows are 2 px apart, and Settings is at the bottom.
fn nav_fill_point(index: u32, view: View, height: u32) -> (u32, u32) {
    let row = size::NAV_ITEM_HEIGHT;
    let y = if view == View::Settings {
        height as f32 - space::SM - row / 2.0
    } else {
        NAV_TOP + (row + space::XXS) * index as f32 + row / 2.0
    };
    (200, y as u32)
}

/// `color` (`0xRRGGBBAA`) laid over the opaque `base`, as `#RRGGBB`.
fn over(color: u32, base: u32) -> String {
    let alpha = (color & 0xFF) as f32 / 255.0;
    let mix = |shift: u32| {
        let top = ((color >> (24 - shift)) & 0xFF) as f32;
        let under = ((base >> (16 - shift)) & 0xFF) as f32;
        (top * alpha + under * (1.0 - alpha)).round() as u32
    };
    format!("#{:02X}{:02X}{:02X}", mix(0), mix(8), mix(16))
}

fn channels(hex: &str) -> [i32; 3] {
    let value = i32::from_str_radix(hex.trim_start_matches('#'), 16).expect("a hex color");
    [value >> 16 & 0xFF, value >> 8 & 0xFF, value & 0xFF]
}

/// Asserts each channel of `actual` is within `tolerance` of `want`.
fn assert_near(actual: &str, want: &str, tolerance: i32, what: &str) {
    let (a, w) = (channels(actual), channels(want));
    assert!(
        (0..3).all(|index| (a[index] - w[index]).abs() <= tolerance),
        "{what}: {actual} is not within {tolerance} of {want}"
    );
}

/// The data folder of a capture: one fixed path per tag, so the folder text in the Settings and
/// About rows reads the same in every run. A random tempdir would put its changing suffix into
/// the baselines.
fn pixel_data_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("hushpen-pixel").join(tag);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn check_image(name: &str, image: &RgbaImage, failures: &mut Vec<String>) {
    let path = baselines_dir().join(format!("{name}.png"));
    if updating() {
        std::fs::create_dir_all(baselines_dir()).expect("create the baselines folder");
        image.save(&path).expect("write the baseline");
        return;
    }
    let baseline = match image::open(&path) {
        Ok(baseline) => baseline.to_rgba8(),
        Err(error) => {
            failures.push(format!(
                "{name}: no baseline at {} ({error}); approve one with HUSHPEN_PIXEL_UPDATE=1",
                path.display()
            ));
            return;
        }
    };
    let outcome = compare(image, &baseline);
    if outcome.passed() {
        return;
    }
    let out = out_dir();
    std::fs::create_dir_all(&out).expect("create the output folder");
    let actual_path = out.join(format!("{name}-actual.png"));
    let diff_path = out.join(format!("{name}-diff.png"));
    image.save(&actual_path).expect("write the capture");
    diff_image(image, &baseline)
        .save(&diff_path)
        .expect("write the diff");
    let why = match outcome {
        Outcome::SizeChanged { actual, baseline } => {
            format!("size {actual:?} but the baseline is {baseline:?}")
        }
        Outcome::Different {
            pixels,
            largest_step,
        } => format!("{pixels} pixels differ (largest channel step {largest_step})"),
        Outcome::Same => unreachable!("a passing outcome returned above"),
    };
    failures.push(format!("{name}: {why}; diff {}", diff_path.display()));
}

/// The window chrome that every shell capture shares: the content and sidebar colors, the
/// drawn window lights on Linux, a neutral selection fill on the active row only, and a sidebar
/// with no color anywhere (icons and labels are gray). The toolbar has no line under it, unless
/// the content is `scrolled`: then the rows clip at its bottom edge.
fn assert_shell_tokens(
    image: &RgbaImage,
    appearance: Appearance,
    selected: Option<View>,
    scrolled: bool,
    name: &str,
) {
    let (content, selection) = match appearance {
        Appearance::Dark => (theme::dark::CONTENT, theme::dark::NAV_SELECTION),
        Appearance::Light => (theme::light::CONTENT, theme::light::SELECTION),
    };
    let content = format!("{:06X}", content >> 8);
    let sidebar_base = if appearance.is_dark() {
        chrome::SIDEBAR_SOLID_DARK
    } else {
        chrome::SIDEBAR_SOLID_LIGHT
    };
    // Between the toolbar and the first panel: the content color in every view.
    assert_eq!(
        hex_at(image, 500, 47),
        format!("#{content}"),
        "{name}: content"
    );
    assert_eq!(
        hex_at(image, 100, 450),
        format!("#{sidebar_base:06X}"),
        "{name}: sidebar"
    );
    assert_eq!(hex_at(image, 26, 26), "#FF5F57", "{name}: close light");
    assert_eq!(hex_at(image, 46, 26), "#FEBC2E", "{name}: minimize light");
    let selection = over(selection, sidebar_base);
    // Manual has no sidebar row; Home stays selected while it shows. Settings stays selected
    // for the views that open from it.
    let selected = selected.map(|view| match view {
        View::Manual => View::Home,
        view if view.in_settings() => View::Settings,
        view => view,
    });
    // Agents is a row only while its switch is on.
    let agents = selected == Some(View::Agents);
    let rows = View::SIDEBAR.into_iter();
    let rows = rows.filter(|view| *view != View::Agents || agents);
    for (index, view) in rows.enumerate() {
        let (x, y) = nav_fill_point(index as u32, view, image.height() / SCALE);
        let want = if Some(view) == selected {
            selection.clone()
        } else {
            format!("#{sidebar_base:06X}")
        };
        assert_near(
            &hex_at(image, x, y),
            &want,
            1,
            &format!("{name}: sidebar item {}", view.key()),
        );
    }
    for y in (NAV_TOP as u32 * SCALE)..image.height() {
        for x in 0..(space::SIDEBAR_WIDTH as u32 * SCALE) {
            let [r, g, b, _] = image.get_pixel(x, y).0;
            let spread = r.max(g).max(b) - r.min(g).min(b);
            assert!(
                spread <= 6,
                "{name}: the sidebar has a colored pixel {r},{g},{b} at ({x}, {y})"
            );
        }
    }
    if scrolled {
        return;
    }
    // The toolbar title sits on the content color: no line under the toolbar at its bottom edge.
    // One level is the far tail of the About icon's shadow, which the scroll area clips there;
    // a hairline is 10 or more.
    let toolbar_bottom = space::TOOLBAR_HEIGHT as u32;
    for x in (space::SIDEBAR_WIDTH as u32 + 4)..(image.width() / SCALE - 4) {
        assert_near(
            &hex_at(image, x, toolbar_bottom),
            &hex_at(image, x, toolbar_bottom - 1),
            1,
            &format!("{name}: a line under the toolbar at x {x}"),
        );
    }
}

/// One default microphone, so the capture does not depend on the container's audio devices.
pub struct OneMicrophone;

impl MicBackend for OneMicrophone {
    fn list(&self) -> Result<Vec<InputDevice>, CaptureError> {
        Ok(vec![InputDevice {
            id: "built-in".into(),
            name: "Built-in Microphone".into(),
            is_default: true,
            connection: Some(hushpen_audio::Connection::BuiltIn),
        }])
    }

    fn start(
        &self,
        _device: &str,
        _path: PathBuf,
        _sink: EventSink,
    ) -> Result<Box<dyn MicSession>, CaptureError> {
        Err(CaptureError::unavailable("a pixel test records nothing"))
    }
}

/// Microphone granted, Accessibility and Input Monitoring revoked.
pub struct Revoked;

impl Preflight for Revoked {
    fn microphone(&self) -> Access {
        Access::Granted
    }

    fn post_event(&self) -> Access {
        Access::Denied
    }

    fn listen_event(&self) -> Access {
        Access::Denied
    }
}

/// The sidebar row a scene highlights.
fn selected_view(scene: Scene) -> Option<View> {
    match scene {
        Scene::Shell | Scene::History | Scene::HistoryDetail | Scene::HistorySelect => {
            Some(View::History)
        }
        Scene::HistoryClear
        | Scene::HistoryRead
        | Scene::HistoryReadDetail
        | Scene::HistoryLearn => Some(View::History),
        Scene::Home | Scene::HomeRecent | Scene::HomeEmpty | Scene::HomeBlocked => Some(View::Home),
        Scene::Dictionary => Some(View::Dictionary),
        Scene::Notes | Scene::NotesEmpty | Scene::NoteDetail | Scene::MeetingDetail => {
            Some(View::History)
        }
        Scene::CleanupProfile => Some(View::Settings),
        Scene::Files(FilesShot::DragOver) | Scene::Talk(TalkShot::Drop) => None,
        Scene::Files(_) => Some(View::Manual),
        Scene::Talk(_) => Some(View::TalkBack),
        Scene::Agents(AgentsShot::All) => None,
        Scene::Agents(_) => Some(View::Agents),
        Scene::Models
        | Scene::ModelsBottom
        | Scene::ModelsHead
        | Scene::ModelsSearch
        | Scene::ModelsNoMatch
        | Scene::ModelsCleanupReady
        | Scene::ModelsLongRecordings => Some(View::Models),
        Scene::Devices | Scene::DevicesBottom => Some(View::Devices),
        // The scrim dims the whole window, so the shell colors do not hold under a sheet.
        Scene::ModelsDetails
        | Scene::ModelsPacks
        | Scene::ModelsAccess
        | Scene::Voices(_)
        | Scene::EnhanceTune
        | Scene::EnhanceFind
        | Scene::PromptQwen
        | Scene::PromptS1
        | Scene::DictionaryPreview
        | Scene::DevicesAdd(_)
        | Scene::DevicesDetail
        | Scene::DevicesKeep
        | Scene::DevicesShare => None,
        // The open menu floats over the list with its own surface.
        Scene::ModelsDevice => None,
        Scene::About | Scene::AboutBottom | Scene::AboutChecked | Scene::FocusButton => {
            Some(View::About)
        }
        Scene::Settings(_) | Scene::Menu(_) | Scene::ShortcutRecorder | Scene::FocusSwitch => {
            Some(View::Settings)
        }
        Scene::EndpointFailure => Some(View::Devices),
        Scene::Onboarding(_) | Scene::PermissionsChanged | Scene::Capabilities(_) => None,
    }
}

/// Runs the three scans over a capture: color only inside the controls and words that may
/// have it, only the lines a group draws, and rows of one line plus at most one line of help.
/// The reports go to the output folder. Returns what broke a rule.
fn scan_shot(scene: Scene, name: &str, shot: &Shot, failures: &mut Vec<String>) {
    let (colors, color_problems) = scan::colored_regions(&shot.image, &shot.nodes);
    let (lines, line_problems) = scan::line_report(&shot.image, &shot.nodes);
    let (rows, row_problems) = if scene.has_rows() {
        scan::row_report(&shot.nodes)
    } else {
        (String::new(), Vec::new())
    };
    let out = out_dir();
    std::fs::create_dir_all(&out).expect("create the output folder");
    std::fs::write(
        out.join(format!("{name}-scan.txt")),
        format!("{colors}{lines}{rows}"),
    )
    .expect("write the scan report");
    for problem in color_problems
        .into_iter()
        .chain(line_problems)
        .chain(row_problems)
        .chain(scan::cut_buttons(&shot.nodes))
    {
        failures.push(format!("{name}: {problem}"));
    }
}

fn check_scenes(scenes: &[Scene], appearance: Appearance) {
    let mut failures = Vec::new();
    for scene in scenes {
        let shot = scenes::capture(*scene, appearance);
        let name = format!("{}-{}", scene.name(), appearance.key());
        let window = pixels(space::WINDOW_WIDTH, space::WINDOW_HEIGHT);
        assert_eq!(shot.image.dimensions(), window, "{name}");
        check_image(&name, &shot.image, &mut failures);
        scan_shot(*scene, &name, &shot, &mut failures);
        if let Some(view) = selected_view(*scene) {
            let scrolled = matches!(
                scene,
                Scene::AboutBottom
                    | Scene::HomeRecent
                    | Scene::ModelsBottom
                    // The sort header stays under the toolbar, and its card has an edge.
                    | Scene::ModelsHead
                    | Scene::ModelsLongRecordings
                    | Scene::DevicesBottom
                    | Scene::Settings(
                        SettingsShot::Bottom | SettingsShot::Search | SettingsShot::NoMatch
                    )
                    | Scene::Files(FilesShot::Queue)
            );
            assert_shell_tokens(&shot.image, appearance, Some(view), scrolled, &name);
        }
    }
    assert!(
        failures.is_empty(),
        "pixel baselines failed:\n{}",
        failures.join("\n")
    );
}

/// The window on a screen that has no room for the whole one, in points: the least size it takes.
const LEAST: (f32, f32) = (940.0, 600.0);

/// The views that must still fit their controls in the least window.
fn least_scenes() -> Vec<Scene> {
    vec![
        Scene::Home,
        Scene::Settings(SettingsShot::Page(SettingsPage::General)),
        Scene::Models,
        Scene::History,
        Scene::Talk(TalkShot::Empty),
        Scene::Talk(TalkShot::Recent),
        Scene::Talk(TalkShot::Reading),
        Scene::Talk(TalkShot::NoModel),
        Scene::Agents(AgentsShot::Found),
    ]
}

/// Those of Agents, in its own test.
fn agents_least_scenes() -> Vec<Scene> {
    vec![
        Scene::Agents(AgentsShot::Found),
        Scene::Agents(AgentsShot::NoVoice),
        Scene::Agents(AgentsShot::Low),
        Scene::Agents(AgentsShot::All),
    ]
}

fn check_least(appearance: Appearance, scenes: Vec<Scene>) {
    let mut failures = Vec::new();
    for scene in scenes {
        let shot = scenes::capture_at(scene, appearance, LEAST);
        let name = format!("{}-least-{}", scene.name(), appearance.key());
        assert_eq!(shot.image.dimensions(), pixels(LEAST.0, LEAST.1), "{name}");
        check_image(&name, &shot.image, &mut failures);
        scan_shot(scene, &name, &shot, &mut failures);
        if let Some(view) = selected_view(scene) {
            let scrolled = matches!(scene, Scene::Agents(AgentsShot::Low));
            assert_shell_tokens(&shot.image, appearance, Some(view), scrolled, &name);
        }
    }
    assert!(
        failures.is_empty(),
        "pixel baselines failed:\n{}",
        failures.join("\n")
    );
}

/// The name of the picture of the path in Settings on a screen with one pixel per point.
fn path_at_one(appearance: Appearance) -> String {
    format!("settings-path-1x-{}", appearance.key())
}

/// On a screen with one pixel per point the lines between the steps of the path are there: whole
/// pixels in one color from tile to tile, and whole dots on the way to a step that is off.
#[test]
fn the_path_in_settings_has_its_lines_at_scale_one() {
    let mut failures = Vec::new();
    let light = over(theme::light::LABEL_TERTIARY, theme::light::GROUP >> 8);
    let dark = over(theme::dark::CONNECTOR, theme::dark::GROUP >> 8);
    for (appearance, line, high) in [(Appearance::Light, light, 1), (Appearance::Dark, dark, 2)] {
        let line = channels(&line);
        let scene = Scene::Settings(SettingsShot::Page(SettingsPage::General));
        let window = (space::WINDOW_WIDTH, space::WINDOW_HEIGHT);
        let shot = scenes::capture_scaled(scene, appearance, window, 1.0);
        let name = path_at_one(appearance);
        let rect = |id: &str| {
            let node = shot.nodes.iter().find(|node| node.id == id);
            node.unwrap_or_else(|| panic!("{name}: no {id}")).rect
        };
        let card = rect("settings.path");
        let (left, top) = (card.x.round() as u32, card.y.round() as u32);
        let (width, height) = (card.w.round() as u32, card.h.round() as u32);
        let picture = image::imageops::crop_imm(&shot.image, left, top, width, height).to_image();
        check_image(&name, &picture, &mut failures);

        let steps = ["key", "microphone", "model", "cleanup", "app"]
            .map(|step| rect(&format!("settings.path.{step}")));
        for (index, pair) in steps.windows(2).enumerate() {
            let middle = |step: scan::Rect| step.x + step.w / 2.0;
            // Clear of the tiles, and of the arrow head at the end.
            let (from, to) = (middle(pair[0]) + 34.0, middle(pair[1]) - 44.0);
            let (from, to) = (from.ceil() as u32, to.floor() as u32);
            let tile = pair[0].y.round() as u32;
            let drawn = |y: u32| {
                let on = |x: &u32| {
                    let pixel = shot.image.get_pixel(*x, y).0;
                    (0..3).all(|at| (i32::from(pixel[at]) - line[at]).abs() <= 2)
                };
                (from..to).filter(on).count() as u32
            };
            let rows: Vec<u32> = (tile + 15..tile + 31)
                .map(drawn)
                .filter(|n| *n > 0)
                .collect();
            let long = to - from;
            // Only the step of AI cleanup is off here, so the line to it has dots.
            let whole = |n: &u32| match index {
                2 => (long * 2 / 5..=long * 7 / 10).contains(n),
                _ => *n == long,
            };
            if rows.len() != high || !rows.iter().all(whole) {
                failures.push(format!(
                    "{name}: line {index} has {rows:?} of {long} pixels"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every page of Settings where its cards are the narrowest: the first width with two columns,
/// and the least window.
#[test]
fn every_help_of_settings_fits_one_line() {
    let mut failures = Vec::new();
    for window in [(TWO_COLUMNS, space::WINDOW_HEIGHT), LEAST] {
        for page in SettingsPage::ALL {
            let scene = Scene::Settings(SettingsShot::Unfolded(page));
            let shot = scenes::capture_at(scene, Appearance::Light, window);
            let (texts, problems) = scan::help_report(&shot.nodes);
            // General needs no help, and Permissions shows the words of the first-run steps.
            let bare = [SettingsPage::General, SettingsPage::Permissions].contains(&page);
            if texts == 0 && !bare {
                failures.push(format!("{page:?} at {}: no help found", window.0));
            }
            failures.extend(
                problems
                    .into_iter()
                    .map(|problem| format!("{page:?} at {}: {problem}", window.0)),
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_views_fit_the_least_window_in_dark() {
    check_least(Appearance::Dark, least_scenes());
}

#[test]
fn the_views_fit_the_least_window_in_light() {
    check_least(Appearance::Light, least_scenes());
}

#[test]
fn the_shell_home_and_onboarding_match_their_approved_dark_baselines() {
    check_scenes(&Scene::shell_and_onboarding(), Appearance::Dark);
}

#[test]
fn the_shell_home_and_onboarding_match_their_approved_light_baselines() {
    check_scenes(&Scene::shell_and_onboarding(), Appearance::Light);
}

#[test]
fn every_view_and_dialog_matches_its_approved_dark_baseline() {
    check_scenes(&Scene::views(), Appearance::Dark);
}

#[test]
fn every_view_and_dialog_matches_its_approved_light_baseline() {
    check_scenes(&Scene::views(), Appearance::Light);
}

/// Talk back and Transcribe, in the normal and in the least window. Each appearance and each page is
/// a test of its own, so they run side by side.
fn check_talk_back(appearance: Appearance) {
    check_scenes(&Scene::talk(), appearance);
    check_least(
        appearance,
        vec![
            Scene::Talk(TalkShot::Empty),
            Scene::Talk(TalkShot::Recent),
            Scene::Talk(TalkShot::Reading),
            Scene::Talk(TalkShot::NoModel),
        ],
    );
}

#[test]
fn talk_back_matches_its_approved_baselines_in_light() {
    check_talk_back(Appearance::Light);
}

#[test]
fn talk_back_matches_its_approved_baselines_in_dark() {
    check_talk_back(Appearance::Dark);
}

#[test]
fn transcribe_matches_its_approved_baselines() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        check_scenes(&FilesShot::ALL.map(Scene::Files), appearance);
    }
}

#[test]
fn agents_match_their_approved_baselines() {
    let scenes: Vec<Scene> = AgentsShot::ALL.into_iter().map(Scene::Agents).collect();
    for appearance in [Appearance::Light, Appearance::Dark] {
        check_scenes(&scenes, appearance);
        check_least(appearance, agents_least_scenes());
    }
}

#[test]
fn devices_and_their_sheets_match_their_approved_baselines() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        check_scenes(&Scene::devices(), appearance);
    }
}

#[test]
fn home_history_and_about_match_their_approved_baselines() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        check_scenes(
            &[
                Scene::Home,
                Scene::HomeRecent,
                Scene::HomeEmpty,
                Scene::History,
                Scene::About,
            ],
            appearance,
        );
        check_least(appearance, vec![Scene::Home]);
    }
}

#[test]
fn speech_models_match_their_approved_baselines() {
    let scenes = [
        Scene::Models,
        Scene::ModelsBottom,
        Scene::ModelsDetails,
        Scene::ModelsPacks,
        Scene::ModelsHead,
        Scene::ModelsSearch,
        Scene::ModelsNoMatch,
        Scene::ModelsCleanupReady,
        Scene::ModelsLongRecordings,
        Scene::ModelsAccess,
        Scene::ModelsDevice,
    ];
    for appearance in [Appearance::Light, Appearance::Dark] {
        check_scenes(&scenes, appearance);
        check_least(appearance, vec![Scene::Models]);
    }
}

/// The text of each etched model label sits in the middle of its plate: the space above the cap
/// tops and the space below the baseline differ by half a point at most, in Light and Dark.
#[test]
fn model_badges_center_their_caps() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let shot = scenes::capture(Scene::ModelsBottom, appearance);
        let badges: Vec<_> = shot
            .nodes
            .iter()
            .filter(|node| node.visible && node.id.starts_with("models.new."))
            .collect();
        assert!(badges.len() >= 2, "{appearance:?}: the badges are drawn");
        for node in badges {
            let (top, bottom) = cap_gaps(&shot.image, node.rect, appearance);
            println!(
                "BADGE {appearance:?} {} top {top:.2} bottom {bottom:.2}",
                node.id
            );
            assert!(
                (top - bottom).abs() <= 0.5,
                "{appearance:?} {}: {top:.2} pt above the caps, {bottom:.2} pt below; \
                 center the cap height, not the line box",
                node.id
            );
        }
    }
}

/// The space in points above and below the text inside an etched label. A pixel's ink is how far
/// it went from the plate, in that row, toward the text: lighter in Dark, darker in Light, so the
/// pressed-in copy of the text (the other way) does not count. A part-covered edge row counts by
/// its share.
fn cap_gaps(image: &RgbaImage, rect: scan::Rect, appearance: Appearance) -> (f32, f32) {
    let scale = SCALE as f32;
    let gray = |x: f32, y: u32| {
        let [r, g, b, _] = image.get_pixel(x as u32, y).0;
        (f32::from(r) + f32::from(g) + f32::from(b)) / 3.0
    };
    // The plate paints from its layout top snapped to a whole pixel.
    let top = (rect.y * scale).round();
    let bottom = top + rect.h * scale;
    // The plate in each row, left of the text; its edges and gradient change row by row.
    let plate_x = (rect.x + 3.0) * scale;
    let (left, right) = ((rect.x + 5.0) * scale, (rect.right() - 5.0) * scale);
    let toward_text = if appearance.is_dark() { 1.0 } else { -1.0 };
    let rows: Vec<(u32, f32)> = ((top + scale).ceil() as u32..(bottom - scale).floor() as u32)
        .map(|y| {
            let plate = gray(plate_x, y);
            let most = (left as u32..right as u32)
                .map(|x| (gray(x as f32, y) - plate) * toward_text)
                .fold(0.0, f32::max);
            (y, most)
        })
        .collect();
    // Full ink: the strongest pixel of the text, inside a stem.
    let full = rows.iter().map(|&(_, most)| most).fold(0.0, f32::max);
    let ink: Vec<(u32, f32)> = rows
        .into_iter()
        .map(|(y, most)| (y, most / full))
        .filter(|&(_, most)| most > 0.05)
        .collect();
    let (first, last) = (ink[0], ink[ink.len() - 1]);
    let ink_top = first.0 as f32 + (1.0 - first.1);
    let ink_bottom = last.0 as f32 + last.1;
    ((ink_top - top) / scale, (bottom - ink_bottom) / scale)
}

/// Every scene has one Light and one Dark baseline, at the window size at scale two, that differ and
/// follow the palette; no baseline of the old window size or of a scene that is gone is left.
#[test]
fn the_light_and_dark_baselines_differ_and_follow_the_palette_for_every_scene() {
    if updating() {
        return;
    }
    let load = |name: String| {
        image::open(baselines_dir().join(format!("{name}.png")))
            .unwrap_or_else(|error| panic!("{name}: {error}"))
            .to_rgba8()
    };
    let margin = (
        space::WINDOW_WIDTH as u32 - 15,
        space::WINDOW_HEIGHT as u32 - 30,
    );
    let mut known = Vec::new();
    for scene in Scene::all() {
        let name = scene.name();
        let dark = load(format!("{name}-dark"));
        let light = load(format!("{name}-light"));
        let window = pixels(space::WINDOW_WIDTH, space::WINDOW_HEIGHT);
        assert_eq!(dark.dimensions(), window, "{name}: dark size");
        assert_eq!(light.dimensions(), window, "{name}: light size");
        assert_ne!(dark, light, "{name}");
        // The right margin of the content pane: no view draws there, not even a full list. A
        // sheet dims it with the scrim.
        let content = |scrim: u32, content: u32| {
            if scene.has_sheet() {
                over(scrim, content >> 8)
            } else {
                format!("#{:06X}", content >> 8)
            }
        };
        assert_near(
            &hex_at(&dark, margin.0, margin.1),
            &content(theme::dark::SCRIM, theme::dark::CONTENT),
            1,
            &format!("{name}: dark content"),
        );
        assert_near(
            &hex_at(&light, margin.0, margin.1),
            &content(theme::light::SCRIM, theme::light::CONTENT),
            1,
            &format!("{name}: light content"),
        );
        known.push(format!("{name}-dark.png"));
        known.push(format!("{name}-light.png"));
    }
    for scene in least_scenes().into_iter().chain(agents_least_scenes()) {
        for appearance in [Appearance::Dark, Appearance::Light] {
            known.push(format!("{}-least-{}.png", scene.name(), appearance.key()));
        }
    }
    for appearance in [Appearance::Dark, Appearance::Light] {
        known.push(format!("{}.png", path_at_one(appearance)));
    }
    let flow_bars: Vec<String> = flow_bar_states()
        .into_iter()
        .map(|(name, _)| format!("{name}.png"))
        .collect();
    for entry in std::fs::read_dir(baselines_dir()).expect("read the baselines folder") {
        let file = entry.expect("a folder entry").file_name();
        let file = file.to_string_lossy();
        assert!(
            known.iter().any(|name| *name == file) || flow_bars.iter().any(|name| *name == file),
            "{file} is a baseline no scene or flow bar state takes"
        );
    }
}

#[test]
fn onboarding_takes_the_whole_window_with_no_sidebar() {
    for (appearance, content) in [
        (Appearance::Dark, theme::dark::CONTENT),
        (Appearance::Light, theme::light::CONTENT),
    ] {
        let shot = scenes::capture(Scene::Onboarding(Step::Permissions), appearance);
        let content = format!("#{:06X}", content >> 8);
        assert_eq!(hex_at(&shot.image, 100, 450), content, "no sidebar color");
        assert_eq!(hex_at(&shot.image, 26, 26), "#FF5F57", "close light");
        assert_eq!(hex_at(&shot.image, 46, 26), "#FEBC2E", "minimize light");
    }
}

/// `scan::cut_buttons` picks its boxes by id, so a renamed id would pass unseen.
#[test]
fn the_shortcut_and_menu_buttons_keep_their_letters() {
    for (page, id) in [
        (SettingsPage::Shortcuts, "settings.shortcut.hold.text"),
        (SettingsPage::General, "settings.general.profile.current"),
    ] {
        let scene = Scene::Settings(SettingsShot::Page(page));
        let shot = scenes::capture(scene, Appearance::Dark);
        assert!(
            shot.nodes.iter().any(|node| node.id == id && node.visible),
            "{id} is not on the page"
        );
        assert_eq!(scan::cut_buttons(&shot.nodes), Vec::<String>::new());
    }
}

/// A search on a page of Settings shows the names of the matching rows, and nothing else.
#[test]
fn a_settings_search_shows_only_the_matching_rows() {
    let shot = scenes::capture(
        Scene::Settings(SettingsShot::SearchOnPage),
        Appearance::Dark,
    );
    let shown = |id: &str| shot.nodes.iter().any(|node| node.id == id && node.visible);
    for id in ["settings.hit.audio.mic", "settings.hit.storage.retention"] {
        assert!(shown(id), "{id} shows");
    }
    for id in ["settings.hit.storage.dataFolder", "settings.dictate"] {
        assert!(!shown(id), "{id} is filtered out");
    }
}

fn flow_bar_states() -> Vec<(&'static str, Props)> {
    let mut listening = Props::new(BarState::Listening);
    listening.levels = (0..WAVE_BARS)
        .map(|n| 0.35 + 0.35 * (n as f32 * 1.3).sin().abs())
        .collect();
    // The processing wave at a fixed moment of a stage, with the float at its high point.
    let working = |stage: Stage, from: Option<Mix>, stage_ms: u64| Props {
        stage,
        from,
        stage_ms,
        work_ms: 650,
        ..Props::new(BarState::Transcribing)
    };
    let mut still = working(Stage::Transcribing, None, 0);
    still.still = true;
    // A shortcut reading under the pointer: Stop shows at the right.
    let mut reading_hover = working(Stage::Speaking, None, 420);
    reading_hover.hover = true;
    // The wait for the first sound of a shortcut reading, at rest and under the pointer.
    let starting = Props {
        message: STARTING_TEXT.into(),
        ..working(Stage::Starting, None, 700)
    };
    let starting_hover = Props {
        hover: true,
        ..starting.clone()
    };
    let message = |state: BarState, text: &str, open_history: bool| Props {
        message: text.into(),
        open_history,
        ..Props::new(state)
    };
    let asked = |ask: Ask| message(BarState::Ask(ask), &ask.text(), false);
    let mut history_hover = message(BarState::Error, "No speech heard", true);
    history_hover.hover = true;
    let mut recover_hover = message(BarState::Cancelled, CANCELLED_TEXT, false);
    recover_hover.hover = true;
    // A bar on its way in and one on its way out: the whole pill blurs and fades in place, at the
    // size of its state.
    let appearing = Props {
        presence: 0.9,
        blur: 2.5,
        ..listening.clone()
    };
    let leaving = Props {
        presence: 0.6,
        blur: 5.0,
        ..message(BarState::Undo, result_text(false), false)
    };
    // The wave folds into the tick: the bars half together, then the tick half drawn.
    let folding = |done: f32| {
        let wave = working(Stage::Transcribing, None, 420);
        let props = message(BarState::Undo, result_text(false), false);
        let mut layers = at_rest(&props);
        layers.middles[0].bars = drawn_wave(&wave);
        layers.middles[0].done = done;
        Props {
            layers: Some(layers),
            ..props
        }
    };
    vec![
        ("flowbar-idle", Props::new(BarState::Idle)),
        ("flowbar-appearing", appearing),
        ("flowbar-listening", listening),
        (
            "flowbar-transcribing",
            working(Stage::Transcribing, None, 420),
        ),
        (
            "flowbar-cleaning",
            working(Stage::Cleaning, Some(Stage::Transcribing.into()), 900),
        ),
        (
            "flowbar-long-ripple",
            working(Stage::Transcribing, None, LONG_WAIT_MS + 1_000),
        ),
        (
            "flowbar-long-breathe",
            working(Stage::Cleaning, None, LONG_WAIT_MS + 1_000),
        ),
        (
            "flowbar-transcribing-preparing",
            working(Stage::Preparing, None, 700),
        ),
        ("flowbar-transcribing-still", still),
        ("flowbar-reading-hover", reading_hover),
        ("flowbar-reading-starting", starting),
        ("flowbar-reading-starting-hover", starting_hover),
        (
            "flowbar-result",
            message(BarState::Result, result_text(false), false),
        ),
        (
            "flowbar-copied",
            message(BarState::Result, result_text(true), false),
        ),
        (
            "flowbar-undo",
            message(BarState::Undo, result_text(false), false),
        ),
        ("flowbar-folding-bars", folding(0.25)),
        ("flowbar-folding-tick", folding(0.55)),
        ("flowbar-leaving", leaving),
        (
            "flowbar-cancelled",
            message(BarState::Cancelled, CANCELLED_TEXT, false),
        ),
        ("flowbar-cancelled-hover", recover_hover),
        ("flowbar-note-saved", asked(Ask::NoteSaved)),
        ("flowbar-note-keep", asked(Ask::KeepNote)),
        (
            "flowbar-call-record",
            asked(Ask::Record(meeting::App::Zoom)),
        ),
        (
            "flowbar-call-recording",
            asked(Ask::Recording {
                seconds: 247,
                tell: false,
            }),
        ),
        ("flowbar-call-still", asked(Ask::StillRecording)),
        (
            "flowbar-learn",
            message(BarState::Learn, &learn_text("Zorvanta", false), false),
        ),
        (
            "flowbar-learned",
            message(BarState::Learned, &learn_text("Zorvanta", true), false),
        ),
        (
            "flowbar-error",
            message(BarState::Error, "No speech heard", true),
        ),
        ("flowbar-error-hover", history_hover),
        (
            "flowbar-error-plain",
            message(BarState::Error, "Transcription failed", false),
        ),
        (
            "flowbar-blocked",
            message(BarState::Blocked, "Another app holds the keyboard", true),
        ),
        (
            "flowbar-blocked-command",
            message(
                BarState::Blocked,
                "Turn on AI cleanup to edit by voice",
                false,
            ),
        ),
    ]
}

/// The sidebar draws its icon at 1x and at 2x with the picture made for it, pixel for pixel: a
/// larger picture shrunk by the window has broken lines and a jagged edge.
#[test]
fn the_sidebar_icon_is_its_own_picture_at_one_and_two() {
    for (scale, png) in [
        (
            1,
            &include_bytes!("../../../../assets/app-icons/32.png")[..],
        ),
        (
            2,
            &include_bytes!("../../../../assets/app-icons/64.png")[..],
        ),
    ] {
        let mut cx = headless_in(Appearance::Light);
        let handle = cx
            .open_window(
                size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
                |window, cx| {
                    window.set_scale_factor(scale as f32);
                    let shell = cx.new(|cx| Shell::new(window, cx));
                    cx.new(|cx| gpui_kit::base::Root::new(shell, window, cx))
                },
            )
            .expect("open the headless window");
        cx.run_until_parked();
        let image = cx
            .capture_screenshot(handle.into())
            .expect("capture the window");
        std::fs::create_dir_all(out_dir()).expect("create the output folder");
        image
            .save(out_dir().join(format!("shell-at-{scale}x.png")))
            .expect("write the capture");
        let icon = image::load_from_memory(png).expect("a PNG").to_rgba8();
        let left = (space::SM + size::NAV_ITEM_PADDING) as u32 * scale;
        let top = space::SIDEBAR_TOP as u32 * scale;
        let base = channels(&format!("#{:06X}", chrome::SIDEBAR_SOLID_LIGHT));
        for (x, y, pixel) in icon.enumerate_pixels() {
            let drawn = image.get_pixel(left + x, top + y).0;
            let alpha = f32::from(pixel[3]) / 255.0;
            for channel in 0..3 {
                let want = f32::from(pixel[channel]) * alpha + base[channel] as f32 * (1.0 - alpha);
                assert!(
                    (f32::from(drawn[channel]) - want).abs() <= 3.0,
                    "{scale}x: pixel ({x}, {y}) is {drawn:?}, the picture has {pixel:?}"
                );
            }
        }
    }
}

fn capture_flow_bar(props: Props) -> RgbaImage {
    capture_flow_bar_in(props, Appearance::Dark)
}

fn capture_flow_bar_in(mut props: Props, appearance: Appearance) -> RgbaImage {
    props.appearance = appearance;
    let mut cx = headless_in(appearance);
    // The window takes the size of the pill, so the line is measured before it opens.
    cx.update(|cx| measure_in(&mut props, cx));
    let (width, height) = props.frame.unwrap_or_else(|| size_of(&props));
    let around = 2.0 * margin(&props);
    let handle = cx
        .open_window(
            size(px(width + around), px(height + around)),
            move |window, cx| {
                let bar = cx.new(|_| Preview(props));
                cx.new(|cx| gpui_kit::base::Root::new(bar, window, cx))
            },
        )
        .expect("open the headless window");
    cx.run_until_parked();
    cx.capture_screenshot(handle.into())
        .expect("capture the window")
}

#[test]
fn every_flow_bar_state_matches_its_approved_baseline() {
    let mut failures = Vec::new();
    for (name, props) in flow_bar_states() {
        check_image(name, &capture_flow_bar(props), &mut failures);
    }
    assert!(
        failures.is_empty(),
        "pixel baselines failed:\n{}",
        failures.join("\n")
    );
}

#[test]
fn the_flow_bar_pill_stays_dark_in_a_light_appearance() {
    for (name, props) in flow_bar_states() {
        if props.presence < 1.0 {
            continue;
        }
        let light = capture_flow_bar_in(props, Appearance::Light);
        // Inside the round left end, clear of the edge and of the content.
        let [r, g, b, _] = light.get_pixel(4, light.height() / 2).0;
        assert_eq!(
            format!("#{r:02X}{g:02X}{b:02X}"),
            "#1F1F1F",
            "{name}: the pill keeps its dark HUD color in Light"
        );
    }
}

#[test]
fn the_flow_bar_is_a_compact_dark_pill_at_scale_two() {
    let image = capture_flow_bar(Props::new(BarState::Listening));
    assert_eq!(image.dimensions(), (236, 56), "118x28 at scale two");
    let [r, g, b, a] = image.get_pixel(4, 28).0;
    assert_eq!(
        format!("#{r:02X}{g:02X}{b:02X}"),
        "#252528",
        "the pill has the fill of a card in Dark"
    );
    assert_eq!(a, 255);
}

/// Proof for the owner, not a baseline: 30 frames over one second of the listening pill (live
/// words coming and going, the meter moving) and of the transcribing pill (the wave playing),
/// each frame in its own window at the size the app gives it. The frames stack into
/// `flowbar-frames.png` in `HUSHPEN_PIXEL_OUT`, one column per state, centered on a red line,
/// so a pill that changes size or a wave that drifts shows at a glance.
#[test]
fn the_flow_bar_holds_its_size_while_it_animates() {
    let words = [
        "",
        "so",
        "so the meeting",
        "so the meeting moved to Friday at noon with the whole team",
        "",
        "Friday",
    ];
    let listening = |frame: usize| Props {
        live: true,
        levels: (0..WAVE_BARS)
            .map(|n| 0.3 + 0.4 * ((n + frame) as f32 * 0.9).sin().abs())
            .collect(),
        message: words[frame / 5].into(),
        ..Props::new(BarState::Listening)
    };
    let transcribing = |frame: usize| Props {
        stage_ms: frame as u64 * 1000 / 30,
        work_ms: frame as u64 * 1000 / 30,
        ..Props::new(BarState::Transcribing)
    };
    // Cleaning right after Transcribing: the turn from the flow into the ribbon, then the
    // ribbon on its own, until just before the long wait turns it calmer.
    let cleaning = |frame: usize| Props {
        stage: Stage::Cleaning,
        from: Some(Stage::Transcribing.into()),
        stage_ms: frame as u64 * 1000 / 30,
        work_ms: 900 + frame as u64 * 1000 / 30,
        ..Props::new(BarState::Transcribing)
    };
    type PropsAt<'a> = &'a dyn Fn(usize) -> Props;
    let states: [(&str, PropsAt, Appearance); 4] = [
        ("listening", &listening, Appearance::Dark),
        ("transcribing", &transcribing, Appearance::Dark),
        ("cleaning", &cleaning, Appearance::Dark),
        ("cleaning-light", &cleaning, Appearance::Light),
    ];
    let (canvas, gap, scale) = (400u32, 8u32, 2u32);
    let mut columns = Vec::new();
    for (name, props_at, appearance) in states {
        let frames: Vec<RgbaImage> = (0..30)
            .map(|frame| {
                let image = capture_flow_bar_in(props_at(frame), appearance);
                println!(
                    "FLOWBAR_PIXELS {name:>12} {frame:>2} +{:>4} ms  {} x {} px",
                    frame * 1000 / 30,
                    image.width(),
                    image.height()
                );
                image
            })
            .collect();
        assert!(
            frames
                .iter()
                .all(|image| image.dimensions() == frames[0].dimensions()),
            "{name}: the pill changed size between frames"
        );
        columns.push(frames);
    }
    let w = canvas * scale;
    let h = columns[0][0].height();
    let mut strip = RgbaImage::from_pixel(
        w * columns.len() as u32,
        (h + gap) * 30 + gap,
        image::Rgba([235, 235, 235, 255]),
    );
    for (column, frames) in columns.iter().enumerate() {
        let left = w * column as u32;
        for (row, frame) in frames.iter().enumerate() {
            image::imageops::overlay(
                &mut strip,
                frame,
                i64::from(left + (w - frame.width()) / 2),
                i64::from(gap + (h + gap) * row as u32),
            );
        }
        for y in 0..strip.height() {
            strip.put_pixel(left + w / 2, y, image::Rgba([255, 59, 48, 255]));
        }
    }
    let out = out_dir();
    std::fs::create_dir_all(&out).expect("create the output folder");
    strip
        .save(out.join("flowbar-frames.png"))
        .expect("write the strip");
}

/// The ink of the wave in a scale-two capture of the 118 pt pill: for each bar, the centre of
/// its ink across and the ink's weight, plus the wave's ink centre up and down, in pixels.
/// Ink is how much lighter a pixel is than the pill. Columns 60 to 176 hold the wave and
/// nothing else: the round buttons sit in the ends.
fn wave_ink(image: &RgbaImage) -> (Vec<f64>, f64) {
    let pill = f64::from(0x25 + 0x25 + 0x28) / 3.0;
    let ink = |x: u32, y: u32| {
        let [r, g, b, _] = image.get_pixel(x, y).0;
        ((r as f64 + g as f64 + b as f64) / 3.0 - pill).max(0.0)
    };
    let (mut bars, mut run, mut total, mut moment_y) = (Vec::new(), (0.0, 0.0), 0.0, 0.0);
    // Rows 4..h-4 skip the pill's lighter 0.5 pt border, which would join every bar into one.
    let rows = 4..image.height() - 4;
    for x in 60..176 {
        let column: f64 = rows.clone().map(|y| ink(x, y)).sum();
        for y in rows.clone() {
            moment_y += ink(x, y) * (y as f64 + 0.5);
        }
        total += column;
        if column > 1.0 {
            run = (run.0 + column, run.1 + column * (x as f64 + 0.5));
        } else if run.0 > 0.0 {
            bars.push(run.1 / run.0);
            run = (0.0, 0.0);
        }
    }
    if run.0 > 0.0 {
        bars.push(run.1 / run.0);
    }
    (bars, moment_y / total.max(1.0))
}

/// The processing pill on a Retina screen (scale two), 60 frames at 60 fps: the pill never
/// moves, every bar keeps its place across, and the wave stays on the middle line. A bar
/// snapped to whole pixels would hop sideways or tilt the wave's centre by half a pixel.
#[test]
fn the_processing_wave_holds_still_at_scale_two() {
    for (name, stage) in [
        ("transcribing", Stage::Transcribing),
        ("cleaning", Stage::Cleaning),
    ] {
        let frames: Vec<RgbaImage> = (0..60u64)
            .map(|frame| {
                capture_flow_bar(Props {
                    stage,
                    from: (stage == Stage::Cleaning).then(|| Stage::Transcribing.into()),
                    stage_ms: frame * 1000 / 60,
                    work_ms: 900 + frame * 1000 / 60,
                    ..Props::new(BarState::Transcribing)
                })
            })
            .collect();
        let first = &frames[0];
        let middle = first.height() as f64 / 2.0;
        let (bars0, _) = wave_ink(first);
        let (mut sideways, mut off_middle) = (0.0f64, 0.0f64);
        for (index, frame) in frames.iter().enumerate() {
            assert_eq!(
                frame.dimensions(),
                first.dimensions(),
                "{name} {index}: size"
            );
            for y in 0..frame.height() {
                for x in (0..60).chain(176..frame.width()) {
                    assert_eq!(
                        frame.get_pixel(x, y),
                        first.get_pixel(x, y),
                        "{name} frame {index}: the pill moved at {x},{y}"
                    );
                }
            }
            let (bars, centre) = wave_ink(frame);
            assert_eq!(bars.len(), bars0.len(), "{name} frame {index}: bar count");
            for (a, b) in bars.iter().zip(&bars0) {
                sideways = sideways.max((a - b).abs());
            }
            off_middle = off_middle.max((centre - middle).abs());
        }
        println!(
            "WAVE_2X {name:>12}: {} bars, largest sideways move {sideways:.3} px, largest \
             distance from the middle line {off_middle:.3} px",
            bars0.len()
        );
        assert!(
            sideways < 0.15,
            "{name}: a bar moved {sideways:.3} px sideways"
        );
        assert!(
            off_middle < 0.15,
            "{name}: the wave left the middle line by {off_middle:.3} px"
        );
    }
}
