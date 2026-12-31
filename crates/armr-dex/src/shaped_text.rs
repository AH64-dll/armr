//! Bounded Android TextView content preview. Paragraph direction and OpenType
//! shaping are preserved when wrapping. No host fonts or Android theme data.
use super::{unsupported, Rect};
use armr_types::Result;
use fontdue::{Font, FontSettings};
use rustybuzz::{Direction, Face, UnicodeBuffer};
use std::{ops::Range, sync::OnceLock};
use unicode_bidi::{BidiInfo, ParagraphInfo};

const FONT: &[u8] = include_bytes!("../resources/DejaVuSans.ttf");
static RASTER: OnceLock<Option<Font>> = OnceLock::new();
struct Line {
    width: i32,
    glyphs: Vec<(u16, f32, f32)>,
}

fn shape(
    bidi: &BidiInfo,
    para: &ParagraphInfo,
    range: Range<usize>,
    face: &Face,
    scale: f32,
    shaping_left: &mut usize,
) -> Result<Line> {
    *shaping_left = shaping_left
        .checked_sub(range.len())
        .ok_or_else(|| unsupported("text wrap measurement budget exceeded"))?;
    let (levels, runs) = bidi.visual_runs(para, range);
    let mut pen = 0f32;
    let mut glyphs = Vec::new();
    for run in runs {
        let mut buf = UnicodeBuffer::new();
        buf.push_str(&bidi.text[run.clone()]);
        buf.set_direction(if levels[run.start].is_rtl() {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        buf.guess_segment_properties();
        let out = rustybuzz::shape(face, &[], buf);
        for (info, pos) in out.glyph_infos().iter().zip(out.glyph_positions()) {
            if glyphs.len() >= 512
                || info.glyph_id == 0
                || info.glyph_id > u16::MAX as u32
                || pos.y_advance != 0
            {
                return Err(unsupported(
                    "text exceeds shaped glyph subset or glyph unavailable",
                ));
            }
            glyphs.push((
                info.glyph_id as u16,
                pen + pos.x_offset as f32 * scale,
                pos.y_offset as f32 * scale,
            ));
            pen += pos.x_advance as f32 * scale;
        }
    }
    Ok(Line {
        width: pen.ceil() as i32,
        glyphs,
    })
}

pub(super) fn draw(
    pixels: &mut [u8],
    stride: u32,
    bounds: Rect,
    clip: Rect,
    label: &armr_package::AndroidTextLayout,
) -> Result<usize> {
    if label.text.is_empty() || bounds.w < 1 || clip.h < 1 {
        return Ok(0);
    }
    if label.text.len() > 2048 {
        return Err(unsupported("text exceeds bounded preview length"));
    }
    let text = label.text.replace("\r\n", "\n");
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(unsupported("unsupported control character in TextView"));
    }
    let face =
        Face::from_slice(FONT, 0).ok_or_else(|| unsupported("preview shaping font unavailable"))?;
    let font = RASTER
        .get_or_init(|| Font::from_bytes(FONT, FontSettings::default()).ok())
        .as_ref()
        .ok_or_else(|| unsupported("preview glyph font unavailable"))?;
    let size = f32::from(label.sp);
    let metrics = font
        .horizontal_line_metrics(size)
        .ok_or_else(|| unsupported("font has no line metrics"))?;
    let line_step = (metrics.new_line_size.ceil() as i32).max(1);
    let mut top = bounds.y;
    let scale = size / face.units_per_em() as f32;
    let mut work = 0usize;
    let mut shaping_left = 65536usize;
    for part in text.split('\n') {
        if top >= clip.y + clip.h {
            break;
        }
        if part.is_empty() {
            top = top.saturating_add(line_step);
            continue;
        }
        let bidi = BidiInfo::new(part, None);
        if bidi.paragraphs.len() != 1 {
            return Err(unsupported("unsupported paragraph separator in TextView"));
        }
        let para = &bidi.paragraphs[0];
        // ASCII spaces are soft breaks; non-breaking spaces, joining clusters
        // and indivisible words are never split just to force a fit.
        let breaks = part
            .as_bytes()
            .windows(2)
            .enumerate()
            .filter_map(|(i, p)| (p[0] != b' ' && p[1] == b' ').then_some(i + 1))
            .collect::<Vec<_>>();
        let mut start = 0;
        while start < part.len() {
            if top >= clip.y + clip.h {
                return Ok(work);
            }
            let full = shape(
                &bidi,
                para,
                start..part.len(),
                &face,
                scale,
                &mut shaping_left,
            )?;
            let (line, next) = if full.width <= bounds.w {
                (full, part.len())
            } else {
                let mut lo = breaks.partition_point(|&b| b <= start);
                let mut hi = breaks.len();
                let mut best = None;
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    let end = breaks[mid];
                    let line = shape(&bidi, para, start..end, &face, scale, &mut shaping_left)?;
                    if line.width <= bounds.w {
                        best = Some((line, end));
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                let (line, end) = best.ok_or_else(|| {
                    unsupported(
                        "one TextView word exceeds its width; automatic word breaking unsupported",
                    )
                })?;
                let mut next = end;
                while part.as_bytes().get(next) == Some(&b' ') {
                    next += 1;
                }
                (line, next)
            };
            let left = if para.level.is_rtl() {
                bounds.x + bounds.w - line.width
            } else {
                bounds.x
            };
            let baseline = top + metrics.ascent.ceil() as i32;
            for (g, x, y) in line.glyphs {
                let (m, alpha) = font.rasterize_indexed(g, size);
                work = work
                    .checked_add(alpha.len())
                    .filter(|&n| n <= 1_048_576)
                    .ok_or_else(|| unsupported("text raster budget exceeded"))?;
                let x = left + x.round() as i32 + m.xmin;
                let y = baseline - y.round() as i32 - m.ymin - m.height as i32;
                for (n, &mask) in alpha.iter().enumerate() {
                    if mask == 0 {
                        continue;
                    }
                    let px = x + (n % m.width) as i32;
                    let py = y + (n / m.width) as i32;
                    if px < clip.x || py < clip.y || px >= clip.x + clip.w || py >= clip.y + clip.h
                    {
                        continue;
                    }
                    let at = (py as usize * stride as usize + px as usize) * 3;
                    for c in &mut pixels[at..at + 3] {
                        *c =
                            ((u32::from(*c) * (255 - u32::from(mask)) + 26 * u32::from(mask) + 127)
                                / 255) as u8;
                    }
                }
            }
            top = top.saturating_add(line_step);
            start = next;
        }
    }
    Ok(work)
}
