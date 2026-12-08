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
    /// Де востаннє стояв міні-плеєр (фізичні пікселі).
    pub mini: Option<Rect>,
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub name: String,
    pub area: Rect,
    pub scale: f64,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    pub default: (f64, f64),
    pub min: (f64, f64),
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

fn centered(saved: Option<Rect>, screen: &Screen, sizes: Sizes) -> Rect {
    let (w, h) = match saved {
        Some(rect) => (rect.w, rect.h),
        None => physical(sizes.default, screen.scale),
    };
    let rect = Rect { x: 0, y: 0, w, h };
    let rect = fit(rect, screen, sizes);
    Rect {
        x: screen.area.x + (screen.area.w - rect.w) as i32 / 2,
        y: screen.area.y + (screen.area.h - rect.h) as i32 / 2,
        ..rect
    }
}

fn fit(rect: Rect, screen: &Screen, sizes: Sizes) -> Rect {
    let area = screen.area;
    let (min_w, min_h) = physical(sizes.min, screen.scale);
    let w = rect.w.max(min_w).min(area.w);
    let h = rect.h.max(min_h).min(area.h);
    let x = (rect.x as i64).clamp(area.x as i64, area.x as i64 + (area.w - w) as i64) as i32;
    let y = (rect.y as i64).clamp(area.y as i64, area.y as i64 + (area.h - h) as i64) as i32;
    Rect { x, y, w, h }
}

pub fn physical((w, h): (f64, f64), scale: f64) -> (u32, u32) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    ((w * scale).round() as u32, (h * scale).round() as u32)
}

/// Монітор, на якому центр `rect`; якщо такого нема – основний.
pub fn screen_at(rect: Rect, screens: &[Screen]) -> Option<&Screen> {
    screens
        .iter()
        .find(|s| s.area.contains(rect.center()))
        .or_else(|| screens.iter().find(|s| s.primary))
        .or_else(|| screens.first())
}

/// Посуває `rect` у робочу область `screen` (і зменшує, якщо не влазить).
pub fn keep_inside(rect: Rect, screen: &Screen) -> Rect {
    fit(rect, screen, Sizes { default: (0.0, 0.0), min: (0.0, 0.0) })
}

/// Де відкрити міні-плеєр. `wanted`: `"same"` – монітор головного вікна `main`,
/// `""` – де міні-плеєр стояв востаннє, інакше ім'я монітора. `size` і `margin` – логічні
/// пікселі: розмір рахується в масштабі цільового монітора, тож вікно не обрізається.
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

    const SIZES: Sizes = Sizes { default: (1240.0, 800.0), min: (400.0, 560.0) };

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
    fn partly_offscreen_is_pulled_back_and_clipped() {
        let saved = Rect { x: 1200, y: -50, w: 1240, h: 1200 };
        assert_eq!(choose(Some(saved), &screens(), "", SIZES), Some(Rect { x: 680, y: 0, w: 1240, h: 1040 }));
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
        // Збережено при 100 %, а монітор тепер 150 %: вікно росте й не вилазить за низ і правий край.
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
