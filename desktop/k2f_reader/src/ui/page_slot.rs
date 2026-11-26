use super::raster::Raster;

/// Official 2× baseline plus optional higher-density display raster.
///
/// `painted` is false when this slot has no pixels for the current geometry.
/// Width and height stay, so the stack does not jump. The pixel buffer is empty.
#[derive(Debug, Clone)]
pub struct PageSlot {
    pub baseline: Raster,
    painted: bool,
    /// `(quantize bucket, pixels)` when denser than baseline.
    pub display: Option<(f32, Raster)>,
}

impl PageSlot {
    pub fn from_baseline(baseline: Raster) -> Self {
        Self {
            baseline,
            painted: true,
            display: None,
        }
    }

    /// Page size with no pixels. Scroll and idle treat this as not yet drawn.
    pub fn unpainted(width: u32, height: u32) -> Self {
        let mut slot = Self::from_baseline(Raster::blank(width.max(1), height.max(1), 0));
        slot.make_unpainted(width, height);
        slot
    }

    pub fn is_painted(&self) -> bool {
        self.painted
    }

    /// Drop the bitmap. The page size stays so later pages keep their places.
    pub fn make_unpainted(&mut self, width: u32, height: u32) {
        self.baseline.width = width.max(1);
        self.baseline.height = height.max(1);
        self.baseline.pixels.clear();
        self.painted = false;
        self.clear_display();
    }

    pub fn layout_size(&self) -> (u32, u32) {
        (self.baseline.width, self.baseline.height)
    }

    /// Current baseline, or nothing when this slot was cleared for a later paint.
    pub fn baseline_pixels(&self) -> Option<(u32, u32, &[u32])> {
        if !self.painted {
            return None;
        }
        Some((
            self.baseline.width,
            self.baseline.height,
            self.baseline.pixels.as_slice(),
        ))
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<u32> {
        if !self.painted {
            return None;
        }
        self.baseline.get(x, y)
    }

    pub fn blit_src(&self) -> &Raster {
        match &self.display {
            Some((_, r)) => r,
            None => &self.baseline,
        }
    }

    pub fn display_bucket(&self) -> Option<f32> {
        self.display.as_ref().map(|(s, _)| *s)
    }

    pub fn set_display(&mut self, bucket: f32, raster: Raster) {
        self.display = Some((bucket, raster));
    }

    /// New baseline pixels. The previous zoom layer was painted from the old page.
    pub fn replace_baseline(&mut self, baseline: Raster) {
        self.baseline = baseline;
        self.painted = true;
        self.clear_display();
    }

    pub fn clear_display(&mut self) {
        self.display = None;
    }
}
