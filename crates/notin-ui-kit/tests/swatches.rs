//! The colours of a picker fit its width, however many there are.

use std::path::PathBuf;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_ui_kit::ColorWheel;

fn picker(count: u8, width: f32) -> impl Fn() -> Element + Clone {
    move || {
        let colors: Vec<Color> = (0..count)
            .map(|index| Color::from_rgb(index.wrapping_mul(37), 90, index.wrapping_mul(11)))
            .collect();
        rect()
            .expanded()
            .child(ColorWheel::new().swatches(colors).width(width))
            .into_element()
    }
}

#[test]
fn swatches_stay_inside_the_picker() {
    for window in [(390.0, 844.0), (820.0, 1180.0), (1440.0, 860.0)] {
        for width in [240.0, 260.0, 276.0] {
            for count in [1, 5, 7, 8, 11, 24] {
                let app = picker(count, width);
                let (mut runner, ()) = TestingRunner::new(app, window.into(), |_| {}, 1.0);
                runner.sync_and_update();
                let cells = runner.find_many(|node, element| {
                    (element.accessibility().builder.role() == AccessibilityRole::RadioButton)
                        .then(|| node.layout().area)
                });
                assert_eq!(cells.len(), usize::from(count));
                let least = if window.0 < 600.0 { 44.0 } else { 34.0 };
                for (index, cell) in cells.iter().enumerate() {
                    assert!(
                        cell.min_x() >= 11.9 && cell.max_x() <= width - 11.9,
                        "{count} colours in {width}: {cell:?}"
                    );
                    assert!(cell.width() >= least && cell.height() >= least);
                    for other in &cells[..index] {
                        let (a, b) = (cell.inflate(-0.1, -0.1), other.inflate(-0.1, -0.1));
                        assert!(!a.intersects(&b), "{cell:?} over {other:?}");
                    }
                }
                let name = format!("swatches_{count}_{width}_{}.png", window.0);
                runner.render_to_file(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name));
            }
        }
    }
}
