use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    fn center(&self) -> (i64, i64) {
        (self.x as i64 + self.w as i64 / 2, self.y as i64 + self.h as i64 / 2)
    }

    fn contains(&self, (x, y): (i64, i64)) -> bool {
        x >= self.x as i64 && y >= self.y as i64 && x < self.x as i64 + self.w as i64 && y < self.y as i64 + self.h as i64
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub rect: Option<Rect>,
    pub maximized: bool,
    /// Where the mini player was last (physical pixels).
    pub mini: Option<Rect>,
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub name: String,
    pub area: Rect,
    pub scale: f64,
    pub primary: bool,
}

/// Sizes of the main window, logical pixels. `default` and `min` are the inner area (without the frame),
/// `frame` is the frame and title bar around it. The `Rect` of the main window is the outer position and
/// inner size (that is how `outer_position`/`inner_size` read them and `set_position`/`set_size` set
/// them).
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    pub default: (f64, f64),
    pub min: (f64, f64),
    pub frame: (f64, f64),
}

pub fn choose(saved: Option<Rect>, screens: &[Screen], wanted: &str, sizes: Sizes) -> Option<Rect> {
    let home = |rect: &Rect| screens.iter().find(|s| s.area.contains(rect.center()));
    let fallback = || screens.iter().find(|s| s.primary).or_else(|| screens.first());

    let wanted_screen = (!wanted.is_empty()).then(|| screens.iter().find(|s| s.name == wanted)).flatten();
    let screen = match (wanted_screen, saved.as_ref()) {
        (Some(screen), Some(rect)) if home(rect).is_some_and(|s| s.name == screen.name) => return Some(fit(*rect, screen, sizes)),
        (Some(screen), _) => screen,
        (None, Some(rect)) => match home(rect) {
            Some(screen) => return Some(fit(*rect, screen, sizes)),
            None => fallback()?,
        },
        (None, None) => fallback()?,
    };
    Some(centered(saved, screen, sizes))
}

/// A window centred in the work area of `screen`. A saved size that does not fit the area together
/// with the frame (usually the recorded geometry of a maximised window) is not used – then the default
/// one is.
fn centered(saved: Option<Rect>, screen: &Screen, sizes: Sizes) -> Rect {
    let (w, h) = match saved.filter(|rect| fits(rect, screen, sizes)) {
        Some(rect) => (rect.w, rect.h),
        None => physical(sizes.default, screen.scale),
    };
    let (w, h) = clip((w, h), screen, sizes);
    let (frame_w, frame_h) = physical(sizes.frame, screen.scale);
    let area = screen.area;
    Rect {
        x: area.x + (area.w.saturating_sub(w + frame_w) / 2) as i32,
        y: area.y + (area.h.saturating_sub(h + frame_h) / 2) as i32,
        w,
        h,
    }
}

/// A window that fits the work area together with its frame is only moved inside; a larger one
/// is centred at the default size.
fn fit(rect: Rect, screen: &Screen, sizes: Sizes) -> Rect {
    if !fits(&rect, screen, sizes) {
        return centered(None, screen, sizes);
    }
    pull_inside(rect, screen, sizes)
}

fn fits(rect: &Rect, screen: &Screen, sizes: Sizes) -> bool {
    let (frame_w, frame_h) = physical(sizes.frame, screen.scale);
    rect.w + frame_w <= screen.area.w && rect.h + frame_h <= screen.area.h
}

/// Cuts the size to the work area and moves the window inside.
fn pull_inside(rect: Rect, screen: &Screen, sizes: Sizes) -> Rect {
    let area = screen.area;
    let (frame_w, frame_h) = physical(sizes.frame, screen.scale);
    let (w, h) = clip((rect.w, rect.h), screen, sizes);
    let x = (rect.x as i64).clamp(area.x as i64, area.x as i64 + area.w.saturating_sub(w + frame_w) as i64) as i32;
    let y = (rect.y as i64).clamp(area.y as i64, area.y as i64 + area.h.saturating_sub(h + frame_h) as i64) as i32;
    Rect { x, y, w, h }
}

/// Inner size: no smaller than `min`, but together with the frame no larger than the work
/// area.
fn clip((w, h): (u32, u32), screen: &Screen, sizes: Sizes) -> (u32, u32) {
    let area = screen.area;
    let (min_w, min_h) = physical(sizes.min, screen.scale);
    let (frame_w, frame_h) = physical(sizes.frame, screen.scale);
    (w.max(min_w).min(area.w.saturating_sub(frame_w)), h.max(min_h).min(area.h.saturating_sub(frame_h)))
}

pub fn physical((w, h): (f64, f64), scale: f64) -> (u32, u32) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    ((w * scale).round() as u32, (h * scale).round() as u32)
}

/// The monitor holding the centre of `rect`; if there is none, the primary one.
pub fn screen_at(rect: Rect, screens: &[Screen]) -> Option<&Screen> {
    screens
        .iter()
        .find(|s| s.area.contains(rect.center()))
        .or_else(|| screens.iter().find(|s| s.primary))
        .or_else(|| screens.first())
}

/// Moves `rect` into the work area of `screen` (and shrinks it if it does not fit).
pub fn keep_inside(rect: Rect, screen: &Screen) -> Rect {
    pull_inside(rect, screen, Sizes { default: (0.0, 0.0), min: (0.0, 0.0), frame: (0.0, 0.0) })
}

/// Where to open the mini player. `wanted`: `"same"` – the monitor of the main window
/// `main`, `""` – where the mini player was last, otherwise the monitor name. `size` and
/// `margin` are logical pixels: the size is computed in the scale of the target monitor, so
/// the window is not cut off.
pub fn choose_mini(saved: Option<Rect>, main: Option<Rect>, screens: &[Screen], wanted: &str, size: (f64, f64), margin: f64) -> Option<Rect> {
    let home = |rect: Rect| screens.iter().find(|s| s.area.contains(rect.center()));
    let beside_main = || match main {
        Some(rect) => screen_at(rect, screens),
        None => screens.iter().find(|s| s.primary).or_else(|| screens.first()),
    };
    let screen = match wanted {
        "same" => beside_main()?,
        "" => saved.and_then(home).or_else(beside_main)?,
        name => screens.iter().find(|s| s.name == name).or_else(beside_main)?,
    };
    let (w, h) = physical(size, screen.scale);
    let rect = match saved.filter(|rect| home(*rect).is_some_and(|s| s.name == screen.name)) {
        Some(rect) => Rect { w, h, ..rect },
        None => {
            let gap = (margin * screen.scale).round() as i64;
            let area = screen.area;
            Rect {
                x: (area.x as i64 + area.w as i64 - w as i64 - gap) as i32,
                y: (area.y as i64 + area.h as i64 - h as i64 - gap) as i32,
                w,
                h,
            }
        }
    };
    Some(keep_inside(rect, screen))
}

pub fn load(path: &Path) -> Saved {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, saved: &Saved) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let Ok(raw) = serde_json::to_string(saved) else { return };
    let tmp = path.with_extension("json.tmp");
    if let Err(err) = fs::write(&tmp, raw).and_then(|_| fs::rename(&tmp, path)) {
        log::warn!("не вдалося зберегти window.json: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: Sizes = Sizes { default: (1240.0, 800.0), min: (400.0, 560.0), frame: (0.0, 0.0) };
    /// Windows 10/11 frame at 100 %: 8 px on the sides and bottom, title bar 31 px.
    const FRAMED: Sizes = Sizes { frame: (16.0, 39.0), ..SIZES };

    fn screens() -> Vec<Screen> {
        vec![
            Screen { name: "\\\\.\\DISPLAY1".into(), area: Rect { x: 0, y: 0, w: 1920, h: 1040 }, scale: 1.0, primary: true },
            Screen { name: "\\\\.\\DISPLAY2".into(), area: Rect { x: 1920, y: 0, w: 2560, h: 1400 }, scale: 1.5, primary: false },
        ]
    }

    #[test]
    fn reopens_where_closed() {
        let saved = Rect { x: 2100, y: 100, w: 1500, h: 1000 };
        assert_eq!(choose(Some(saved), &screens(), "", SIZES), Some(saved));
    }

    #[test]
    fn missing_monitor_falls_back_to_primary_center() {
        let laptop = vec![screens().remove(0)];
        let saved = Rect { x: 2100, y: 100, w: 1500, h: 1000 };
        assert_eq!(choose(Some(saved), &laptop, "", SIZES), Some(Rect { x: 210, y: 20, w: 1500, h: 1000 }));
        assert_eq!(choose(Some(saved), &laptop, "\\\\.\\DISPLAY2", SIZES), Some(Rect { x: 210, y: 20, w: 1500, h: 1000 }));
    }

    #[test]
    fn partly_offscreen_is_pulled_back() {
        let saved = Rect { x: 1200, y: -50, w: 1240, h: 800 };
        assert_eq!(choose(Some(saved), &screens(), "", SIZES), Some(Rect { x: 680, y: 0, w: 1240, h: 800 }));
    }

    #[test]
    fn larger_than_monitor_opens_at_default_size_centered() {
        let saved = Rect { x: 1200, y: -50, w: 1240, h: 1200 };
        assert_eq!(choose(Some(saved), &screens(), "", SIZES), Some(Rect { x: 340, y: 120, w: 1240, h: 800 }));
    }

    #[test]
    fn frame_counts_toward_the_work_area() {
        // Geometry of a maximised window recorded as a normal one: open the default size in the
        // centre.
        let maximized = Rect { x: -8, y: -8, w: 1920, h: 1009 };
        assert_eq!(choose(Some(maximized), &screens(), "", FRAMED), Some(Rect { x: 332, y: 100, w: 1240, h: 800 }));
        // A 1366×768 laptop with a taskbar: the default size is lower, centred.
        let laptop = vec![Screen { name: "a".into(), area: Rect { x: 0, y: 0, w: 1366, h: 728 }, scale: 1.0, primary: true }];
        assert_eq!(choose(None, &laptop, "", FRAMED), Some(Rect { x: 55, y: 0, w: 1240, h: 689 }));
        // 150 %: both the size and the frame are in pixels of this monitor.
        assert_eq!(choose(None, &screens(), "\\\\.\\DISPLAY2", FRAMED), Some(Rect { x: 2258, y: 70, w: 1860, h: 1200 }));
    }

    #[test]
    fn chosen_monitor_centers_window_closed_elsewhere() {
        let saved = Rect { x: 100, y: 100, w: 1240, h: 800 };
        assert_eq!(
            choose(Some(saved), &screens(), "\\\\.\\DISPLAY2", SIZES),
            Some(Rect { x: 1920 + (2560 - 1240) / 2, y: (1400 - 840) / 2, w: 1240, h: 840 })
        );
    }

    #[test]
    fn small_monitor_shrinks_window_but_not_below_minimum() {
        let tiny = vec![Screen { name: "a".into(), area: Rect { x: 0, y: 0, w: 1280, h: 680 }, scale: 1.0, primary: true }];
        assert_eq!(choose(None, &tiny, "", SIZES), Some(Rect { x: 20, y: 0, w: 1240, h: 680 }));
        let saved = Rect { x: 0, y: 0, w: 200, h: 200 };
        assert_eq!(choose(Some(saved), &tiny, "", SIZES), Some(Rect { x: 0, y: 0, w: 400, h: 560 }));
    }

    #[test]
    fn first_run_uses_default_size_scaled_to_monitor() {
        let rect = choose(None, &screens(), "\\\\.\\DISPLAY2", SIZES).unwrap();
        assert_eq!((rect.w, rect.h), (1860, 1200));
    }

    const MINI: (f64, f64) = (440.0, 148.0);
    const ON_1: Rect = Rect { x: 100, y: 100, w: 1240, h: 800 };
    const ON_2: Rect = Rect { x: 2100, y: 100, w: 1500, h: 1000 };

    #[test]
    fn mini_follows_main_window_and_scales_to_its_monitor() {
        let s = screens();
        assert_eq!(choose_mini(None, Some(ON_1), &s, "same", MINI, 24.0), Some(Rect { x: 1456, y: 868, w: 440, h: 148 }));
        assert_eq!(choose_mini(None, Some(ON_2), &s, "same", MINI, 24.0), Some(Rect { x: 4480 - 660 - 36, y: 1400 - 222 - 36, w: 660, h: 222 }));
        assert_eq!(choose_mini(None, None, &s, "same", MINI, 24.0), Some(Rect { x: 1456, y: 868, w: 440, h: 148 }));
    }

    #[test]
    fn mini_keeps_its_spot_only_on_the_target_monitor() {
        let s = screens();
        let spot = Rect { x: 300, y: 200, w: 440, h: 148 };
        assert_eq!(choose_mini(Some(spot), Some(ON_1), &s, "same", MINI, 24.0), Some(spot));
        assert_eq!(choose_mini(Some(spot), Some(ON_2), &s, "same", MINI, 24.0), Some(Rect { x: 3784, y: 1142, w: 660, h: 222 }));
        assert_eq!(choose_mini(Some(spot), Some(ON_2), &s, "", MINI, 24.0), Some(spot));
    }

    #[test]
    fn mini_on_chosen_or_missing_monitor() {
        let s = screens();
        assert_eq!(choose_mini(None, Some(ON_1), &s, "\\\\.\\DISPLAY2", MINI, 24.0), Some(Rect { x: 3784, y: 1142, w: 660, h: 222 }));
        assert_eq!(choose_mini(None, Some(ON_1), &s, "\\\\.\\DISPLAY9", MINI, 24.0), Some(Rect { x: 1456, y: 868, w: 440, h: 148 }));
        let gone = Rect { x: 5000, y: 100, w: 440, h: 148 };
        assert_eq!(choose_mini(Some(gone), Some(ON_2), &s, "", MINI, 24.0), Some(Rect { x: 3784, y: 1142, w: 660, h: 222 }));
    }

    #[test]
    fn mini_saved_spot_is_clamped_to_work_area_at_new_scale() {
        // Saved at 100 %, and the monitor is now at 150 %: the window grows and does not go
        // past the bottom and right edges.
        let saved = Rect { x: 4200, y: 1300, w: 440, h: 148 };
        assert_eq!(choose_mini(Some(saved), None, &screens(), "", MINI, 24.0), Some(Rect { x: 4480 - 660, y: 1400 - 222, w: 660, h: 222 }));
    }

    #[test]
    fn keep_inside_pulls_window_back_onto_screen() {
        let s = &screens()[0];
        assert_eq!(keep_inside(Rect { x: -50, y: 1000, w: 440, h: 560 }, s), Rect { x: 0, y: 480, w: 440, h: 560 });
        assert_eq!(keep_inside(Rect { x: 10, y: 10, w: 3000, h: 2000 }, s), Rect { x: 0, y: 0, w: 1920, h: 1040 });
    }
}
