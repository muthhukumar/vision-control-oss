//! SSD anchors for MediaPipe's 192×192 palm detector, generated the way MediaPipe's
//! `SsdAnchorsCalculator` does with the palm config: strides 8,16,16,16, one aspect ratio plus one
//! interpolated scale per layer (2 anchors per layer), fixed anchor size, offset 0.5. Layers with the
//! same stride share one feature map, so stride 16's three layers give 6 anchors per cell.

pub const INPUT: usize = 192;
const STRIDES: [usize; 4] = [8, 16, 16, 16];
const ANCHORS_PER_LAYER: usize = 2;

/// Anchor centers, normalized to the 192×192 input. Order: feature map, row, column, anchor.
pub fn palm_anchors() -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(2016);
    let mut i = 0;
    while i < STRIDES.len() {
        let stride = STRIDES[i];
        let mut layers = 0;
        while i < STRIDES.len() && STRIDES[i] == stride {
            layers += 1;
            i += 1;
        }
        let cells = INPUT.div_ceil(stride);
        for y in 0..cells {
            for x in 0..cells {
                let c = ((x as f32 + 0.5) / cells as f32, (y as f32 + 0.5) / cells as f32);
                out.extend(std::iter::repeat_n(c, layers * ANCHORS_PER_LAYER));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_matches_model_output() {
        assert_eq!(palm_anchors().len(), 2016);
    }

    #[test]
    fn layout() {
        let a = palm_anchors();
        let close = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).abs() < 1e-6 && (p.1 - q.1).abs() < 1e-6;
        // Stride 8: 24×24 cells, 2 anchors each.
        assert!(close(a[0], (0.5 / 24.0, 0.5 / 24.0)));
        assert!(close(a[1], a[0]));
        assert!(close(a[2], (1.5 / 24.0, 0.5 / 24.0)));
        assert!(close(a[48], (0.5 / 24.0, 1.5 / 24.0)));
        assert!(close(a[1151], (23.5 / 24.0, 23.5 / 24.0)));
        // Stride 16: 12×12 cells, 6 anchors each.
        assert!(close(a[1152], (0.5 / 12.0, 0.5 / 12.0)));
        assert!(close(a[1157], a[1152]));
        assert!(close(a[1158], (1.5 / 12.0, 0.5 / 12.0)));
        assert!(close(a[2015], (11.5 / 12.0, 11.5 / 12.0)));
    }
}
