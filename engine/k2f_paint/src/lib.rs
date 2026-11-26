mod banner;
mod blit;
mod blur;
mod box_op;
mod decoration;
mod document;
mod error;
mod executor;
mod export;
mod fill;
mod form_fields;
mod geo_index;
mod geom;
mod glyphs;
mod image;
mod placeholders;
mod query;
mod rgb;
mod shadow;
mod text;
mod text_layer;

pub use banner::Banner;
pub use decoration::{decoration_lines, TextDecorationLine};
pub use document::{OpenedDocument, OFFICIAL_PNG_SCALE};
pub use error::PaintError;
pub use executor::{
    load_faces, rasterize_layout_page, rasterize_layout_page_rgba, rasterize_lockfile_page_rgb,
    render_layout_page_to_png, render_lockfile_page_rgb, render_lockfile_page_rgba,
    render_lockfile_page_to_png, single_font_map, PagePixmap,
};
pub use export::{
    document_markdown, export_pages_jpeg, export_pages_jpeg_official, export_pages_png,
    export_pages_png_official, png_to_jpeg,
};
pub use fill::resolve_fill;
pub use form_fields::FormFieldLoc;
pub use geo_index::{geo_for_op, geo_for_op_str, index_geometry_multi, index_geometry_multi_str};
pub use geom::{parse_hex_rgba, pt_to_px_u32};
pub use glyphs::{
    baseline_y_pt, face_for, face_style_is_bold, face_style_is_italic, face_subfamily,
    glyph_origin_pt, placed_glyphs, PlacedGlyph,
};
pub use image::{
    cover_src, cover_src_rect_100000, decode_raster, letterbox_dest, letterbox_rect, lookup_image,
    raster_for_embed, render_svg_uniform, svg_export_raster_px, svg_intrinsic_px,
    svg_png_for_export, SVG_EXPORT_PX_PER_PT, SVG_RASTER_MAX_PX,
};
pub use query::LocatedBox;
pub use rgb::{pixmap_to_rgb8, pixmap_to_rgba8};
pub use text_layer::{spans_for_page, TextSpan};
