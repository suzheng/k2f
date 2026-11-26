use k2f_core::{GeometryNode, LayoutResult, LockFile, PaintOp, RenderPlan};
use std::collections::{BTreeMap, HashMap};
use tiny_skia::{Color, Pixmap};
use ttf_parser::Face;

use crate::blur::apply_backdrop_blur;
use crate::box_op::draw_box;
use crate::error::PaintError;
use crate::geom::pt_to_px_u32;
use crate::image::draw_image;
use crate::placeholders::draw_table_placeholder;
use crate::text::draw_text;

pub fn single_font_map(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut m = BTreeMap::new();
    m.insert("default".to_string(), bytes.to_vec());
    m
}

pub fn load_faces<'a>(
    fonts: &'a BTreeMap<String, Vec<u8>>,
) -> Result<HashMap<String, Face<'a>>, PaintError> {
    let entries: Vec<(&String, &Vec<u8>)> = fonts
        .iter()
        .filter(|(name, _)| k2f_core::is_font_face_path(name))
        .collect();
    if entries.is_empty() {
        return Err(PaintError::Font("package has no embedded font".into()));
    }
    let mut faces: HashMap<String, Face<'_>> = HashMap::new();
    for (name, bytes) in &entries {
        let face = Face::parse(bytes, 0).map_err(|_| {
            PaintError::Font(format!("FONT_INVALID: '{name}' is not a valid TTF/OTF"))
        })?;
        faces.insert((*name).clone(), face);
        if let Some(stem) = std::path::Path::new(name).file_stem() {
            let stem = stem.to_string_lossy().into_owned();
            if !faces.contains_key(&stem) {
                let face = Face::parse(bytes, 0).map_err(|_| {
                    PaintError::Font(format!("FONT_INVALID: '{stem}' is not a valid TTF/OTF"))
                })?;
                faces.insert(stem, face);
            }
        }
    }
    if !faces.contains_key("default") {
        let (name, bytes) = entries[0];
        let face = Face::parse(bytes, 0).map_err(|_| {
            PaintError::Font(format!("FONT_INVALID: '{name}' is not a valid TTF/OTF"))
        })?;
        faces.insert("default".into(), face);
    }
    Ok(faces)
}

fn require_positive_scale(scale: f32) -> Result<(), PaintError> {
    if !scale.is_finite() || scale <= 0.0 {
        Err(PaintError::InvalidScale)
    } else {
        Ok(())
    }
}

pub fn render_lockfile_page_rgb(
    lock: &LockFile,
    page_idx: usize,
    scale: f32,
    fonts: &BTreeMap<String, Vec<u8>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<(u32, u32, Vec<u8>), PaintError> {
    if lock.has_unknown_paint_ops() {
        return Err(PaintError::UnknownOp);
    }
    require_positive_scale(scale)?;
    let faces = load_faces(fonts)?;
    rasterize_lockfile_page_rgb(lock, page_idx, scale, &faces, images)
}

/// Rasterize one page to RGB using faces already returned by [`load_faces`].
/// Pixel bytes match [`render_lockfile_page_rgb`]. Font parsing is not included.
pub fn rasterize_lockfile_page_rgb(
    lock: &LockFile,
    page_idx: usize,
    scale: f32,
    faces: &HashMap<String, Face<'_>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<(u32, u32, Vec<u8>), PaintError> {
    if lock.has_unknown_paint_ops() {
        return Err(PaintError::UnknownOp);
    }
    require_positive_scale(scale)?;
    let pixmap = render_lockfile_page_to_pixmap(lock, page_idx, scale, faces, images)?;
    Ok((
        pixmap.width(),
        pixmap.height(),
        crate::rgb::pixmap_to_rgb8(&pixmap),
    ))
}

/// Same paint as [`render_lockfile_page_rgb`], cleared to transparent and
/// returned as straight RGBA. Existing RGB callers stay on an opaque white clear.
pub fn render_lockfile_page_rgba(
    lock: &LockFile,
    page_idx: usize,
    scale: f32,
    fonts: &BTreeMap<String, Vec<u8>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<(u32, u32, Vec<u8>), PaintError> {
    if lock.has_unknown_paint_ops() {
        return Err(PaintError::UnknownOp);
    }
    require_positive_scale(scale)?;
    let faces = load_faces(fonts)?;
    let pixmap = render_lockfile_page_to_pixmap_clear(
        lock,
        page_idx,
        scale,
        &faces,
        images,
        Color::from_rgba8(0, 0, 0, 0),
    )?;
    Ok((
        pixmap.width(),
        pixmap.height(),
        crate::rgb::pixmap_to_rgba8(&pixmap),
    ))
}

/// One session page after the opaque-white raster and before PNG decode.
pub struct PagePixmap {
    pixmap: Pixmap,
}

impl PagePixmap {
    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// Same `Pixmap::encode_png` call [`render_layout_page_to_png`] makes.
    pub fn encode_png(&self) -> Result<Vec<u8>, PaintError> {
        self.pixmap
            .encode_png()
            .map_err(|err| PaintError::Png(err.to_string()))
    }

    pub fn to_rgba8(&self) -> Vec<u8> {
        crate::rgb::pixmap_to_rgba8(&self.pixmap)
    }
}

/// Raster one session page with faces from [`load_faces`].
///
/// Clear color matches [`render_layout_page_to_png`]: opaque white.
/// Encoding is [`PagePixmap::encode_png`], so a caller can time the two apart.
pub fn rasterize_layout_page(
    geometry: &LayoutResult,
    plan: &RenderPlan,
    page_idx: usize,
    scale: f32,
    faces: &HashMap<String, Face<'_>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<PagePixmap, PaintError> {
    if k2f_core::render_plan_has_unknown_ops(plan) {
        return Err(PaintError::UnknownOp);
    }
    require_positive_scale(scale)?;
    let pixmap = render_layout_page_pixmap(
        geometry,
        plan,
        page_idx,
        scale,
        faces,
        images,
        Color::from_rgba8(255, 255, 255, 255),
    )?;
    Ok(PagePixmap { pixmap })
}

/// One session page as straight RGBA, using faces from [`load_faces`].
///
/// Clears to the same opaque white as [`render_layout_page_to_png`], then
/// [`pixmap_to_rgba8`](crate::rgb::pixmap_to_rgba8). RGB matches that PNG after
/// decode. This is not [`render_lockfile_page_rgba`], which clears transparent.
pub fn rasterize_layout_page_rgba(
    geometry: &LayoutResult,
    plan: &RenderPlan,
    page_idx: usize,
    scale: f32,
    faces: &HashMap<String, Face<'_>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<(u32, u32, Vec<u8>), PaintError> {
    let pixmap = rasterize_layout_page(geometry, plan, page_idx, scale, faces, images)?;
    Ok((pixmap.width(), pixmap.height(), pixmap.to_rgba8()))
}

/// Paint one page of a session layout. Same pixels as the lock path for the same
/// geometry, plan, fonts, and assets. No hash and no ZIP.
pub fn render_layout_page_to_png(
    geometry: &LayoutResult,
    plan: &RenderPlan,
    page_idx: usize,
    scale: f32,
    fonts: &BTreeMap<String, Vec<u8>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>, PaintError> {
    if k2f_core::render_plan_has_unknown_ops(plan) {
        return Err(PaintError::UnknownOp);
    }
    require_positive_scale(scale)?;
    let faces = load_faces(fonts)?;
    rasterize_layout_page(geometry, plan, page_idx, scale, &faces, images)?.encode_png()
}

pub fn render_lockfile_page_to_png(
    lock: &LockFile,
    page_idx: usize,
    scale: f32,
    fonts: &BTreeMap<String, Vec<u8>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>, PaintError> {
    require_positive_scale(scale)?;
    let faces = load_faces(fonts)?;
    let pixmap = render_lockfile_page_to_pixmap(lock, page_idx, scale, &faces, images)?;
    pixmap
        .encode_png()
        .map_err(|e| PaintError::Png(e.to_string()))
}

fn render_lockfile_page_to_pixmap(
    lock: &LockFile,
    page_idx: usize,
    scale: f32,
    faces: &HashMap<String, Face<'_>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<Pixmap, PaintError> {
    render_lockfile_page_to_pixmap_clear(
        lock,
        page_idx,
        scale,
        faces,
        images,
        Color::from_rgba8(255, 255, 255, 255),
    )
}

fn render_lockfile_page_to_pixmap_clear(
    lock: &LockFile,
    page_idx: usize,
    scale: f32,
    faces: &HashMap<String, Face<'_>>,
    images: &BTreeMap<String, Vec<u8>>,
    clear: Color,
) -> Result<Pixmap, PaintError> {
    render_layout_page_pixmap(
        &lock.geometry,
        &lock.render_plan,
        page_idx,
        scale,
        faces,
        images,
        clear,
    )
}

fn render_layout_page_pixmap(
    geometry: &LayoutResult,
    plan: &RenderPlan,
    page_idx: usize,
    scale: f32,
    faces: &HashMap<String, Face<'_>>,
    images: &BTreeMap<String, Vec<u8>>,
    clear: Color,
) -> Result<Pixmap, PaintError> {
    let page = geometry
        .pages
        .get(page_idx)
        .ok_or(PaintError::PageOutOfRange(page_idx))?;
    let plan = plan
        .pages
        .iter()
        .find(|p| p.index == page.index)
        .ok_or(PaintError::MissingRenderPlan(page.index))?;

    let w_px = pt_to_px_u32(page.width, scale).max(1);
    let h_px = pt_to_px_u32(page.height, scale).max(1);
    let mut pixmap = Pixmap::new(w_px, h_px).ok_or(PaintError::Pixmap)?;
    pixmap.fill(clear);

    let mut geo_by_id: HashMap<String, Vec<&GeometryNode>> = HashMap::new();
    crate::geo_index::index_geometry_multi(&page.root, &mut geo_by_id);
    let mut image_cache = crate::image::ImagePaintCache::default();

    for op in &plan.ops {
        execute_op(
            &mut pixmap,
            faces,
            images,
            &geo_by_id,
            op,
            scale,
            &mut image_cache,
        )?;
    }

    Ok(pixmap)
}

fn execute_op(
    pixmap: &mut Pixmap,
    faces: &HashMap<String, Face<'_>>,
    images: &BTreeMap<String, Vec<u8>>,
    geo_by_id: &HashMap<String, Vec<&GeometryNode>>,
    op: &PaintOp,
    scale: f32,
    image_cache: &mut crate::image::ImagePaintCache,
) -> Result<(), PaintError> {
    match op {
        PaintOp::BackdropBlur {
            rect,
            radius_pt,
            corner_radius_pt,
            ..
        } => {
            apply_backdrop_blur(pixmap, rect, *radius_pt, *corner_radius_pt, scale);
            Ok(())
        }
        PaintOp::DrawBox {
            rect, decoration, ..
        } => draw_box(pixmap, rect, decoration, scale),
        PaintOp::DrawText {
            node_id,
            rect,
            runs,
        } => draw_text(pixmap, faces, geo_by_id, node_id, rect, runs, scale),
        PaintOp::DrawImage {
            rect,
            src,
            fit,
            corner_radius_pt,
            ..
        } => draw_image(
            pixmap,
            rect,
            src,
            images,
            scale,
            *fit,
            *corner_radius_pt,
            image_cache,
        ),
        PaintOp::DrawTableReference { rect, .. } => {
            draw_table_placeholder(pixmap, rect, scale);
            Ok(())
        }
        PaintOp::Unknown => Err(PaintError::UnknownOp),
    }
}
