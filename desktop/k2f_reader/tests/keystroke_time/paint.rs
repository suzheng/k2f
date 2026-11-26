//! Split `render_layout_page_to_png` into the stages `sync_body` waits on.
//! The public PNG function is unchanged: load faces, white raster, `encode_png`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use k2f_core::{LayoutResult, RenderPlan};
use k2f_paint::{load_faces, rasterize_layout_page, render_layout_page_to_png, OFFICIAL_PNG_SCALE};
use k2f_reader::ui::decode_png;

pub struct PaintReport {
    pub pages: usize,
    pub width: u32,
    pub height: u32,
    pub load_first: Duration,
    pub load_second: Duration,
    pub load_sum: Duration,
    pub raster: Duration,
    pub encode: Duration,
    pub decode: Duration,
}

pub fn time_pages(
    geometry: &LayoutResult,
    plan: &RenderPlan,
    fonts: &BTreeMap<String, Vec<u8>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> PaintReport {
    let pages = geometry.pages.len();
    assert!(pages >= 1);
    let mut load_sum = Duration::ZERO;
    let mut load_first = Duration::ZERO;
    let mut load_second = Duration::ZERO;
    let mut raster = Duration::ZERO;
    let mut encode = Duration::ZERO;
    let mut page0_png = Vec::new();
    let mut width = 0;
    let mut height = 0;
    let mut pngs = Vec::with_capacity(pages);

    for page in 0..pages {
        let started = Instant::now();
        let faces = load_faces(fonts).expect("parse embedded faces");
        let load = started.elapsed();
        load_sum += load;
        if page == 0 {
            load_first = load;
        } else if page == 1 {
            load_second = load;
        }

        let started = Instant::now();
        let pixmap =
            rasterize_layout_page(geometry, plan, page, OFFICIAL_PNG_SCALE, &faces, images)
                .expect("rasterize page");
        raster += started.elapsed();
        assert!(
            pixmap.width() > 100 && pixmap.height() > 100,
            "raster {}x{} is not a letter page",
            pixmap.width(),
            pixmap.height()
        );
        if page == 0 {
            width = pixmap.width();
            height = pixmap.height();
        }

        let started = Instant::now();
        let png = pixmap.encode_png().expect("encode png");
        encode += started.elapsed();
        if page == 0 {
            page0_png = png.clone();
        }
        pngs.push(png);
    }

    let started = Instant::now();
    for (page, png) in pngs.iter().enumerate() {
        let img = decode_png(png).expect("decode png");
        if page == 0 {
            assert!(
                img.as_raw().iter().any(|byte| *byte != 255),
                "page 0 raster is blank white"
            );
            assert_eq!(img.width(), width);
            assert_eq!(img.height(), height);
        }
    }
    let decode = started.elapsed();

    let direct = render_layout_page_to_png(geometry, plan, 0, OFFICIAL_PNG_SCALE, fonts, images)
        .expect("png path");
    assert_eq!(
        direct, page0_png,
        "split raster plus encode_png diverged from render_layout_page_to_png"
    );

    PaintReport {
        pages,
        width,
        height,
        load_first,
        load_second,
        load_sum,
        raster,
        encode,
        decode,
    }
}
