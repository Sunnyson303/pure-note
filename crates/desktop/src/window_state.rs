//! 桌面窗口状态 window.json：读写、合并、恢复前校验。

use std::path::Path;

use serde::{Deserialize, Serialize};

pub const DEFAULT_WIDTH: f64 = 1200.0;
pub const DEFAULT_HEIGHT: f64 = 800.0;
pub const MIN_WIDTH: f64 = 480.0;
pub const MIN_HEIGHT: f64 = 400.0;
const MIN_VISIBLE: f64 = 120.0;
pub const FILE_NAME: &str = "window.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub width: f64,
    pub height: f64,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        WindowState {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            x: None,
            y: None,
            maximized: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn load(dir: &Path) -> Option<WindowState> {
    let text = std::fs::read_to_string(dir.join(FILE_NAME)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save(dir: &Path, state: &WindowState) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(state).map_err(std::io::Error::other)?;
    let tmp = dir.join("window.json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, dir.join(FILE_NAME))?;
    Ok(())
}

/// 最大化时当前的大小/位置是"铺满屏幕"的数值，沿用 prev 的普通状态。
pub fn merge(prev: Option<WindowState>, current: WindowState) -> WindowState {
    if !current.maximized {
        return current;
    }
    match prev {
        Some(p) => WindowState {
            width: p.width,
            height: p.height,
            x: p.x,
            y: p.y,
            maximized: true,
        },
        None => WindowState {
            maximized: true,
            ..WindowState::default()
        },
    }
}

fn visible_enough(state: &WindowState, area: &Area) -> bool {
    let (Some(x), Some(y)) = (state.x, state.y) else {
        return false;
    };
    let overlap_w = (x + state.width).min(area.x + area.width) - x.max(area.x);
    let overlap_h = (y + state.height).min(area.y + area.height) - y.max(area.y);
    overlap_w >= MIN_VISIBLE && overlap_h >= MIN_VISIBLE
}

/// 读到的大小/位置一律不可信：限制大小、丢掉不在任何显示器内的位置。
pub fn sanitize(saved: Option<WindowState>, areas: &[Area]) -> WindowState {
    let Some(mut state) = saved else {
        return WindowState::default();
    };
    if !state.width.is_finite()
        || !state.height.is_finite()
        || state.width.abs() >= 1.0e6
        || state.height.abs() >= 1.0e6
    {
        return WindowState::default();
    }
    state.width = state.width.max(MIN_WIDTH);
    state.height = state.height.max(MIN_HEIGHT);
    if !areas.is_empty() {
        let max_w = areas.iter().map(|a| a.width).fold(0.0, f64::max);
        let max_h = areas.iter().map(|a| a.height).fold(0.0, f64::max);
        state.width = state.width.min(max_w);
        state.height = state.height.min(max_h);
    }
    let position_ok = state.x.is_some_and(f64::is_finite)
        && state.y.is_some_and(f64::is_finite)
        && !areas.is_empty()
        && areas.iter().any(|area| visible_enough(&state, area));
    if !position_ok {
        state.x = None;
        state.y = None;
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Area {
        Area {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        }
    }

    #[test]
    fn defaults_are_1200_by_800_without_position() {
        let s = WindowState::default();
        assert_eq!((s.width, s.height), (1200.0, 800.0));
        assert_eq!((s.x, s.y), (None, None));
        assert!(!s.maximized);
    }

    #[test]
    fn load_save_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let s = WindowState {
            width: 1000.0,
            height: 700.0,
            x: Some(10.0),
            y: Some(20.0),
            maximized: false,
        };
        save(tmp.path(), &s).unwrap();
        assert_eq!(load(tmp.path()).unwrap(), s);
        assert!(!tmp.path().join("window.json.tmp").exists());
    }

    #[test]
    fn missing_or_bad_file_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), None);
        std::fs::write(tmp.path().join(FILE_NAME), "not json").unwrap();
        assert_eq!(load(tmp.path()), None);
        std::fs::write(tmp.path().join(FILE_NAME), r#"{"width":"bad"}"#).unwrap();
        assert_eq!(load(tmp.path()), None);
    }

    #[test]
    fn merge_keeps_previous_size_when_maximized() {
        let prev = WindowState {
            width: 1000.0,
            height: 650.0,
            x: Some(40.0),
            y: Some(50.0),
            maximized: false,
        };
        let current = WindowState {
            width: 1440.0,
            height: 900.0,
            x: Some(0.0),
            y: Some(0.0),
            maximized: true,
        };
        let merged = merge(Some(prev.clone()), current);
        assert!(merged.maximized);
        assert_eq!((merged.width, merged.height), (1000.0, 650.0));
        assert_eq!(merged.x, prev.x);
    }

    #[test]
    fn merge_without_previous_uses_default_size_when_maximized() {
        let merged = merge(
            None,
            WindowState {
                maximized: true,
                ..Default::default()
            },
        );
        assert_eq!(
            (merged.width, merged.height),
            (DEFAULT_WIDTH, DEFAULT_HEIGHT)
        );
        assert!(merged.maximized);
    }

    #[test]
    fn sanitize_clamps_size_and_drops_offscreen_position() {
        let s = sanitize(
            Some(WindowState {
                width: 5000.0,
                height: 10.0,
                x: Some(5000.0),
                y: Some(5000.0),
                maximized: false,
            }),
            &[area()],
        );
        assert_eq!(s.width, 1440.0);
        assert_eq!(s.height, 400.0);
        assert_eq!(s.x, None);
        assert_eq!(s.y, None);
    }

    #[test]
    fn sanitize_accepts_negative_coordinate_secondary_monitor() {
        let areas = [
            area(),
            Area {
                x: -1920.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
        ];
        let s = sanitize(
            Some(WindowState {
                width: 800.0,
                height: 600.0,
                x: Some(-1800.0),
                y: Some(100.0),
                maximized: false,
            }),
            &areas,
        );
        assert_eq!(s.x, Some(-1800.0));
    }

    #[test]
    fn sanitize_needs_120_visible_pixels() {
        let s = sanitize(
            Some(WindowState {
                width: 800.0,
                height: 600.0,
                x: Some(-700.0),
                y: Some(0.0),
                maximized: false,
            }),
            &[area()],
        );
        assert_eq!(s.x, None);
    }

    #[test]
    fn sanitize_without_areas_only_restores_size() {
        let s = sanitize(
            Some(WindowState {
                width: 900.0,
                height: 600.0,
                x: Some(10.0),
                y: Some(10.0),
                maximized: true,
            }),
            &[],
        );
        assert_eq!((s.x, s.y), (None, None));
        assert!(s.maximized);
    }

    #[test]
    fn non_finite_or_absurd_size_falls_back_to_defaults() {
        for (w, h) in [(f64::NAN, 800.0), (1200.0, f64::INFINITY), (1.0e7, 800.0)] {
            let s = sanitize(
                Some(WindowState {
                    width: w,
                    height: h,
                    x: None,
                    y: None,
                    maximized: false,
                }),
                &[area()],
            );
            assert_eq!((s.width, s.height), (DEFAULT_WIDTH, DEFAULT_HEIGHT));
        }
    }
}
