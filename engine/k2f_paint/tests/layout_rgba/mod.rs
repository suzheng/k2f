//! Opaque-white layout RGBA must match the decoded PNG of the same page.

use k2f_paint::{
    load_faces, rasterize_layout_page_rgba, render_layout_page_to_png, single_font_map,
    OFFICIAL_PNG_SCALE,
};

#[test]
fn layout_rgba_matches_png() {
    let lock = super::common::compile_case("1_page_letter");
    let fonts = single_font_map(&super::common::font_bytes());
    let images = super::common::case_images("1_page_letter");
    let png = render_layout_page_to_png(
        &lock.geometry,
        &lock.render_plan,
        0,
        OFFICIAL_PNG_SCALE,
        &fonts,
        &images,
    )
    .expect("png path");
    assert!(png.starts_with(b"\x89PNG"), "export path must stay PNG");
    let decoded = image::load_from_memory(&png).unwrap().to_rgba8();

    let faces = load_faces(&fonts).expect("parse faces once");
    let (width, height, rgba) = rasterize_layout_page_rgba(
        &lock.geometry,
        &lock.render_plan,
        0,
        OFFICIAL_PNG_SCALE,
        &faces,
        &images,
    )
    .expect("rgba path");

    assert_eq!(width, decoded.width());
    assert_eq!(height, decoded.height());
    assert!(
        width > 100 && height > 100,
        "raster {width}x{height} is not a letter page"
    );
    let png_raw = decoded.as_raw();
    assert_eq!(rgba.len(), png_raw.len());
    let mut saw_ink = false;
    for (i, (got, exp)) in rgba
        .chunks_exact(4)
        .zip(png_raw.chunks_exact(4))
        .enumerate()
    {
        if exp[0] != 255 || exp[1] != 255 || exp[2] != 255 {
            saw_ink = true;
        }
        assert_eq!(got[..3], exp[..3], "RGB pixel {i} rgba {got:?} png {exp:?}");
    }
    assert!(saw_ink, "letter page is blank white");
}
