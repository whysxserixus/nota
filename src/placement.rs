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

fn physical((w, h): (f64, f64), scale: f64) -> (u32, u32) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    ((w * scale).round() as u32, (h * scale).round() as u32)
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
        eprintln!("[nota] не вдалося зберегти window.json: {err}");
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
}
