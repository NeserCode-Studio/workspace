use std::sync::atomic::{AtomicU32, Ordering};
use tauri::{LogicalSize, PhysicalPosition, PhysicalSize};

pub struct TrayLayout(AtomicU32);

impl Default for TrayLayout {
    fn default() -> Self {
        Self(AtomicU32::new(390))
    }
}

impl TrayLayout {
    pub fn height(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }

    pub fn set_height(&self, height: u32) -> bool {
        if !(64..=1024).contains(&height) {
            return false;
        }
        self.0.store(height, Ordering::Relaxed);
        true
    }
}

pub fn menu_size(scale: f64, height: u32) -> PhysicalSize<u32> {
    LogicalSize::new(280.0, f64::from(height)).to_physical::<u32>(scale)
}

pub fn menu_placement(
    icon: PhysicalPosition<f64>,
    icon_width: f64,
    target_scale: f64,
    height: u32,
    origin: PhysicalPosition<i32>,
    screen: PhysicalSize<u32>,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let size = menu_size(target_scale, height);
    let left = i64::from(origin.x);
    let top = i64::from(origin.y);
    let right = left + i64::from(screen.width.saturating_sub(size.width));
    let bottom = top + i64::from(screen.height.saturating_sub(size.height));
    let x = (icon.x + icon_width / 2.0 - f64::from(size.width) / 2.0).round() as i64;
    let y = (icon.y - f64::from(size.height)).round() as i64;
    (
        PhysicalPosition::new(
            x.clamp(left, right).clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            y.clamp(top, bottom).clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        ),
        size,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_uses_target_dpi_and_stays_on_negative_coordinate_monitor() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let (position, size) = menu_placement(
                PhysicalPosition::new(-20.0, 1040.0),
                20.0,
                scale,
                390,
                PhysicalPosition::new(-1920, 0),
                PhysicalSize::new(1920, 1080),
            );
            assert_eq!(size.width, (280.0 * scale).round() as u32);
            assert_eq!(size.height, (390.0 * scale).round() as u32);
            assert_eq!(position.x + size.width as i32, 0);
            assert_eq!(position.y + size.height as i32, 1040);
        }
    }

    #[test]
    fn menu_clamps_at_each_edge_on_offset_monitor() {
        for (x, y) in [
            (1920.0, -1080.0),
            (3839.0, -1080.0),
            (1920.0, -1.0),
            (3839.0, -1.0),
        ] {
            let (position, size) = menu_placement(
                PhysicalPosition::new(x, y),
                24.0,
                1.5,
                390,
                PhysicalPosition::new(1920, -1080),
                PhysicalSize::new(1920, 1080),
            );
            assert!(position.x >= 1920 && position.x + size.width as i32 <= 3840);
            assert!(position.y >= -1080 && position.y + size.height as i32 <= 0);
        }
    }

    #[test]
    fn oversized_menu_anchors_at_monitor_origin_without_panicking() {
        let (position, _) = menu_placement(
            PhysicalPosition::new(-200.0, -100.0),
            20.0,
            2.0,
            390,
            PhysicalPosition::new(-300, -200),
            PhysicalSize::new(300, 200),
        );
        assert_eq!(position, PhysicalPosition::new(-300, -200));
    }

    #[test]
    fn repeated_opens_and_dpi_switches_do_not_accumulate_size() {
        for _ in 0..100 {
            for scale in [1.0, 1.25, 2.0, 1.5, 1.0] {
                let (_, size) = menu_placement(
                    PhysicalPosition::new(1800.0, 1000.0),
                    20.0,
                    scale,
                    390,
                    PhysicalPosition::new(0, 0),
                    PhysicalSize::new(1920, 1080),
                );
                assert_eq!(size.width, (280.0 * scale).round() as u32);
                assert_eq!(size.height, (390.0 * scale).round() as u32);
            }
        }
    }

    #[test]
    fn fixed_menu_size_matches_window_config_and_ignores_live_geometry() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let window = config["app"]["windows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|window| window["label"] == "tray")
            .unwrap();
        assert_eq!(
            menu_size(1.0, 390).width as f64,
            window["width"].as_f64().unwrap()
        );
        assert_eq!(
            menu_size(1.0, TrayLayout::default().height()).height as f64,
            window["height"].as_f64().unwrap()
        );

        let source = include_str!("lib.rs");
        let handler = source
            .split("if is_right {")
            .nth(1)
            .unwrap()
            .split("toggle_main_window")
            .next()
            .unwrap();
        assert!(!handler.contains("outer_size()"));
        assert!(!handler.contains("inner_size()"));
        assert!(handler.contains("tray_position::menu_size(scale, height)"));
        assert!(handler.contains("window.set_size(size)"));
    }

    #[test]
    fn measured_content_height_survives_reopens_and_dpi_changes() {
        let layout = TrayLayout::default();
        assert!(layout.set_height(348));
        for _ in 0..100 {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let (_, size) = menu_placement(
                    PhysicalPosition::new(1800.0, 1000.0),
                    20.0,
                    scale,
                    layout.height(),
                    PhysicalPosition::new(0, 0),
                    PhysicalSize::new(1920, 1080),
                );
                assert_eq!(size.height, (348.0 * scale).round() as u32);
            }
        }
        assert!(!layout.set_height(0));
        assert!(!layout.set_height(2048));
        assert_eq!(layout.height(), 348);
    }
}
