//! Bounded in-memory Android View and FrameLayout subset. The guest describes
//! a view tree. Only the acting user may choose where to present or capture it.
use crate::{invalid, unsupported, ManagedProgram};
use armr_types::Result;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Base,
    Text,
    Frame,
    Linear,
    Params,
}
pub(super) fn view_type(p: &ManagedProgram, id: u16) -> Result<Kind> {
    match p.types.get(usize::from(id)).map(String::as_str) {
        Some("Landroid/widget/TextView;") => Ok(Kind::Text),
        Some("Landroid/view/View;") => Ok(Kind::Base),
        Some("Landroid/widget/FrameLayout;") => Ok(Kind::Frame),
        Some("Landroid/widget/FrameLayout$LayoutParams;") => Ok(Kind::Params),
        Some(_) => Err(unsupported("unmodeled managed Android View class")),
        None => Err(invalid("invalid DEX new-instance type index")),
    }
}
#[derive(Clone, Copy, Debug)]
struct Spec {
    w: i32,
    h: i32,
    g: i32,
}
#[derive(Clone, Debug)]
struct Object {
    kind: Kind,
    initialized: bool,
    argb: Option<u32>,
    view_id: i32,
    listener: bool,
    label: Option<armr_package::AndroidTextLayout>,
    spec: Option<Spec>,
    parent: Option<usize>,
    children: Vec<(usize, Spec)>,
    weighted: Option<(bool, Vec<(usize, u16)>)>,
}
#[derive(Default)]
pub(super) struct Views {
    heap: Vec<Object>,
    content: Option<usize>,
    focused: Option<usize>,
}
impl Views {
    pub(super) fn inflate_weighted(&mut self, l: armr_package::WeightedLayout) -> Result<usize> {
        if self.heap.len() + 1 + l.children.len() > 96 {
            return Err(unsupported("managed View object budget exceeded"));
        }
        let top = self.allocate(Kind::Linear)?;
        self.initialize(top, Kind::Linear)?;
        self.heap[top].argb = Some(l.background);
        let mut weights = Vec::with_capacity(l.children.len());
        for child in l.children {
            let i = self.allocate(Kind::Base)?;
            self.initialize(i, Kind::Base)?;
            self.heap[i].argb = Some(child.color);
            self.heap[i].view_id = child.id;
            self.heap[i].parent = Some(top);
            weights.push((i, child.weight));
        }
        self.heap[top].weighted = Some((l.horizontal, weights));
        Ok(top)
    }
    pub(super) fn inflated_text(
        &mut self,
        label: armr_package::AndroidTextLayout,
    ) -> Result<usize> {
        let i = self.allocate(Kind::Base)?;
        self.initialize(i, Kind::Base)?;
        // ARMR preview theme, not a platform theme or an Android IME.
        self.heap[i].argb = Some(0xfff9f9f9);
        self.heap[i].view_id = label.id;
        self.heap[i].label = Some(label);
        Ok(i)
    }
    pub(super) fn text(&mut self, i: usize, s: &str) -> Result<()> {
        if !self.class_is(i, "android/widget/TextView")? || s.len() > 2048 {
            return Err(unsupported(
                "invalid TextView receiver or text exceeds preview budget",
            ));
        }
        if let Some(l) = self.heap[i].label.as_mut() {
            l.text = s.to_owned();
            return Ok(());
        }
        let label = armr_package::AndroidTextLayout {
            text: s.to_owned(),
            sp: 14,
            id: self.heap[i].view_id,
            editable: false,
        };
        self.heap[i].label = Some(label);
        Ok(())
    }
    pub(super) fn is_initialized_view(&self, i: usize) -> bool {
        self.heap.get(i).is_some_and(|v| {
            v.initialized && matches!(v.kind, Kind::Base | Kind::Frame | Kind::Linear | Kind::Text)
        })
    }
    pub(super) fn allocate(&mut self, kind: Kind) -> Result<usize> {
        if self.heap.len() >= 96 {
            return Err(unsupported("managed View object budget exceeded"));
        }
        let i = self.heap.len();
        self.heap.push(Object {
            kind,
            initialized: false,
            argb: None,
            view_id: -1,
            listener: false,
            label: None,
            spec: None,
            parent: None,
            children: vec![],
            weighted: None,
        });
        Ok(i)
    }
    pub(super) fn initialize(&mut self, i: usize, kind: Kind) -> Result<()> {
        let v = self
            .heap
            .get_mut(i)
            .ok_or_else(|| invalid("invalid View reference"))?;
        if v.initialized || v.kind != kind {
            return Err(invalid("incorrect or repeated UI constructor"));
        }
        v.initialized = true;
        Ok(())
    }
    pub(super) fn params(&mut self, i: usize, w: i32, h: i32, g: i32) -> Result<()> {
        if !(w == -1 || (0..=16384).contains(&w))
            || !(h == -1 || (0..=16384).contains(&h))
            || !(g == -1
                || (g & !0x77 == 0
                    && matches!(g & 7, 0 | 1 | 3 | 5)
                    && matches!(g & 0x70, 0 | 0x10 | 0x30 | 0x50)))
        {
            return Err(unsupported(
                "FrameLayout needs fixed or MATCH_PARENT dimensions and supported physical gravity",
            ));
        }
        self.initialize(i, Kind::Params)?;
        self.heap[i].spec = Some(Spec {
            w,
            h,
            g: if g == -1 { 0 } else { g },
        });
        Ok(())
    }
    fn live(&self, i: usize) -> Result<&Object> {
        self.heap
            .get(i)
            .filter(|v| v.initialized && v.kind != Kind::Params)
            .ok_or_else(|| invalid("a constructed View is required"))
    }
    pub(super) fn frame(&self, i: usize) -> bool {
        self.live(i).is_ok_and(|v| v.kind == Kind::Frame)
    }
    pub(super) fn background(&mut self, i: usize, c: i32) -> Result<()> {
        self.live(i)?;
        self.heap[i].argb = Some(c as u32);
        Ok(())
    }
    /// Search the actual hierarchy, not the drawn/clipped rectangle list:
    /// detached roots may be searched on their own; duplicate IDs resolve
    /// parent first, then children in insertion order, independent of size.
    pub(super) fn find(&self, root: Option<usize>, id: i32) -> Result<Option<usize>> {
        let Some(start) = root.or(self.content) else {
            return Ok(None);
        };
        self.live(start)?;
        if id < 0 {
            return Ok(None);
        }
        let mut todo = vec![start];
        while let Some(i) = todo.pop() {
            let v = self.live(i)?;
            if v.view_id == id {
                return Ok(Some(i));
            }
            todo.extend(v.children.iter().rev().map(|v| v.0));
            if let Some((_, cells)) = &v.weighted {
                todo.extend(cells.iter().rev().map(|v| v.0));
            }
        }
        Ok(None)
    }
    pub(super) fn class_is(&self, i: usize, name: &str) -> Result<bool> {
        let v = self
            .heap
            .get(i)
            .filter(|v| v.initialized)
            .ok_or_else(|| invalid("uninitialized object in reference operation"))?;
        if v.kind == Kind::Params {
            return Ok(false);
        }
        let editable = v.label.as_ref().is_some_and(|t| t.editable);
        Ok(match name {
            "android/view/View" => true,
            "android/view/ViewGroup" => matches!(v.kind, Kind::Frame | Kind::Linear),
            "android/widget/LinearLayout" => v.kind == Kind::Linear,
            "android/widget/FrameLayout" => v.kind == Kind::Frame,
            "android/widget/TextView" => v.kind == Kind::Text || v.label.is_some(),
            "android/widget/EditText" => editable,
            _ => false,
        })
    }
    pub(super) fn id(&self, i: usize) -> Result<i32> {
        Ok(self.live(i)?.view_id)
    }
    pub(super) fn set_id(&mut self, i: usize, id: i32) -> Result<()> {
        self.live(i)?;
        self.heap[i].view_id = id;
        Ok(())
    }
    pub(super) fn listen(&mut self, i: usize, on: bool) -> Result<()> {
        self.live(i)?;
        self.heap[i].listener = on;
        Ok(())
    }
    pub(super) fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let bounds = Rect {
            x: 0,
            y: 0,
            w: crate::VIEW_WIDTH as i32,
            h: crate::VIEW_HEIGHT as i32,
        };
        layout(&self.heap, self.content?, bounds)
            .into_iter()
            .rev()
            .find_map(|(id, _, r)| {
                (self.heap[id].listener && x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
                    .then_some(id)
            })
    }
    pub(super) fn focus_at(&mut self, x: i32, y: i32) {
        self.focused = self.content.filter(|i| {
            self.heap[*i].label.as_ref().is_some_and(|t| t.editable)
                && (0..crate::VIEW_WIDTH as i32).contains(&x)
                && (0..crate::VIEW_HEIGHT as i32).contains(&y)
        });
    }
    pub(super) fn key(&mut self, k: u8) -> Result<()> {
        let Some(t) = self
            .focused
            .and_then(|i| self.heap.get_mut(i))
            .and_then(|o| o.label.as_mut())
        else {
            return Ok(());
        };
        if k == 8 {
            t.text.pop();
        } else if (32..127).contains(&k) && t.text.len() < 2048 {
            t.text.push(char::from(k));
        } else if t.text.len() >= 2048 {
            return Err(unsupported("managed text length budget exceeded"));
        }
        Ok(())
    }
    pub(super) fn attach(&mut self, i: usize) -> Result<()> {
        if self.live(i)?.parent.is_some() {
            return Err(invalid("View already has a parent"));
        }
        self.focused = None;
        self.content = Some(i);
        Ok(())
    }
    pub(super) fn add(&mut self, p: usize, id: usize, params: usize) -> Result<()> {
        if !self.frame(p) {
            return Err(invalid("addView requires a constructed FrameLayout"));
        }
        let spec = self
            .heap
            .get(params)
            .and_then(|s| s.spec)
            .ok_or_else(|| invalid("constructed FrameLayout.LayoutParams required"))?;
        if self.live(id)?.parent.is_some() || self.content == Some(id) {
            return Err(invalid("View already has a parent"));
        }
        let mut ancestor = Some(p);
        while let Some(a) = ancestor {
            if a == id {
                return Err(invalid("cyclic View parentage"));
            }
            ancestor = self.heap[a].parent;
        }
        self.heap[p].children.push((id, spec));
        self.heap[id].parent = Some(p);
        Ok(())
    }
    pub(super) fn remove(&mut self, p: usize, id: usize) -> Result<()> {
        if !self.frame(p) {
            return Err(invalid("removeView requires a constructed FrameLayout"));
        }
        if self.live(id)?.parent == Some(p) {
            self.heap[p].children.retain(|(i, _)| *i != id);
            self.heap[id].parent = None;
        }
        Ok(())
    }
    pub(super) fn snapshot(&self, destroyed: bool) -> Option<Surface> {
        if destroyed {
            return None;
        }
        self.content.map(|root| Surface {
            root,
            objects: self.heap.clone(),
        })
    }
}
#[derive(Clone, Debug)]
pub struct Surface {
    root: usize,
    objects: Vec<Object>,
}
#[derive(Clone, Copy)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Rect {
    fn inside(self, p: Self) -> Self {
        let x = self.x.max(p.x);
        let y = self.y.max(p.y);
        Self {
            x,
            y,
            w: (self.x + self.w).min(p.x + p.w).saturating_sub(x).max(0),
            h: (self.y + self.h).min(p.y + p.h).saturating_sub(y).max(0),
        }
    }
    fn child(self, s: Spec) -> Self {
        let w = if s.w < 0 { self.w } else { s.w };
        let h = if s.h < 0 { self.h } else { s.h };
        let dx = match s.g & 7 {
            1 => (self.w - w) / 2,
            5 => self.w - w,
            _ => 0,
        };
        let dy = match s.g & 0x70 {
            0x10 => (self.h - h) / 2,
            0x50 => self.h - h,
            _ => 0,
        };
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w,
            h,
        }
    }
}
// Single authoritative back-to-front composition order and ancestor clip
// for rendering and input. Heap size and depth are bounded at construction.
fn layout(objects: &[Object], root: usize, canvas: Rect) -> Vec<(usize, Rect, Rect)> {
    let mut todo = vec![(root, canvas, canvas)];
    let mut out = Vec::new();
    while let Some((id, rect, parent)) = todo.pop() {
        let clip = rect.inside(parent);
        if clip.w == 0 || clip.h == 0 {
            continue;
        }
        out.push((id, rect, clip));
        if let Some((horizontal, cells)) = &objects[id].weighted {
            let mut extent = if *horizontal { rect.w } else { rect.h };
            let mut total: i32 = cells.iter().map(|(_, w)| i32::from(*w)).sum();
            let mut consumed = 0;
            let mut children = Vec::with_capacity(cells.len());
            for &(child, w) in cells {
                // Positive bounded integer weights; use remaining space/weight,
                // as LinearLayout does, assigning the integer remainder to later children.
                let span = (i64::from(extent) * i64::from(w) / i64::from(total)) as i32;
                let mut sub = rect;
                if *horizontal {
                    sub.x += consumed;
                    sub.w = span;
                } else {
                    sub.y += consumed;
                    sub.h = span;
                }
                children.push((child, sub, clip));
                extent -= span;
                total -= i32::from(w);
                consumed += span;
            }
            todo.extend(children.into_iter().rev());
        }
        for &(child, spec) in objects[id].children.iter().rev() {
            todo.push((child, rect.child(spec), clip));
        }
    }
    out
}
fn allocated(size: usize) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    b.try_reserve_exact(size)
        .map_err(|_| unsupported("managed image allocation failed"))?;
    b.resize(size, 0);
    Ok(b)
}
mod glyphs {
    include!("text_glyphs.rs");
}
fn draw_label(
    pixels: &mut [u8],
    stride: u32,
    clip: Rect,
    label: &armr_package::AndroidTextLayout,
) -> Result<usize> {
    let glyphs = include_bytes!("text-glyphs.bin");
    let size = i32::from(label.sp);
    let sx = |n: i32| (n * size + 12) / 24;
    let (mut x, mut y) = (clip.x + 5, clip.y + 4);
    let mut work = 0;
    for c in label.text.bytes() {
        if c == b'\n' {
            x = clip.x + 5;
            y += sx(30);
            continue;
        }
        if !(32..127).contains(&c) {
            return Err(unsupported("text preview supports printable ASCII only"));
        }
        let g = (c - 32) as usize;
        let advance = sx(i32::from(glyphs::WIDTHS[g])).max(1);
        if x + advance > clip.x + clip.w && x > clip.x + 5 {
            x = clip.x + 5;
            y += sx(30);
        }
        if y >= clip.y + clip.h {
            break;
        }
        for yy in 0..sx(30).min(clip.y + clip.h - y).max(0) {
            for xx in 0..sx(26).min(clip.x + clip.w - x).max(0) {
                let index = g * 26 * 30
                    + ((yy * 24 / size) as usize).min(29) * 26
                    + ((xx * 24 / size) as usize).min(25);
                let alpha = u32::from(glyphs[index]);
                let out = (((y + yy) as usize) * (stride as usize) + (x + xx) as usize) * 3;
                for v in &mut pixels[out..out + 3] {
                    *v = ((u32::from(*v) * (255 - alpha) + 26 * alpha + 127) / 255) as u8;
                }
                work += 1;
            }
        }
        x += advance;
    }
    Ok(work)
}
#[path = "shaped_text.rs"]
mod shaped_text;
impl Surface {
    /// RGB24, row-major top down; fully transparent holes require an Android window
    /// theme, which we refuse for the root instead of inventing a background.
    pub fn pixels(&self, w: u32, h: u32) -> Result<Vec<u8>> {
        if !(1..=4096).contains(&w)
            || !(1..=4096).contains(&h)
            || u64::from(w) * u64::from(h) > 4_194_304
        {
            return Err(invalid("managed surface dimensions outside budget"));
        }
        let preview_matte =
            self.objects[self.root].kind == Kind::Text && self.objects[self.root].argb.is_none();
        if !preview_matte && self.objects[self.root].argb.is_none_or(|v| v >> 24 != 255) {
            return Err(unsupported(
                "this background requires Android theme/transparency composition",
            ));
        }
        let mut pixels = allocated((w * h * 3) as usize)?;
        if preview_matte {
            pixels.fill(249);
        } // existing ARMR neutral content-preview palette; no simulated OS chrome
        let canvas = Rect {
            x: 0,
            y: 0,
            w: w as i32,
            h: h as i32,
        };
        let mut budget = 64 * 1024 * 1024usize;
        for (id, rect, clip) in layout(&self.objects, self.root, canvas) {
            let obj = &self.objects[id];
            if let Some(argb) = obj.argb {
                let [a, r, g, b] = argb.to_be_bytes();
                if a > 0 {
                    budget = budget
                        .checked_sub(clip.w as usize * clip.h as usize)
                        .ok_or_else(|| unsupported("managed overdraw budget exceeded"))?;
                    for y in clip.y..clip.y + clip.h {
                        let start = ((y as u32 * w + clip.x as u32) * 3) as usize;
                        for pixel in pixels[start..start + clip.w as usize * 3].chunks_exact_mut(3)
                        {
                            if a == 255 {
                                pixel.copy_from_slice(&[r, g, b]);
                            } else {
                                let alpha = u32::from(a);
                                for (dst, src) in pixel.iter_mut().zip([r, g, b]) {
                                    *dst = ((u32::from(src) * alpha
                                        + u32::from(*dst) * (255 - alpha)
                                        + 127)
                                        / 255) as u8;
                                }
                            }
                        }
                    }
                }
            }
            if let Some(label) = &obj.label {
                let spent = if obj.kind == Kind::Text || !label.text.is_ascii() {
                    shaped_text::draw(&mut pixels, w, rect, clip, label)?
                } else {
                    draw_label(&mut pixels, w, clip, label)?
                };
                budget = budget
                    .checked_sub(spent)
                    .ok_or_else(|| unsupported("managed glyph budget exceeded"))?;
            }
        }
        Ok(pixels)
    }
    pub fn encode_bmp(&self, w: u32, h: u32) -> Result<Vec<u8>> {
        let pixels = self.pixels(w, h)?;
        let row = w * 3;
        let stride = (row + 3) & !3;
        let bytes = h * stride;
        let total = 54 + bytes;
        let mut out = allocated(total as usize)?;
        out[..2].copy_from_slice(b"BM");
        for (offset, n) in [
            (2, total),
            (10, 54),
            (14, 40),
            (18, w),
            (22, h),
            (34, bytes),
        ] {
            out[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
        }
        out[26..28].copy_from_slice(&1u16.to_le_bytes());
        out[28..30].copy_from_slice(&24u16.to_le_bytes());
        for (dest, src) in out[54..]
            .chunks_exact_mut(stride as usize)
            .zip(pixels.rchunks_exact(row as usize))
        {
            for (d, s) in dest[..row as usize]
                .chunks_exact_mut(3)
                .zip(src.chunks_exact(3))
            {
                d.copy_from_slice(&[s[2], s[1], s[0]]);
            }
        }
        Ok(out)
    }
}
