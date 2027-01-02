//! Scans of a capture against the hook tree the same frame gave: where color may appear, which
//! lines may appear, and how tall each row of a group is.

use hushpen_app::theme::{BODY, HELP, TOOLBAR_TITLE, TextToken, size};
use image::RgbaImage;
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    fn inflated(self, by: f32) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            w: self.w + 2.0 * by,
            h: self.h + 2.0 * by,
        }
    }

    fn has(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// One element the frame registered for the hook, in logical pixels of the window.
#[derive(Debug, Clone)]
pub struct Node {
    pub id: String,
    pub path: Vec<String>,
    pub role: Option<String>,
    pub rect: Rect,
    pub focused: bool,
    pub checked: Option<bool>,
    pub visible: bool,
}

impl Node {
    fn is(&self, role: &str) -> bool {
        self.role.as_deref() == Some(role)
    }
}

/// How far a ring or an anti-aliased edge reaches past the bounds of its control.
const BLEED: f32 = 3.0;
/// A pixel has a hue when its channels differ by more than this.
const HUE: u8 = 24;
/// The most two pixels of a line may differ from the pixels next to it and still be one line.
const EDGE: i32 = 4;
/// The shortest run of pixels that counts as a line, in logical pixels.
const MIN_LINE: f32 = 40.0;
/// The widest a push button is; a wider pressable element is a list row.
const WIDEST_BUTTON: f32 = 300.0;
/// The window lights Linux draws in the title bar: the only colored shapes outside a control.
const WINDOW_LIGHTS: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 64.0,
    h: 52.0,
};

/// The controls and words inside which color is allowed, each with the control that owns it.
fn color_owners(nodes: &[Node]) -> Vec<(String, Rect)> {
    let mut owners = vec![("window lights".to_owned(), WINDOW_LIGHTS)];
    for node in nodes.iter().filter(|node| node.visible) {
        // A list row that takes a press is not a push button: it has no color of its own.
        let allowed = (node.is("Button") && node.rect.w < WIDEST_BUTTON)
            || node.is("Link")
            || node.is("Slider")
            // The Accuracy meter of a model fills its dots in the accent.
            || node.is("Meter")
            || node.is("Status")
            || (node.is("Switch") && node.checked == Some(true))
            // A picked radio fills its dot in the accent, like a switch that is on.
            || (node.is("RadioButton") && node.checked == Some(true))
            || node.focused
            // The drop area is in the accent while files are dragged over the window.
            || node.id.starts_with("drop.")
            // The sentence that is read aloud has a soft accent behind it.
            || node.id.starts_with("read.paragraph.")
            // How far an earlier text was heard is filled in the accent, like the time line.
            || node.id.starts_with("read.recent.heard.")
            // The Home words-per-day map shades each day in the accent.
            || node.id == "home.map"
            // A running Transcribe file draws its progress ring in the accent.
            || node.id.starts_with("import.progress.")
            // The bar on the small screen of Settings, a step of the path that needs a fix, and
            // the words the example changed.
            || node.id.starts_with("settings.flowbar.position")
            || node.id.starts_with("settings.path.")
            || node.id.starts_with("settings.cleanup.example.")
            // The menu of AI models fills its chosen option in a soft accent (owner pick).
            || node.id.starts_with("settings.cleanup.aiModel.option.")
            // The best speech model for the answers has a soft accent under its row (owner pick).
            || node.id == "models.best"
            || node.id.contains("status")
            || node.id.contains(".state.");
        if allowed {
            owners.push((node.id.clone(), node.rect.inflated(BLEED)));
        }
    }
    owners
}

/// Lists each owner that holds colored pixels, and returns the colored pixels no owner holds.
pub fn colored_regions(image: &RgbaImage, nodes: &[Node]) -> (String, Vec<String>) {
    let scale = super::SCALE as f32;
    let owners = color_owners(nodes);
    let mut held = vec![0usize; owners.len()];
    let mut stray: Vec<(u32, u32)> = Vec::new();
    for (x, y, pixel) in image.enumerate_pixels() {
        let [r, g, b, _] = pixel.0;
        if r.max(g).max(b) - r.min(g).min(b) <= HUE {
            continue;
        }
        let (lx, ly) = (x as f32 / scale, y as f32 / scale);
        match owners.iter().position(|(_, rect)| rect.has(lx, ly)) {
            Some(index) => held[index] += 1,
            None => stray.push((x, y)),
        }
    }
    let mut report = String::new();
    for ((owner, rect), count) in owners.iter().zip(held) {
        if count > 0 {
            writeln!(
                report,
                "color {count:>5} px in {owner} at ({:.0}, {:.0}) {:.0}x{:.0}",
                rect.x, rect.y, rect.w, rect.h
            )
            .unwrap();
        }
    }
    let mut problems = Vec::new();
    if let Some(&(x0, y0)) = stray.first() {
        let (mut left, mut top, mut right, mut bottom) = (x0, y0, x0, y0);
        for &(x, y) in &stray {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        problems.push(format!(
            "{} colored pixels outside every allowed control, within ({:.0}, {:.0})-({:.0}, {:.0}), first at ({x0}, {y0}) physical",
            stray.len(),
            left as f32 / scale,
            top as f32 / scale,
            right as f32 / scale,
            bottom as f32 / scale,
        ));
    }
    (report, problems)
}

#[derive(Debug, Clone, Copy)]
struct Line {
    horizontal: bool,
    /// The row (horizontal) or column (vertical) of the line, in logical pixels.
    at: f32,
    from: f32,
    to: f32,
}

fn differs(a: [u8; 4], b: [u8; 4]) -> bool {
    (0..3).any(|channel| (i32::from(a[channel]) - i32::from(b[channel])).abs() > EDGE)
}

/// The lines of the capture: runs of at least 40 logical pixels, one or two physical pixels
/// thick, that differ from the pixels on both sides.
fn lines_of(image: &RgbaImage) -> Vec<Line> {
    let scale = super::SCALE as f32;
    let min_run = (MIN_LINE * scale) as u32;
    let (width, height) = image.dimensions();
    let pixel = |x: u32, y: u32| image.get_pixel(x, y).0;
    let mut found = Vec::new();
    for horizontal in [true, false] {
        let (across, along) = if horizontal {
            (height, width)
        } else {
            (width, height)
        };
        let at = |lane: u32, step: u32| {
            if horizontal {
                pixel(step, lane)
            } else {
                pixel(lane, step)
            }
        };
        for thickness in 1..=2u32 {
            for lane in 1..across.saturating_sub(thickness + 1) {
                let mut run_start = None;
                for step in 0..=along {
                    let on = step < along && {
                        let here = at(lane, step);
                        (1..thickness).all(|extra| !differs(here, at(lane + extra, step)))
                            && differs(here, at(lane - 1, step))
                            && differs(here, at(lane + thickness, step))
                    };
                    match (on, run_start) {
                        (true, None) => run_start = Some(step),
                        (false, Some(start)) => {
                            if step - start >= min_run {
                                found.push(Line {
                                    horizontal,
                                    at: lane as f32 / scale,
                                    from: start as f32 / scale,
                                    to: step as f32 / scale,
                                });
                            }
                            run_start = None;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    found
}

/// The surface of each open pop-up menu: its list, the search field above it, and the 4 px of
/// padding with the hairline around both.
fn menu_surfaces(nodes: &[Node]) -> Vec<Rect> {
    const PADDING: f32 = 5.0;
    nodes
        .iter()
        .filter(|node| node.visible && node.is("ListBox") && node.id.ends_with(".list"))
        .map(|list| {
            let search = format!("{}.search", list.id);
            let top = nodes
                .iter()
                .find(|node| node.visible && node.id == search)
                .map_or(list.rect.y, |field| field.rect.y);
            Rect {
                x: list.rect.x - PADDING,
                y: top - PADDING,
                w: list.rect.w + 2.0 * PADDING,
                h: list.rect.bottom() + PADDING - (top - PADDING),
            }
        })
        .collect()
}

/// Why a line may be there, or `None` when it may not.
fn reason(line: Line, nodes: &[Node]) -> Option<&'static str> {
    const TOLERANCE: f32 = 1.5;
    let visible = || nodes.iter().filter(|node| node.visible);
    // An open menu floats over the page: it has a hairline edge, and it hides the end of the
    // lines of the group under it.
    for menu in menu_surfaces(nodes) {
        let (low, high, start, end) = if line.horizontal {
            (menu.y, menu.bottom(), menu.x, menu.right())
        } else {
            (menu.x, menu.right(), menu.y, menu.bottom())
        };
        let (near_low, near_high) = (
            (line.at - low).abs() <= TOLERANCE + 1.0,
            (line.at - high).abs() <= TOLERANCE + 1.0,
        );
        if (near_low || near_high) && line.from >= start - TOLERANCE && line.to <= end + TOLERANCE {
            return Some("the edge of a menu");
        }
        // Near the menu's top or bottom, its rounded corner cuts the line a few px further in.
        const CORNER: f32 = 8.0;
        let reach = if line.at - low < CORNER || high - line.at < CORNER {
            CORNER
        } else {
            TOLERANCE
        };
        if line.horizontal
            && line.at > low
            && line.at < high
            && ((line.to >= start - TOLERANCE && line.to <= start + reach)
                || (line.from <= end + TOLERANCE && line.from >= end - reach))
        {
            return Some("a group line that an open menu cuts");
        }
        // The menu covers the page, so a line wholly inside it is its own separator.
        if line.horizontal
            && line.at > low
            && line.at < high
            && line.from > start + TOLERANCE
            && line.to < end - TOLERANCE
        {
            return Some("a separator between options of a menu");
        }
    }
    if visible()
        .filter(|node| node.is("Slider"))
        .any(|node| node.rect.inflated(BLEED).has(line.from + 1.0, line.at))
    {
        return Some("the track of a slider");
    }
    if visible()
        .filter(|node| node.id == "settings.path")
        .any(|node| node.rect.has(line.from + 1.0, line.at))
    {
        return Some("the line between two steps of the path");
    }
    if visible()
        .filter(|node| node.focused)
        .any(|node| node.rect.inflated(BLEED).has(line.from + 1.0, line.at))
    {
        return Some("the edge of a focus fill");
    }
    // The app icon draws its own tile edge and rim.
    let (x, y) = if line.horizontal {
        (line.from + 1.0, line.at)
    } else {
        (line.at, line.from + 1.0)
    };
    if visible()
        .filter(|node| node.is("Image"))
        .any(|node| node.rect.inflated(BLEED).has(x, y))
    {
        return Some("the edge of an image");
    }
    // The etched Default and New label of a model row has a top shadow and a bottom light.
    let etched = |id: &str| {
        ["models.", "onboarding.model."].iter().any(|place| {
            id.strip_prefix(place)
                .is_some_and(|rest| rest.starts_with("default.") || rest.starts_with("new."))
        })
    };
    if visible()
        .filter(|node| etched(&node.id))
        .any(|node| node.rect.inflated(BLEED).has(x, y))
    {
        return Some("the etched edge of a model label");
    }
    // A sheet has a hairline edge. The page around it is dimmed under the scrim, and its own
    // scene scans it undimmed.
    for sheet in visible().filter(|node| node.is("Dialog")) {
        let rect = sheet.rect;
        let (low, high, start, end) = if line.horizontal {
            (rect.y, rect.bottom(), rect.x, rect.right())
        } else {
            (rect.x, rect.right(), rect.y, rect.bottom())
        };
        if (line.at - low).abs() <= TOLERANCE || (line.at - high).abs() <= TOLERANCE {
            return Some("the edge of a sheet");
        }
        // Past a round corner of the sheet, a hairline of the page shows under the scrim.
        let corner = hushpen_app::theme::radius::WINDOW;
        let in_corner_band = line.at < low + corner || line.at > high - corner;
        if in_corner_band && (line.from >= end - corner || line.to <= start + corner) {
            return Some("the page past a round corner of a sheet");
        }
        if line.at < low
            || line.at > high
            || line.to <= start + TOLERANCE
            || line.from >= end - TOLERANCE
        {
            return Some("the page under the scrim of a sheet");
        }
    }
    let player = visible().find(|node| node.id == "read.player");
    if let Some(rect) = player.map(|node| node.rect)
        && line.horizontal
        && (line.at - rect.y).abs() <= 1.0 + TOLERANCE
        && line.from >= rect.x - TOLERANCE
        && line.to <= rect.right() + TOLERANCE
    {
        return Some("the line over the player, from edge to edge of its card");
    }
    for group in visible().filter(|node| node.is("Group")) {
        let rect = group.rect;
        if line.horizontal {
            if line.from < rect.x - TOLERANCE || line.to > rect.right() + TOLERANCE {
                continue;
            }
            if (line.at - rect.y).abs() <= TOLERANCE || (line.at - rect.bottom()).abs() <= TOLERANCE
            {
                return Some("group outline");
            }
            // A line between rows starts and ends where the text of the rows does. A group in a
            // sheet sits over a group of the page, so a line that fits neither tries the next
            // group.
            let inset = size::ROW_PADDING;
            if line.at > rect.y
                && line.at < rect.bottom()
                && (line.from - rect.x - inset).abs() <= TOLERANCE
                && (rect.right() - inset - line.to).abs() <= TOLERANCE
            {
                return Some("hairline between rows, as wide as their text");
            }
        } else {
            if line.from < rect.y - TOLERANCE || line.to > rect.bottom() + TOLERANCE {
                continue;
            }
            if (line.at - rect.x).abs() <= TOLERANCE || (line.at - rect.right()).abs() <= TOLERANCE
            {
                return Some("group outline");
            }
        }
    }
    // A scroll area fades its content over its top and bottom 20 px while more sits past that
    // edge (`ui::edge_fade`). A control that crosses the band shows its edge where the fade lets
    // it through, a few px inside its own bounds.
    if line.horizontal {
        let depth = hushpen_app::ui::FADE_DEPTH;
        for area in visible().filter(|node| node.id.ends_with(".scroll")) {
            let (top, bottom) = (area.rect.y, area.rect.bottom());
            let in_band = line.at <= top + depth || line.at >= bottom - depth;
            let faded_edge = visible().any(|node| {
                let r = node.rect;
                let crosses =
                    (r.y < top + depth && r.bottom() > top + depth && r.y >= top - TOLERANCE)
                        || (r.y < bottom - depth && r.bottom() > bottom - depth);
                crosses
                    && line.from >= r.x - TOLERANCE
                    && line.to <= r.right() + TOLERANCE
                    && line.at >= r.y
                    && line.at <= r.bottom()
            });
            if in_band && line.at >= top && line.at <= bottom && faded_edge {
                return Some("the faded edge of a control under a scroll edge");
            }
        }
    }
    None
}

/// Lists each line and why it is allowed; returns the lines that are not allowed.
pub fn line_report(image: &RgbaImage, nodes: &[Node]) -> (String, Vec<String>) {
    let mut report = String::new();
    let mut problems = Vec::new();
    for line in lines_of(image) {
        let kind = if line.horizontal {
            "horizontal"
        } else {
            "vertical"
        };
        let place = format!(
            "{kind} line at {:.1}, {:.0} to {:.0}",
            line.at, line.from, line.to
        );
        match reason(line, nodes) {
            Some(why) => writeln!(report, "line {place}: {why}").unwrap(),
            None => {
                writeln!(report, "line {place}: NOT ALLOWED").unwrap();
                problems.push(format!("{place} is not a group outline or a row hairline"));
            }
        }
    }
    (report, problems)
}

/// The height of one line of text in a type.
const fn line_of(text: TextToken) -> f32 {
    text.size * 1.3
}

/// A row holds a title and at most one line of help. The highest are the ones of Settings.
const ROW_MIN: f32 = 36.0;
const ROW_MAX: f32 =
    2.0 * size::SETTING_ROW_PADDING + line_of(BODY) + size::SETTING_HELP_GAP + HELP_MAX;
const HELP_MAX: f32 = HELP.size * HELP.line_height + 1.0;
/// A box lower than this hides the bottoms of "g" and "y" in 13 px type.
const TITLE_MIN: f32 = line_of(BODY) - 0.4;
const TITLE_MAX: f32 = line_of(BODY) + 1.0;
/// The title of a page or a sheet has the larger type.
const PAGE_TITLE_MAX: f32 = line_of(TOOLBAR_TITLE) + 1.0;
/// Rows that hold more by design: the text areas of Read aloud, of the words of a new voice and of
/// the cleanup prompt, the lines to read for Find best settings, the pairing code and number, and
/// the note on what an online service gets.
const TALL_ROWS: [&str; 8] = [
    "read.text",
    "voices.words",
    "home.transcript",
    "settings.cleanup.prompt.text",
    "enhance.reading",
    "devices.add.code.row",
    "devices.add.number.row",
    "devices.online.note.text",
];
/// The lines that may take more than one line. Two are privacy texts that stay word for word:
/// what Record calls keeps, and where the access token goes. One is no help: the name and the
/// size of a model on a device, or what the device says when it cannot load it.
const LONG_HELP: [&str; 3] = [
    "settings.meetings.mode.row.detail",
    "models.access.token.row.detail",
    "devices.memory.speech.detail",
];

/// The list inside a card that scrolls by itself, the day over its rows, and the line of help at
/// the end of a card: not rows.
fn not_a_row(id: &str) -> bool {
    id == "history.rows"
        || id == "models.packs.list.scroll"
        || id.starts_with("history.day.")
        || id.ends_with(".help")
}

/// The rows of every group, as `(group, row, height)`, from the elements that span a group.
pub fn rows_of(nodes: &[Node]) -> Vec<(String, String, f32)> {
    let mut rows = Vec::new();
    for group in nodes.iter().filter(|node| node.visible && node.is("Group")) {
        let rect = group.rect;
        let view = group.id.split('.').next();
        let mut spanning: Vec<&Node> = nodes
            .iter()
            .filter(|node| {
                // The toolbar floats over a group that scrolls under it; it is not one of its rows.
                node.visible
                    && !node.is("Group")
                    && !node.id.starts_with("toolbar.")
                    // A sheet can overlap a page from the same view.
                    && node.id.split('.').next() == view
                    && node.path.starts_with(&group.path)
                    && node.rect.x <= rect.x + 1.5
                    && node.rect.w >= rect.w - 3.0
                    && node.rect.y >= rect.y - 0.5
                    && node.rect.bottom() <= rect.bottom() + 0.5
            })
            .collect();
        spanning.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
        for node in spanning {
            rows.push((group.id.clone(), node.id.clone(), node.rect.h));
        }
    }
    rows
}

/// The shortcut buttons (`.text`) and pop-up buttons (`.current`) whose one line of text is as
/// high as its type, so the box cuts off the bottoms of its letters. Titles are in [`row_report`].
pub fn cut_buttons(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .filter(|node| {
            node.visible
                && (node.id.ends_with(".current")
                    || (node.id.starts_with("settings.shortcut.") && node.id.ends_with(".text")))
                && node.rect.h < TITLE_MIN
        })
        .map(|node| {
            format!(
                "{} is {:.1} px high: it cuts off letters such as g. Use `truncate_tight`",
                node.id, node.rect.h
            )
        })
        .collect()
}

/// How many lines of help a page of Settings has, also below the window, and the ones that take
/// more than one line and the rows that are too low.
pub fn help_report(nodes: &[Node]) -> (usize, Vec<String>) {
    let mut problems = Vec::new();
    let of_settings = nodes.iter().filter(|node| node.rect.h > 0.0);
    let mut helps = 0;
    for node in of_settings {
        let help = node.id.ends_with(".detail") || node.id.ends_with(".help");
        helps += usize::from(help);
        if help && node.rect.h > HELP_MAX && !LONG_HELP.contains(&node.id.as_str()) {
            problems.push(format!(
                "{} is {:.1} px high: help is one line",
                node.id, node.rect.h
            ));
        }
        // The switch of Agents stands in the list of places, whose rows are lower.
        let in_list = node.id == "settings.agents.enabled.row";
        let row = node.id.starts_with("settings.") && node.id.ends_with(".row") && !in_list;
        if row && node.rect.h < size::SETTING_ROW_HEIGHT - 0.1 {
            problems.push(format!("{} is {:.1} px high", node.id, node.rect.h));
        }
    }
    let high = |id: &str| {
        nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.rect.h)
    };
    if let (Some(agents), Some(next)) =
        (high("settings.list.agents"), high("settings.list.devices"))
        && (agents - next).abs() > 0.1
    {
        problems.push(format!(
            "the row of Agents is {agents:.1} px high, the row under it {next:.1}"
        ));
    }
    (helps, problems)
}

/// A table of the rows of every group, and the rows and lines of text that break the sizes.
pub fn row_report(nodes: &[Node]) -> (String, Vec<String>) {
    let mut report = String::new();
    let mut problems = Vec::new();
    let rows = rows_of(nodes);
    if rows.is_empty() {
        problems.push("no group has a row".to_owned());
    }
    for node in nodes
        .iter()
        .filter(|node| node.id.starts_with("content.") || node.id == "history.row.0")
    {
        writeln!(
            report,
            "node {} at ({:.1}, {:.1}) {:.1}x{:.1}",
            node.id, node.rect.x, node.rect.y, node.rect.w, node.rect.h
        )
        .unwrap();
    }
    for (group, row, height) in rows {
        writeln!(report, "row {height:>6.1} px {row} in {group}").unwrap();
        if TALL_ROWS.contains(&row.as_str()) || not_a_row(&row) {
            continue;
        }
        if height < ROW_MIN - 0.1 || height > ROW_MAX {
            problems.push(format!(
                "{row} in {group} is {height:.1} px high, outside {ROW_MIN} to {ROW_MAX:.1}"
            ));
        }
    }
    for node in nodes
        .iter()
        .filter(|node| node.visible && !node.is("Group"))
    {
        let page_title = node.id == "view.title"
            || node.id.ends_with(".sheet.title")
            || (node.is("Heading") && node.id.ends_with(".title"));
        let limit = if page_title {
            PAGE_TITLE_MAX
        } else if node.id.ends_with(".title") {
            TITLE_MAX
        } else if LONG_HELP.contains(&node.id.as_str()) {
            2.0 * HELP_MAX
        } else if node.id.ends_with(".detail") || node.id.ends_with(".help") {
            HELP_MAX
        } else {
            continue;
        };
        if node.id.ends_with(".title") && node.rect.h < TITLE_MIN {
            problems.push(format!(
                "{} is {:.1} px high: it cuts off letters such as g. Use `truncate_tight`",
                node.id, node.rect.h
            ));
        }
        if node.rect.h > limit {
            problems.push(format!(
                "{} is {:.1} px high: more lines than it may have",
                node.id, node.rect.h
            ));
        }
    }
    (report, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_group_does_not_own_the_page_rows_behind_it() {
        let node = |id: &str, path: &[&str], role: Option<&str>, height| Node {
            id: id.into(),
            path: path.iter().map(|part| (*part).into()).collect(),
            role: role.map(str::to_owned),
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w: 400.0,
                h: height,
            },
            focused: false,
            checked: None,
            visible: true,
        };
        let group = node(
            "models.sheet.facts",
            &["models.sheet", "models.sheet.facts"],
            Some("Group"),
            80.0,
        );
        let row = node(
            "models.sheet.row.language",
            &[
                "models.sheet",
                "models.sheet.facts",
                "models.sheet.row.language",
            ],
            None,
            36.0,
        );
        let behind = node(
            "models.heading.cleanup",
            &["models.list", "models.heading.cleanup"],
            None,
            17.0,
        );
        assert_eq!(
            rows_of(&[group, row, behind]),
            [(
                "models.sheet.facts".into(),
                "models.sheet.row.language".into(),
                36.0
            )]
        );
    }

    /// A title box as high as its type cut the bottoms of "g" and "y"; two lines are too many.
    #[test]
    fn a_title_box_that_cuts_letters_is_found() {
        let problems = |height| {
            let title = Node {
                id: "models.sheet.title".into(),
                path: vec!["models.sheet.title".into()],
                role: None,
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 400.0,
                    h: height,
                },
                focused: false,
                checked: None,
                visible: true,
            };
            let (_, problems) = row_report(&[title]);
            problems
                .iter()
                .filter(|problem| problem.starts_with("models.sheet.title"))
                .count()
        };
        assert_eq!(problems(13.0), 1, "as high as the type");
        assert_eq!(problems(17.0), 0, "one whole line");
        assert_eq!(problems(33.8), 1, "two lines");
    }

    #[test]
    fn a_button_box_that_cuts_letters_is_found() {
        let found = |id: &str, height| {
            let node = Node {
                id: id.into(),
                path: vec![id.into()],
                role: None,
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    h: height,
                },
                focused: false,
                checked: None,
                visible: true,
            };
            cut_buttons(&[node]).len()
        };
        for id in [
            "settings.shortcut.hold.text",
            "settings.general.profile.current",
        ] {
            assert_eq!(found(id, 13.0), 1, "{id}: as high as the type");
            assert_eq!(found(id, 17.0), 0, "{id}: one whole line");
        }
        assert_eq!(found("tooltip.text", 13.0), 0, "not a button");
    }

    /// The Files queue scrolled down: Choose Files at y 67 crosses the 20 px fade under the
    /// toolbar (52 to 72), so its top shows at y 70. The same line lower down is a stray line.
    #[test]
    fn a_control_edge_inside_the_scroll_fade_is_allowed_and_a_stray_line_is_not() {
        let node = |id: &str, x, y, w, h| Node {
            id: id.into(),
            path: vec![id.into()],
            role: None,
            rect: Rect { x, y, w, h },
            focused: false,
            checked: None,
            visible: true,
        };
        let nodes = [
            node("content.scroll", 232.0, 52.0, 708.0, 548.0),
            node("import.choose", 525.0, 67.0, 122.0, 28.0),
        ];
        let line = |at| Line {
            horizontal: true,
            at,
            from: 530.0,
            to: 642.0,
        };
        assert_eq!(
            reason(line(70.5), &nodes),
            Some("the faded edge of a control under a scroll edge")
        );
        assert_eq!(
            reason(line(85.0), &nodes),
            None,
            "a line mid-button, past the fade"
        );
    }
}
