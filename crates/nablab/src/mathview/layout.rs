//! Box layout of the display tree (a small subset of TeX's rules).
//!
//! Coordinates: origin at the left end of the baseline, y grows downwards (screen convention). `asc` is the
//! height above the baseline, `desc` the depth below it. Text measurement is abstracted by [`Measurer`] so the
//! layout can be unit-tested without a GPU or real fonts.

use super::{BigSym, Delim, Node, TextKind};

/// Measures text set in the math font at a given size.
pub trait Measurer {
    type Text: Clone;
    /// Returns the measured text handle, its advance width, ascent and descent (positive numbers).
    fn text(&mut self, s: &str, size: f32) -> (Self::Text, f32, f32, f32);
}

#[derive(Clone, Debug)]
pub enum Item<T> {
    /// Text whose baseline starts at `(x, y)`.
    Text { x: f32, y: f32, text: T },
    /// Polyline (rules, radicals, stretched delimiters).
    Path { pts: Vec<[f32; 2]>, width: f32 },
}

/// A laid-out piecewise row: value and condition.
type CaseRow<T> = (LBox<T>, LBox<T>);

#[derive(Clone, Debug)]
pub struct LBox<T> {
    pub w: f32,
    pub asc: f32,
    pub desc: f32,
    pub items: Vec<Item<T>>,
}

impl<T: Clone> LBox<T> {
    fn empty() -> Self {
        Self {
            w: 0.0,
            asc: 0.0,
            desc: 0.0,
            items: Vec::new(),
        }
    }

    pub fn height(&self) -> f32 {
        self.asc + self.desc
    }

    /// Appends `other` with its origin at `(dx, dy)` relative to ours (does not change our metrics).
    fn place(&mut self, other: &LBox<T>, dx: f32, dy: f32) {
        for it in &other.items {
            self.items.push(match it {
                Item::Text { x, y, text } => Item::Text {
                    x: x + dx,
                    y: y + dy,
                    text: text.clone(),
                },
                Item::Path { pts, width } => Item::Path {
                    pts: pts.iter().map(|p| [p[0] + dx, p[1] + dy]).collect(),
                    width: *width,
                },
            });
        }
    }

    fn path(&mut self, pts: Vec<[f32; 2]>, width: f32) {
        self.items.push(Item::Path { pts, width });
    }
}

/// Spacing and size rules, in multiples of the current font size.
mod k {
    pub const OP_SPACE: f32 = 0.22;
    pub const REL_SPACE: f32 = 0.28;
    pub const PUNCT_SPACE: f32 = 0.17;
    /// Height of the math axis (centre of `−`, fraction bars) above the baseline.
    pub const AXIS: f32 = 0.26;
    pub const RULE: f32 = 0.055;
    pub const FRAC_GAP: f32 = 0.12;
    pub const FRAC_PAD: f32 = 0.08;
    pub const SCRIPT: f32 = 0.7;
    pub const FRAC: f32 = 0.9;
    pub const SUP_SHIFT: f32 = 0.36;
    pub const SUB_SHIFT: f32 = 0.22;
    pub const BIG_SUM: f32 = 1.35;
    pub const BIG_INT: f32 = 1.8;
    pub const DELIM_STROKE: f32 = 0.06;
}

/// Lays out `node` at font size `size` (the base size of the row).
pub fn layout<M: Measurer>(node: &Node, size: f32, m: &mut M) -> LBox<M::Text> {
    Layout { base: size, m }.node(node, size)
}

struct Layout<'a, M: Measurer> {
    base: f32,
    m: &'a mut M,
}

impl<M: Measurer> Layout<'_, M> {
    fn script(&self, s: f32) -> f32 {
        (s * k::SCRIPT).max(self.base * 0.5)
    }

    fn frac_size(&self, s: f32) -> f32 {
        (s * k::FRAC).max(self.base * 0.55)
    }

    fn text(&mut self, s: &str, size: f32) -> LBox<M::Text> {
        let (t, w, asc, desc) = self.m.text(s, size);
        LBox {
            w,
            asc,
            desc,
            items: vec![Item::Text {
                x: 0.0,
                y: 0.0,
                text: t,
            }],
        }
    }

    /// Ascent/descent of ordinary text at this size (used to decide when delimiters must stretch).
    fn text_metrics(&mut self, s: f32) -> (f32, f32) {
        let (_, _, a, d) = self.m.text("(", s);
        (a, d)
    }

    fn node(&mut self, n: &Node, s: f32) -> LBox<M::Text> {
        match n {
            Node::Text(t, kind) => {
                let mut b = self.text(t, s);
                let (l, r) = match kind {
                    TextKind::Op => (k::OP_SPACE, k::OP_SPACE),
                    TextKind::Rel => (k::REL_SPACE, k::REL_SPACE),
                    TextKind::Punct => (0.0, k::PUNCT_SPACE),
                    TextKind::Italic | TextKind::Upright => (0.0, 0.0),
                };
                if l > 0.0 || r > 0.0 {
                    let mut out = LBox {
                        w: b.w + (l + r) * s,
                        asc: b.asc,
                        desc: b.desc,
                        items: Vec::new(),
                    };
                    out.place(&b, l * s, 0.0);
                    b = out;
                }
                b
            }
            Node::Space(em) => LBox {
                w: em * s,
                ..LBox::empty()
            },
            Node::Row(items) => self.row(items, s),
            Node::Frac(a, b) => self.frac(a, b, s),
            Node::Scripts { base, sub, sup } => {
                let b = self.node(base, s);
                self.scripts(b, sub.as_deref(), sup.as_deref(), s)
            }
            Node::Sqrt { index, body } => self.sqrt(index.as_deref(), body, s),
            Node::Fenced(d, body) => {
                let b = self.node(body, s);
                self.fenced(*d, b, s)
            }
            Node::BigOp { sym, lower, upper } => {
                self.big_op(*sym, lower.as_deref(), upper.as_deref(), s)
            }
            Node::Cases(rows) => self.cases(rows, s),
        }
    }

    fn row(&mut self, items: &[Node], s: f32) -> LBox<M::Text> {
        let mut out = LBox::empty();
        for (i, it) in items.iter().enumerate() {
            // A leading operator is unary: no space before it.
            let b = match it {
                Node::Text(t, TextKind::Op) if i == 0 => {
                    self.node(&Node::Text(t.clone(), TextKind::Upright), s)
                }
                _ => self.node(it, s),
            };
            out.place(&b, out.w, 0.0);
            out.w += b.w;
            out.asc = out.asc.max(b.asc);
            out.desc = out.desc.max(b.desc);
        }
        out
    }

    fn frac(&mut self, a: &Node, b: &Node, s: f32) -> LBox<M::Text> {
        let fs = self.frac_size(s);
        let num = self.node(a, fs);
        let den = self.node(b, fs);
        let rule = (k::RULE * s).max(1.0);
        let gap = k::FRAC_GAP * s;
        let pad = k::FRAC_PAD * s;
        let w = num.w.max(den.w) + 2.0 * pad;
        let axis = k::AXIS * s;
        let num_base = -axis - rule * 0.5 - gap - num.desc;
        let den_base = -axis + rule * 0.5 + gap + den.asc;
        let mut out = LBox {
            w,
            asc: -num_base + num.asc,
            desc: den_base + den.desc,
            items: Vec::new(),
        };
        out.place(&num, (w - num.w) * 0.5, num_base);
        out.place(&den, (w - den.w) * 0.5, den_base);
        out.path(vec![[pad * 0.5, -axis], [w - pad * 0.5, -axis]], rule);
        out
    }

    fn scripts(
        &mut self,
        base: LBox<M::Text>,
        sub: Option<&Node>,
        sup: Option<&Node>,
        s: f32,
    ) -> LBox<M::Text> {
        let ss = self.script(s);
        let mut out = LBox {
            w: base.w,
            asc: base.asc,
            desc: base.desc,
            items: Vec::new(),
        };
        out.place(&base, 0.0, 0.0);
        let x = base.w + 0.04 * s;
        let mut w = base.w;
        let sup_box = sup.map(|n| self.node(n, ss));
        let sub_box = sub.map(|n| self.node(n, ss));
        // Shifts are relative to ordinary text; taller bases (fractions, brackets) push scripts further out.
        let (ta, td) = self.text_metrics(s);
        let mut up = sup_box
            .as_ref()
            .map(|_| k::SUP_SHIFT * s + (base.asc - ta).max(0.0));
        let mut down = sub_box
            .as_ref()
            .map(|_| k::SUB_SHIFT * s + (base.desc - td).max(0.0));
        // Keep a gap between a superscript and a subscript.
        if let (Some(u), Some(d), Some(p), Some(b)) =
            (up.as_mut(), down.as_mut(), &sup_box, &sub_box)
        {
            let gap = (*u - p.desc) - (b.asc - *d);
            let min_gap = 0.08 * s;
            if gap < min_gap {
                *d += min_gap - gap;
            }
        }
        if let (Some(p), Some(u)) = (&sup_box, up) {
            out.place(p, x, -u);
            out.asc = out.asc.max(u + p.asc);
            w = w.max(x + p.w);
        }
        if let (Some(b), Some(d)) = (&sub_box, down) {
            out.place(b, x, d);
            out.desc = out.desc.max(d + b.desc);
            w = w.max(x + b.w);
        }
        out.w = w + 0.03 * s;
        out
    }

    fn sqrt(&mut self, index: Option<&Node>, body: &Node, s: f32) -> LBox<M::Text> {
        let b = self.node(body, s);
        let rule = (k::RULE * s).max(1.0);
        let gap = 0.12 * s;
        let top = -(b.asc + gap + rule * 0.5);
        let bottom = b.desc + 0.05 * s;
        let h = bottom - top;
        let rw = 0.5 * s + 0.08 * h;
        let idx = index.map(|n| {
            let ss = self.script(self.script(s).max(self.base * 0.5));
            self.node(n, ss)
        });
        // Shift the radical right so a root index fits above its left part.
        let shift = idx.as_ref().map_or(0.0, |i| (i.w - 0.45 * rw).max(0.0));
        let x0 = shift;
        let mut out = LBox {
            w: x0 + rw + b.w + 0.1 * s,
            asc: -top + rule * 0.5,
            desc: bottom,
            items: Vec::new(),
        };
        out.path(
            vec![
                [x0, top + 0.6 * h],
                [x0 + 0.18 * rw, top + 0.52 * h],
                [x0 + 0.45 * rw, bottom],
                [x0 + rw, top],
                [x0 + rw + b.w + 0.1 * s, top],
            ],
            rule,
        );
        out.place(&b, x0 + rw + 0.05 * s, 0.0);
        if let Some(i) = idx {
            let base_y = top + 0.5 * h - 0.05 * s;
            out.place(&i, x0 + 0.42 * rw - i.w, base_y);
            out.asc = out.asc.max(-base_y + i.asc);
        }
        out
    }

    /// Wraps `body` in delimiters: font glyphs when it is no taller than text, drawn paths otherwise.
    fn fenced(&mut self, d: Delim, body: LBox<M::Text>, s: f32) -> LBox<M::Text> {
        let (ta, td) = self.text_metrics(s);
        let (open, close) = d.chars();
        if body.asc <= ta * 1.05 && body.desc <= td * 1.1 {
            let o = self.text(&open.to_string(), s);
            let c = self.text(&close.to_string(), s);
            let mut out = LBox {
                w: o.w + body.w + c.w,
                asc: body.asc.max(o.asc),
                desc: body.desc.max(o.desc),
                items: Vec::new(),
            };
            out.place(&o, 0.0, 0.0);
            out.place(&body, o.w, 0.0);
            out.place(&c, o.w + body.w, 0.0);
            return out;
        }
        // Stretched: centred on the body with a little overshoot.
        let top = -body.asc - 0.08 * s;
        let bottom = body.desc + 0.08 * s;
        let h = bottom - top;
        let dw = match d {
            Delim::Bar => 0.25 * s,
            Delim::Brace => 0.35 * s + 0.03 * h,
            _ => 0.3 * s + 0.04 * h,
        };
        let stroke = (k::DELIM_STROKE * s).max(1.0);
        let mut out = LBox {
            w: dw * 2.0 + body.w,
            asc: -top,
            desc: bottom,
            items: Vec::new(),
        };
        out.place(&body, dw, 0.0);
        let right = out.w;
        for (left_side, x0) in [(true, 0.0f32), (false, right - dw)] {
            let pts = delim_path(d, left_side, x0, dw, top, bottom);
            for p in pts {
                out.path(p, stroke);
            }
        }
        out
    }

    fn big_op(
        &mut self,
        sym: BigSym,
        lower: Option<&Node>,
        upper: Option<&Node>,
        s: f32,
    ) -> LBox<M::Text> {
        let scale = match sym {
            BigSym::Int
            | BigSym::Iint
            | BigSym::Iiint
            | BigSym::CurveInt
            | BigSym::Oint
            | BigSym::SurfInt
            | BigSym::Oiint => k::BIG_INT,
            _ => k::BIG_SUM,
        };
        let mut glyph = self.text(&sym.char().to_string(), s * scale);
        // Centre the symbol on the math axis.
        let centre = (glyph.desc - glyph.asc) * 0.5;
        let dy = -k::AXIS * s - centre;
        let mut g = LBox {
            w: glyph.w,
            asc: glyph.asc - dy,
            desc: glyph.desc + dy,
            items: Vec::new(),
        };
        g.place(&glyph, 0.0, dy);
        glyph = g;
        if matches!(
            sym,
            BigSym::Int | BigSym::CurveInt | BigSym::Oint | BigSym::SurfInt | BigSym::Oiint
        ) {
            return self.scripts_at_corners(glyph, lower, upper, s);
        }
        let ss = self.script(s);
        let lo = lower.map(|n| self.node(n, ss));
        let hi = upper.map(|n| self.node(n, ss));
        let w = glyph
            .w
            .max(lo.as_ref().map_or(0.0, |b| b.w))
            .max(hi.as_ref().map_or(0.0, |b| b.w));
        let gap = 0.1 * s;
        let mut out = LBox {
            w: w + 0.12 * s,
            asc: glyph.asc,
            desc: glyph.desc,
            items: Vec::new(),
        };
        out.place(&glyph, (w - glyph.w) * 0.5, 0.0);
        if let Some(h) = hi {
            let y = -glyph.asc - gap - h.desc;
            out.place(&h, (w - h.w) * 0.5, y);
            out.asc = -y + h.asc;
        }
        if let Some(l) = lo {
            let y = glyph.desc + gap + l.asc;
            out.place(&l, (w - l.w) * 0.5, y);
            out.desc = y + l.desc;
        }
        out
    }

    /// Integral limits: upper at the top right, lower at the bottom right of the sign.
    fn scripts_at_corners(
        &mut self,
        glyph: LBox<M::Text>,
        lower: Option<&Node>,
        upper: Option<&Node>,
        s: f32,
    ) -> LBox<M::Text> {
        let ss = self.script(s);
        let mut out = LBox {
            w: glyph.w,
            asc: glyph.asc,
            desc: glyph.desc,
            items: Vec::new(),
        };
        out.place(&glyph, 0.0, 0.0);
        let mut w: f32 = glyph.w;
        if let Some(n) = upper {
            let b = self.node(n, ss);
            let x = glyph.w * 0.95 + 0.05 * s;
            let y = -glyph.asc + b.asc * 0.8;
            out.place(&b, x, y);
            out.asc = out.asc.max(-y + b.asc);
            w = w.max(x + b.w);
        }
        if let Some(n) = lower {
            let b = self.node(n, ss);
            let x = glyph.w * 0.5;
            let y = glyph.desc + b.asc * 0.2;
            out.place(&b, x, y);
            out.desc = out.desc.max(y + b.desc);
            w = w.max(x + b.w);
        }
        out.w = w + 0.1 * s;
        out
    }

    fn cases(&mut self, rows: &[(Node, Option<Node>)], s: f32) -> LBox<M::Text> {
        let laid: Vec<CaseRow<M::Text>> = rows
            .iter()
            .map(|(v, c)| {
                let vb = self.node(v, s);
                let cb = match c {
                    Some(c) => {
                        let row = Node::Row(vec![
                            Node::Text("if".into(), TextKind::Upright),
                            Node::Space(0.3),
                            c.clone(),
                        ]);
                        self.node(&row, s)
                    }
                    None => self.node(&Node::Text("otherwise".into(), TextKind::Upright), s),
                };
                (vb, cb)
            })
            .collect();
        let col1 = laid.iter().map(|(v, _)| v.w).fold(0.0, f32::max);
        let col2 = laid.iter().map(|(_, c)| c.w).fold(0.0, f32::max);
        let row_gap = 0.18 * s;
        let col_gap = 0.9 * s;
        // Stack rows downward from y = 0, then centre the block on the math axis.
        let mut y = 0.0f32;
        let mut placed = Vec::new();
        for (i, (v, c)) in laid.iter().enumerate() {
            let asc = v.asc.max(c.asc);
            let desc = v.desc.max(c.desc);
            if i > 0 {
                y += row_gap;
            }
            y += asc;
            placed.push(y);
            y += desc;
        }
        let total = y;
        let shift = -total * 0.5 - k::AXIS * s;
        let mut body = LBox {
            w: col1 + col_gap + col2,
            asc: -shift,
            desc: total + shift,
            items: Vec::new(),
        };
        for ((v, c), base) in laid.iter().zip(placed) {
            body.place(v, 0.0, base + shift);
            body.place(c, col1 + col_gap, base + shift);
        }
        // Brace on the left only.
        let top = -body.asc - 0.05 * s;
        let bottom = body.desc + 0.05 * s;
        let h = bottom - top;
        let dw = 0.35 * s + 0.03 * h;
        let mut out = LBox {
            w: dw + body.w + 0.1 * s,
            asc: -top,
            desc: bottom,
            items: Vec::new(),
        };
        for p in delim_path(Delim::Brace, true, 0.0, dw, top, bottom) {
            out.path(p, (k::DELIM_STROKE * s).max(1.0));
        }
        out.place(&body, dw, 0.0);
        out
    }
}

/// Polylines for a stretched delimiter occupying `[x0, x0 + w] × [top, bottom]`.
fn delim_path(d: Delim, left: bool, x0: f32, w: f32, top: f32, bottom: f32) -> Vec<Vec<[f32; 2]>> {
    // Build the left-hand version, then mirror for the right.
    let h = bottom - top;
    let mid = (top + bottom) * 0.5;
    let inner = w * 0.75; // x of the delimiter's far end (near the body)
    let outer = w * 0.25;
    let mut paths: Vec<Vec<[f32; 2]>> = match d {
        Delim::Paren => {
            let n = 24;
            vec![
                (0..=n)
                    .map(|i| {
                        let t = i as f32 / n as f32;
                        // Quadratic Bézier from top-inner through the outer side to bottom-inner.
                        let a = [inner, top];
                        let c = [outer - w * 0.2, mid];
                        let b = [inner, bottom];
                        let u = 1.0 - t;
                        [
                            u * u * a[0] + 2.0 * u * t * c[0] + t * t * b[0],
                            u * u * a[1] + 2.0 * u * t * c[1] + t * t * b[1],
                        ]
                    })
                    .collect(),
            ]
        }
        Delim::Bar => vec![vec![[w * 0.5, top], [w * 0.5, bottom]]],
        Delim::Floor => vec![vec![[outer, top], [outer, bottom], [inner, bottom]]],
        Delim::Ceil => vec![vec![[inner, top], [outer, top], [outer, bottom]]],
        Delim::Brace => {
            let x_mid = w * 0.45;
            let r = (w * 0.3).min(h * 0.1);
            vec![vec![
                [inner, top],
                [x_mid + r * 0.3, top + r * 0.25],
                [x_mid, top + r],
                [x_mid, mid - r],
                [x_mid - r * 0.3, mid - r * 0.25],
                [outer - w * 0.1, mid],
                [x_mid - r * 0.3, mid + r * 0.25],
                [x_mid, mid + r],
                [x_mid, bottom - r],
                [x_mid + r * 0.3, bottom - r * 0.25],
                [inner, bottom],
            ]]
        }
    };
    for p in &mut paths {
        for pt in p.iter_mut() {
            if !left {
                pt[0] = w - pt[0];
            }
            pt[0] += x0;
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    // REQ: UI-5 (D-31) — layout geometry, measured with a fake fixed-pitch font.
    use super::*;
    use crate::mathview::statement_node;
    use nablab_math::parse_statement;

    struct Fake;
    impl Measurer for Fake {
        type Text = String;
        fn text(&mut self, s: &str, size: f32) -> (String, f32, f32, f32) {
            (
                s.to_string(),
                0.5 * size * s.chars().count() as f32,
                0.75 * size,
                0.25 * size,
            )
        }
    }

    fn lay(src: &str) -> LBox<String> {
        let n = statement_node(&parse_statement(src).unwrap());
        layout(&n, 20.0, &mut Fake)
    }

    fn texts(b: &LBox<String>) -> Vec<(String, f32, f32)> {
        b.items
            .iter()
            .filter_map(|i| match i {
                Item::Text { x, y, text } => Some((text.clone(), *x, *y)),
                Item::Path { .. } => None,
            })
            .collect()
    }

    #[test]
    fn plain_row_is_one_line() {
        let b = lay("x + y");
        assert_eq!(b.asc, 15.0);
        assert_eq!(b.desc, 5.0);
        // x, +, y with operator spacing
        assert!((b.w - (10.0 + 10.0 + 2.0 * 0.22 * 20.0 + 10.0)).abs() < 1e-3);
        assert!(texts(&b).iter().all(|(_, _, y)| *y == 0.0));
    }

    #[test]
    fn fraction_stacks_and_is_taller() {
        let b = lay("1/(2x)");
        let t = texts(&b);
        let one = t.iter().find(|(s, ..)| s == "1").unwrap();
        let two = t.iter().find(|(s, ..)| s == "2").unwrap();
        assert!(
            one.2 < 0.0 && two.2 > one.2,
            "numerator above denominator: {t:?}"
        );
        assert!(b.asc > 15.0 && b.desc > 5.0);
        // numerator centred over the wider denominator
        assert!(one.1 > two.1);
        assert!(
            b.items.iter().any(|i| matches!(i, Item::Path { .. })),
            "fraction bar"
        );
    }

    #[test]
    fn superscript_is_raised_and_smaller_subscript_lowered() {
        let b = lay("x^2");
        let t = texts(&b);
        assert!(t[1].2 < 0.0, "{t:?}");
        assert!(b.asc > 15.0);
        let b = lay("x_1");
        let t = texts(&b);
        assert!(t[1].2 > 0.0, "{t:?}");
        let b = lay("x_1^2");
        let t = texts(&b);
        let sup = t.iter().find(|(s, ..)| s == "2").unwrap();
        let sub = t.iter().find(|(s, ..)| s == "1").unwrap();
        // gap between the bottom of the superscript and the top of the subscript
        assert!(
            (sub.2 - 0.75 * 14.0) - (sup.2 + 0.25 * 14.0) >= 1.5,
            "{t:?}"
        );
    }

    #[test]
    fn radical_encloses_body() {
        let b = lay("sqrt(x)");
        let x = texts(&b)[0].clone();
        assert!(x.1 > 5.0, "body right of the radical sign");
        assert!(b.w > x.1 + 10.0 - 1e-3);
        assert!(b.asc > 15.0);
        let r = lay("root(3, x)");
        assert!(texts(&r).iter().any(|(s, ..)| s == "3"));
    }

    #[test]
    fn delimiters_stretch_only_for_tall_content() {
        let b = lay("2(x+1)");
        assert!(texts(&b).iter().any(|(s, ..)| s == "("));
        let b = lay("2(1/x + 1)");
        assert!(
            !texts(&b).iter().any(|(s, ..)| s == "("),
            "drawn, not a glyph"
        );
        assert!(
            b.items
                .iter()
                .filter(|i| matches!(i, Item::Path { .. }))
                .count()
                >= 3
        );
    }

    #[test]
    fn big_operators_have_limits() {
        let b = lay("sum_{n=1}^{10} n");
        let t = texts(&b);
        let sigma = t.iter().find(|(s, ..)| s == "∑").unwrap();
        let ten = t.iter().find(|(s, ..)| s == "10").unwrap();
        let one = t.iter().find(|(s, ..)| s == "1").unwrap();
        assert!(ten.2 < sigma.2 - 10.0 && one.2 > sigma.2, "{t:?}");
        let b = lay("int_0^1 x dx");
        let t = texts(&b);
        let int = t.iter().find(|(s, ..)| s == "∫").unwrap();
        let hi = t.iter().find(|(s, ..)| s == "1").unwrap();
        assert!(hi.1 > int.1, "limits to the right of ∫");
    }

    #[test]
    fn cases_stack_rows() {
        let b = lay("{x > 0: 1, x < 0: -1, 0}");
        let t = texts(&b);
        let ifs: Vec<_> = t.iter().filter(|(s, ..)| s == "if").collect();
        assert_eq!(ifs.len(), 2);
        assert!(ifs[1].2 > ifs[0].2);
        assert!(t.iter().any(|(s, ..)| s == "otherwise"));
        assert!(b.height() > 3.0 * 20.0);
    }

    #[test]
    fn every_item_lies_inside_the_box() {
        for src in [
            "x^2 + y^2 + z^2 = 1",
            "z = 1/(1 + x^2) - sqrt(1 - y^2/4)",
            "(cos t, sin t, t/5)",
            "sum_{n=1}^{10} x^n/n!",
            "int_0^pi sin(x)^2 dx",
            "{x^2 + y^2 < 1: 1/(1+x), 0}",
            "root(3, x/(y+1))",
            "|x/2| + floor(y/3)",
        ] {
            let b = lay(src);
            for it in &b.items {
                let (x0, x1, y0, y1) = match it {
                    Item::Text { x, y, text } => {
                        let w = 0.5 * 20.0 * text.chars().count() as f32;
                        (*x, x + w * 0.0, *y - 1.0, *y)
                    }
                    Item::Path { pts, .. } => (
                        pts.iter().map(|p| p[0]).fold(f32::MAX, f32::min),
                        pts.iter().map(|p| p[0]).fold(f32::MIN, f32::max),
                        pts.iter().map(|p| p[1]).fold(f32::MAX, f32::min),
                        pts.iter().map(|p| p[1]).fold(f32::MIN, f32::max),
                    ),
                };
                assert!(
                    x0 >= -0.5 && x1 <= b.w + 0.5 && y0 >= -b.asc - 0.5 && y1 <= b.desc + 0.5,
                    "{src}: item {it:?} outside box w={} asc={} desc={}",
                    b.w,
                    b.asc,
                    b.desc
                );
            }
        }
    }
}
