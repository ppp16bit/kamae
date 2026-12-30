use earcut::Earcut;
use glam::Vec2;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

const CURVE_STEPS: usize = 6;
const LINE_SPACING: f32 = 1.6;
const BLANK: f32 = 0.5;

struct Letter {
    outline: Vec<Vec2>,
    holes: Vec<Vec<Vec2>>,
}

#[derive(Debug, Default)]
pub struct Lettering {
    pub triangles: Vec<Vec2>,
    pub outline: Vec<[Vec2; 2]>,
    pub half: Vec2,
}

impl Lettering {
    pub fn new(text: &str) -> Self {
        let mut loops = lines(text);
        let rows = text.lines().count().max(1);
        let tall = 1.0 + LINE_SPACING * (rows - 1) as f32;
        let down = Vec2::Y * (1.0 - tall / 2.0);
        for point in loops.iter_mut().flatten().flatten() {
            point.y -= down.y;
        }
        let points = loops.iter().flatten().flatten();
        let wide = points.map(|point| point.x.abs()).fold(BLANK, f32::max);
        let mut lettering = Self {
            half: Vec2::new(wide, tall / 2.0),
            ..Self::default()
        };
        for outline in loops.iter().flatten() {
            let ends = pairs(outline).map(|(from, to)| [from, to]);
            lettering.outline.extend(ends);
        }
        for letter in loops.into_iter().flat_map(separate) {
            lettering.fill(&letter);
        }
        lettering
    }

    fn fill(&mut self, letter: &Letter) {
        let mut points = letter.outline.clone();
        let mut holes = Vec::new();
        for hole in &letter.holes {
            holes.push(points.len() as u32);
            points.extend(hole);
        }
        let mut corners: Vec<u32> = Vec::new();
        let flat = points.iter().map(|point| point.to_array());
        Earcut::new().earcut(flat, &holes, &mut corners);
        let corners = corners.iter().map(|corner| points[*corner as usize]);
        self.triangles.extend(corners);
    }
}

fn lines(text: &str) -> Vec<Vec<Vec<Vec2>>> {
    let Ok(font) = FontRef::new(epaint_default_fonts::UBUNTU_LIGHT) else {
        return Vec::new();
    };
    let (size, location) = (Size::unscaled(), LocationRef::default());
    let metrics = font.metrics(size, location);
    let capital = metrics.cap_height.unwrap_or(metrics.ascent).max(1.0);
    let widths = font.glyph_metrics(size, location);
    let (names, outlines) = (font.charmap(), font.outline_glyphs());
    let mut glyphs = Vec::new();
    for (row, line) in text.lines().enumerate() {
        let first = glyphs.len();
        let mut pen = Pen {
            origin: Vec2::new(0.0, -LINE_SPACING * row as f32 * capital),
            ..Pen::default()
        };
        for letter in line.chars() {
            let glyph = names.map(letter).unwrap_or_default();
            if let Some(outline) = outlines.get(glyph) {
                let settings = DrawSettings::unhinted(size, location);
                if outline.draw(settings, &mut pen).is_err() {
                    pen.loops.clear();
                }
            }
            glyphs.push(std::mem::take(&mut pen.loops));
            pen.origin.x += widths.advance_width(glyph).unwrap_or_default();
        }
        let half = Vec2::X * pen.origin.x / 2.0;
        for point in glyphs[first..].iter_mut().flatten().flatten() {
            *point = (*point - half) / capital;
        }
    }
    glyphs
}

#[derive(Default)]
struct Pen {
    origin: Vec2,
    loops: Vec<Vec<Vec2>>,
}

impl Pen {
    fn last(&self) -> Vec2 {
        let last = self.loops.last().and_then(|points| points.last());
        last.map_or(Vec2::ZERO, |point| *point - self.origin)
    }

    fn add(&mut self, point: Vec2) {
        if let Some(points) = self.loops.last_mut() {
            points.push(point + self.origin);
        }
    }

    fn curve(&mut self, place: impl Fn(f32) -> Vec2) {
        for step in 1..=CURVE_STEPS {
            self.add(place(step as f32 / CURVE_STEPS as f32));
        }
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.loops.push(vec![Vec2::new(x, y) + self.origin]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add(Vec2::new(x, y));
    }

    fn quad_to(&mut self, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, c) = (self.last(), Vec2::new(bx, by), Vec2::new(x, y));
        self.curve(|t| a.lerp(b, t).lerp(b.lerp(c, t), t));
    }

    fn curve_to(&mut self, bx: f32, by: f32, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, b) = (self.last(), Vec2::new(bx, by));
        let (c, d) = (Vec2::new(cx, cy), Vec2::new(x, y));
        self.curve(|t| {
            let middle = b.lerp(c, t);
            let (start, end) = (a.lerp(b, t).lerp(middle, t), middle.lerp(c.lerp(d, t), t));
            start.lerp(end, t)
        });
    }

    fn close(&mut self) {
        if let Some(points) = self.loops.last_mut() {
            points.dedup_by(|a, b| a.distance(*b) < 1e-3);
            while points.len() > 1 && points[0].distance(points[points.len() - 1]) < 1e-3 {
                points.pop();
            }
            if points.len() < 3 {
                self.loops.pop();
            }
        }
    }
}

fn separate(loops: Vec<Vec<Vec2>>) -> Vec<Letter> {
    let depth = |index: usize| {
        let others = loops.iter().enumerate();
        others
            .filter(|(other, outline)| *other != index && contains(outline, loops[index][0]))
            .count()
    };
    let depths: Vec<usize> = (0..loops.len()).map(depth).collect();
    let turned = |index: usize, wanted: f32| {
        let mut points = loops[index].clone();
        if area(&points) * wanted < 0.0 {
            points.reverse();
        }
        points
    };
    let solid = (0..loops.len()).filter(|index| depths[*index].is_multiple_of(2));
    solid
        .map(|outer| {
            let holes = (0..loops.len()).filter(|inner| {
                depths[*inner] == depths[outer] + 1 && contains(&loops[outer], loops[*inner][0])
            });
            Letter {
                outline: turned(outer, 1.0),
                holes: holes.map(|inner| turned(inner, -1.0)).collect(),
            }
        })
        .collect()
}

fn area(points: &[Vec2]) -> f32 {
    pairs(points).map(|(a, b)| a.perp_dot(b)).sum::<f32>() / 2.0
}

fn pairs(points: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> {
    let next = points.iter().cycle().skip(1);
    points.iter().copied().zip(next.copied())
}

fn contains(outline: &[Vec2], point: Vec2) -> bool {
    let crossings = pairs(outline).filter(|(a, b)| {
        let between = (a.y > point.y) != (b.y > point.y);
        between && point.x < a.x + (point.y - a.y) / (b.y - a.y) * (b.x - a.x)
    });
    crossings.count() % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(lettering: &Lettering, point: Vec2) -> bool {
        lettering
            .triangles
            .as_chunks::<3>()
            .0
            .iter()
            .any(|[a, b, c]| {
                let sides = [(a, b), (b, c), (c, a)];
                let turns = sides.map(|(from, to)| (to - from).perp_dot(point - from) > 0.0);
                turns == [true; 3] || turns == [false; 3]
            })
    }

    #[test]
    fn letters_keep_their_holes_and_grow_with_the_text() {
        let one = Lettering::new("O");
        assert!(!covers(&one, Vec2::ZERO), "o miolo do O é vazado");
        let points = one.triangles.iter().map(|point| point.x);
        let right = points.fold(f32::MIN, f32::max);
        assert!(covers(&one, Vec2::new(right - 0.03, 0.0)));
        assert!((one.half.y - 0.5).abs() < 1e-6);
        assert!(Lettering::new("OO").half.x > 1.8 * one.half.x);
        assert!(Lettering::new("O\nO").half.y > one.half.y + 0.6);
        assert!(!Lettering::new("ação % 8 &").triangles.is_empty());
        for blank in ["", "  ", "\n"] {
            let blank = Lettering::new(blank);
            assert!(blank.triangles.is_empty() && blank.half.x > 0.0);
        }
    }

    #[test]
    fn lines_are_centered_around_the_middle() {
        let two = Lettering::new("H\nH");
        let heights = || two.triangles.iter().map(|point| point.y);
        let high = heights().fold(f32::MIN, f32::max);
        let low = heights().fold(f32::MAX, f32::min);
        assert!((high - two.half.y).abs() < 0.02, "{high}");
        assert!((low + two.half.y).abs() < 0.02, "{low}");
    }
}
