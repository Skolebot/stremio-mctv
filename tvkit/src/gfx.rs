//! Drawing, a piece at a time, on a screen of 1920 × 1080 points whatever the television has.

use crate::{shaders, text::Text};
use glow::HasContext;
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
};

pub const W: f32 = 1920.;
pub const H: f32 = 1080.;
pub type Color = [f32; 4];
pub const WHITE: Color = [1., 1., 1., 1.];
pub const INK: Color = [0.06, 0.06, 0.07, 1.];

pub fn white(alpha: f32) -> Color {
    [1., 1., 1., alpha]
}
pub fn black(alpha: f32) -> Color {
    [0., 0., 0., alpha]
}
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
pub fn fade(color: Color, by: f32) -> Color {
    [color[0], color[1], color[2], color[3] * by]
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.
    }
    /// Larger (or smaller) by this factor, around its middle.
    pub fn times(&self, k: f32) -> Self {
        rect(self.cx() - self.w * k / 2., self.cy() - self.h * k / 2., self.w * k, self.h * k)
    }
    pub fn moved(&self, x: f32, y: f32) -> Self {
        rect(self.x + x, self.y + y, self.w, self.h)
    }
    pub fn inset(&self, by: f32) -> Self {
        rect(self.x + by, self.y + by, self.w - 2. * by, self.h - 2. * by)
    }
    fn middle(&self) -> [f32; 4] {
        [self.cx(), self.cy(), self.w / 2., self.h / 2.]
    }
    pub fn seen(&self) -> bool {
        self.x < W && self.y < H && self.x + self.w > 0. && self.y + self.h > 0.
    }
}

/// A picture on the graphics chip.
pub struct Tex {
    gl: Rc<glow::Context>,
    id: glow::Texture,
    pub w: u32,
    pub h: u32,
}

impl Drop for Tex {
    fn drop(&mut self) {
        unsafe { self.gl.delete_texture(self.id) }
    }
}

struct Target {
    tex: Tex,
    buffer: glow::Framebuffer,
}

struct Program {
    id: glow::Program,
    places: RefCell<HashMap<&'static str, Option<glow::UniformLocation>>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub radius: f32,
    pub tint: Color,
    pub tilt: (f32, f32),
    pub shine: f32,
    /// Darker towards the bottom, for words.
    pub dim: f32,
    /// Which part of the picture, from 0 to 1.
    pub part: Rect,
    /// Smaller copies of the picture are softer.
    pub soft: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self { radius: 0., tint: WHITE, tilt: (0., 0.), shine: 0., dim: 0., part: rect(0., 0., 1., 1.), soft: 0. }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Glass {
    pub radius: f32,
    pub cover: Color,
    pub menu: bool,
    pub alpha: f32,
    /// How large the bend and the edge are.
    pub scale: f32,
    /// More see-through.
    pub clear: f32,
}

impl Default for Glass {
    fn default() -> Self {
        Self { radius: f32::MAX, cover: [0.; 4], menu: false, alpha: 1., scale: 2., clear: 0. }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub size: f32,
    pub weight: u16,
    pub color: Color,
    /// 0 from the left, 0.5 in the middle, 1 from the right.
    pub align: f32,
    pub wide: f32,
    pub lines: usize,
    pub leading: f32,
}

pub const fn font(size: f32, weight: u16) -> Font {
    Font { size, weight, color: WHITE, align: 0., wide: 0., lines: 1, leading: 1.24 }
}

impl Font {
    pub const fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
    pub const fn center(mut self) -> Self {
        self.align = 0.5;
        self
    }
    pub const fn right(mut self) -> Self {
        self.align = 1.;
        self
    }
    /// Cut off (with …) or broken into lines at this width.
    pub const fn within(mut self, wide: f32, lines: usize) -> Self {
        self.wide = wide;
        self.lines = lines;
        self
    }
}

#[derive(Clone, Copy)]
struct Spring {
    at: f32,
    speed: f32,
    seen: u64,
}

pub struct Gfx {
    gl: Rc<glow::Context>,
    picture: Program,
    plain: Program,
    shadow: Program,
    around: Program,
    words: Program,
    blur: Program,
    copy: Program,
    glass: Program,
    scene: Program,
    /// Only made where they are used: each takes a moment.
    room: OnceCell<Program>,
    spread: OnceCell<Program>,
    lens: OnceCell<Program>,
    drops: OnceCell<Program>,
    knob: OnceCell<Program>,
    low: Option<Target>,
    stage: Option<Target>,
    /// The picture before this one, and one that was put aside: a page that is left goes away softly.
    last: Option<Target>,
    kept: Option<Target>,
    /// The same, out of focus.
    gone: Option<Target>,
    near: [Option<Target>; 2],
    far: [Option<Target>; 3],
    pub size: (u32, u32),
    text: Text,
    signs: HashMap<(&'static str, u32), Tex>,
    springs: HashMap<(&'static str, usize), Spring>,
    /// Something is still on its way: another picture is needed.
    pub moving: bool,
    pub dt: f32,
    pub now: f64,
    frame: u64,
    /// A small copy of the film that plays below everything.
    pub film: Option<Tex>,
    pub has_film: bool,
    /// Whether glass bends and blurs, or is only a tint.
    pub real_glass: bool,
    pub still: bool,
}

fn program(gl: &glow::Context, body: &str) -> Program {
    unsafe {
        let id = gl.create_program().expect("a program");
        for (kind, source) in [(glow::VERTEX_SHADER, shaders::CORNER), (glow::FRAGMENT_SHADER, body)] {
            let shader = gl.create_shader(kind).expect("a shader");
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            assert!(gl.get_shader_compile_status(shader), "{}", gl.get_shader_info_log(shader));
            gl.attach_shader(id, shader);
            gl.delete_shader(shader);
        }
        gl.bind_attrib_location(id, 0, "a");
        gl.link_program(id);
        assert!(gl.get_program_link_status(id), "{}", gl.get_program_info_log(id));
        Program { id, places: RefCell::default() }
    }
}

enum Is<'a> {
    F(f32),
    F2([f32; 2]),
    F3([f32; 3]),
    F4([f32; 4]),
    I(i32),
    T(u32, &'a glow::Texture),
}

fn empty(gl: &glow::Context, w: u32, h: u32, small_ones: bool) -> glow::Texture {
    unsafe {
        let id = gl.create_texture().expect("a texture");
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(id));
        let levels = if small_ones { 32 - w.max(h).leading_zeros() } else { 1 };
        gl.tex_storage_2d(glow::TEXTURE_2D, levels as i32, glow::RGBA8, w as i32, h as i32);
        let less = if small_ones { glow::LINEAR_MIPMAP_LINEAR } else { glow::LINEAR };
        for (what, is) in [
            (glow::TEXTURE_MIN_FILTER, less),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, what, is as i32);
        }
        id
    }
}

fn upload(gl: &Rc<glow::Context>, w: u32, h: u32, rgba: &[u8], small_ones: bool) -> Tex {
    let id = empty(gl, w, h, small_ones);
    unsafe {
        gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(rgba)));
        if small_ones {
            gl.generate_mipmap(glow::TEXTURE_2D);
        }
    }
    Tex { gl: gl.clone(), id, w, h }
}

/// Room around a shape for its soft edge. (Without it a card that leans a little has a step in the middle of its edge.)
fn rim(radius: f32) -> f32 {
    if radius > 0. { 1. } else { 0. }
}

impl Gfx {
    pub fn new(gl: glow::Context) -> Self {
        let gl = Rc::new(gl);
        unsafe {
            let corners: [f32; 8] = [-1., -1., 1., -1., -1., 1., 1., 1.];
            let all = gl.create_vertex_array().ok();
            gl.bind_vertex_array(all);
            let buffer = gl.create_buffer().ok();
            gl.bind_buffer(glow::ARRAY_BUFFER, buffer);
            let bytes: Vec<u8> = corners.iter().flat_map(|c| c.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        }
        let make = |body: String| program(&gl, &body);
        Self {
            picture: make(shaders::picture()),
            plain: make(shaders::plain()),
            shadow: make(shaders::shadow()),
            around: make(shaders::around()),
            words: make(shaders::words()),
            blur: make(shaders::blur()),
            copy: make(shaders::copy()),
            glass: make(shaders::glass()),
            scene: make(shaders::scene()),
            room: OnceCell::new(),
            spread: OnceCell::new(),
            lens: OnceCell::new(),
            drops: OnceCell::new(),
            knob: OnceCell::new(),
            low: None,
            stage: None,
            last: None,
            kept: None,
            gone: None,
            near: [None, None],
            far: [None, None, None],
            size: (0, 0),
            text: Text::new(),
            signs: HashMap::new(),
            springs: HashMap::new(),
            moving: false,
            dt: 1. / 60.,
            now: 0.,
            frame: 0,
            film: None,
            has_film: false,
            real_glass: true,
            still: false,
            gl,
        }
    }

    // -------------------------------------------------------------------- pictures

    fn empty(&self, w: u32, h: u32, small_ones: bool) -> glow::Texture {
        empty(&self.gl, w, h, small_ones)
    }

    /// `rgba`: the colours already multiplied by how much there is of them.
    pub fn upload(&self, w: u32, h: u32, rgba: &[u8], small_ones: bool) -> Tex {
        upload(&self.gl, w, h, rgba, small_ones)
    }

    /// A large picture comes in parts, a few rows with each picture of the screen: all at once would be seen as a jerk.
    pub fn room_for(&self, w: u32, h: u32) -> Tex {
        Tex { gl: self.gl.clone(), id: self.empty(w, h, true), w, h }
    }

    /// So many rows of it, from this one on. `last`: it is whole now.
    pub fn rows(&self, tex: &Tex, from: u32, rgba: &[u8], last: bool) {
        let many = rgba.len() as i32 / (tex.w as i32 * 4);
        unsafe {
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(tex.id));
            self.gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, from as i32, tex.w as i32, many, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(rgba)));
            if last {
                self.gl.generate_mipmap(glow::TEXTURE_2D);
            }
        }
    }

    /// New contents for a picture of the same size.
    pub fn refill(&self, tex: &Tex, rgba: &[u8]) {
        unsafe {
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(tex.id));
            self.gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, tex.w as i32, tex.h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(rgba)));
        }
    }

    fn target(&self, w: u32, h: u32) -> Target {
        let tex = Tex { gl: self.gl.clone(), id: self.empty(w, h, false), w, h };
        unsafe {
            let buffer = self.gl.create_framebuffer().expect("a target");
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(buffer));
            self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex.id), 0);
            Target { tex, buffer }
        }
    }

    fn onto(&self, target: &Target) {
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.buffer));
            self.gl.viewport(0, 0, target.tex.w as i32, target.tex.h as i32);
        }
    }

    fn draw(&self, program: &Program, sets: &[(&'static str, Is)]) {
        let gl = &self.gl;
        unsafe {
            gl.use_program(Some(program.id));
            let mut places = program.places.borrow_mut();
            for (name, is) in sets {
                let place = places.entry(name).or_insert_with(|| gl.get_uniform_location(program.id, name)).as_ref();
                match is {
                    Is::F(a) => gl.uniform_1_f32(place, *a),
                    Is::F2(a) => gl.uniform_2_f32(place, a[0], a[1]),
                    Is::F3(a) => gl.uniform_3_f32(place, a[0], a[1], a[2]),
                    Is::F4(a) => gl.uniform_4_f32(place, a[0], a[1], a[2], a[3]),
                    Is::I(a) => gl.uniform_1_i32(place, *a),
                    Is::T(unit, id) => {
                        gl.active_texture(glow::TEXTURE0 + unit);
                        gl.bind_texture(glow::TEXTURE_2D, Some(**id));
                        gl.uniform_1_i32(place, *unit as i32);
                    }
                }
            }
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    // -------------------------------------------------------------------- a whole picture

    pub fn begin(&mut self, size: (u32, u32), dt: f32) {
        self.frame += 1;
        self.dt = dt;
        self.now += f64::from(dt);
        self.moving = false;
        if self.size != size || self.stage.is_none() {
            self.size = size;
            let (w, h) = size;
            self.text.clear();
            self.signs.clear();
            self.stage = Some(self.target(w, h));
            (self.last, self.kept, self.gone) = (None, None, None);
            self.near = std::array::from_fn(|_| Some(self.target(w.div_ceil(2), h.div_ceil(2))));
            self.far = std::array::from_fn(|_| Some(self.target(w.div_ceil(8), h.div_ceil(8))));
        } else {
            let last = self.last.take().unwrap_or_else(|| self.target(size.0, size.1));
            self.last = self.stage.replace(last);
        }
        self.onto(self.stage.as_ref().expect("just made"));
        unsafe {
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.clear_color(0., 0., 0., if self.has_film { 0. } else { 1. });
            self.gl.clear(glow::COLOR_BUFFER_BIT);
        }
    }

    /// Onto the screen.
    pub fn end(&mut self) {
        let stage = self.stage.as_ref().expect("begun");
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            self.gl.viewport(0, 0, self.size.0 as i32, self.size.1 as i32);
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.disable(glow::BLEND);
            self.draw_whole(&self.copy, &stage.tex.id, &[]);
            self.gl.enable(glow::BLEND);
        }
        self.text.tidy(self.frame);
        if self.frame % 600 == 0 {
            let now = self.frame;
            self.springs.retain(|_, spring| spring.seen + 600 > now);
        }
    }

    fn draw_whole(&self, program: &Program, from: &glow::Texture, more: &[(&'static str, Is)]) {
        let mut sets = vec![("box", Is::F4([W / 2., H / 2., W / 2., H / 2.])), ("grow", Is::F(0.)), ("tilt", Is::F2([0., 0.])), ("tex", Is::T(0, from))];
        for (name, is) in more {
            sets.push((name, match is { Is::F(a) => Is::F(*a), Is::F2(a) => Is::F2(*a), Is::T(u, t) => Is::T(*u, t), _ => continue }));
        }
        self.draw(program, &sets);
    }

    /// What glass from here on sees: everything drawn until now.
    pub fn look(&mut self) {
        if self.real_glass {
            self.out_of_focus(self.stage.as_ref().expect("begun"));
        }
    }

    /// A little of it into `near`, and a lot into `far`.
    fn out_of_focus(&self, from: &Target) {
        let [Some(a), Some(b)] = &self.near else { return };
        let [Some(c), Some(d), Some(e)] = &self.far else { return };
        let gl = &self.gl;
        let film = self.film.as_ref().filter(|_| self.has_film);
        unsafe {
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
        }
        let pass = |from: &Target, to: &Target, x: f32, y: f32, film: Option<&Tex>| {
            self.onto(to);
            let mut more = vec![("along", Is::F2([x / to.tex.w as f32, y / to.tex.h as f32])), ("has", Is::F(if film.is_some() { 1. } else { 0. }))];
            more.push(("film", Is::T(1, film.map_or(&from.tex.id, |film| &film.id))));
            self.draw_whole(&self.blur, &from.tex.id, &more);
        };
        pass(from, a, 0.46, 0., film);
        pass(a, b, 0., 0.46, None);
        pass(b, c, 0.45, 0.45, None);
        pass(c, d, 1.1, 0., None);
        pass(d, e, 0., 1.1, None);
        unsafe { gl.enable(glow::BLEND) }
        self.onto(self.stage.as_ref().expect("begun"));
    }

    /// Everything drawn until now goes out of focus: 1 is all of the way, and nought is sharp.
    pub fn soften(&mut self, strong: f32) {
        if !self.real_glass || strong < 0.01 {
            return;
        }
        self.look();
        let (all, part) = (rect(0., 0., W, H), rect(0., 1., 1., -1.));
        for (from, much) in [(&self.near[1], strong * 2.), (&self.far[2], strong * 2. - 1.)] {
            if let Some(from) = from.as_ref().filter(|_| much > 0.) {
                self.picture(&from.tex, all, Look { tint: white(much.min(1.)), part, ..Default::default() });
            }
        }
    }

    /// Puts the picture before this one aside, for [`Self::leaving`].
    pub fn keep(&mut self) {
        std::mem::swap(&mut self.last, &mut self.kept);
        if self.real_glass && let Some(kept) = &self.kept {
            self.out_of_focus(kept);
            if self.gone.is_none() {
                self.gone = self.far[2].as_ref().map(|far| self.target(far.tex.w, far.tex.h));
                self.onto(self.stage.as_ref().expect("begun"));
            }
            std::mem::swap(&mut self.far[2], &mut self.gone);
        }
    }

    /// What was put aside: so much of it, how sharp it still is, and how large, seen from this point.
    pub fn leaving(&self, alpha: f32, sharp: f32, times: f32, from: (f32, f32)) {
        let Some(kept) = &self.kept else { return };
        let to = rect(from.0 - from.0 * times, from.1 - from.1 * times, W * times, H * times);
        // (It stands on its head, as everything drawn into a target does.)
        let part = rect(0., 1., 1., -1.);
        if let Some(gone) = self.gone.as_ref().filter(|_| self.real_glass) {
            self.picture(&gone.tex, to, Look { tint: white(alpha), part, ..Default::default() });
            self.picture(&kept.tex, to, Look { tint: white(alpha * sharp), part, ..Default::default() });
        } else {
            self.picture(&kept.tex, to, Look { tint: white(alpha), part, ..Default::default() });
        }
    }

    /// Only inside this, until the next one.
    pub fn clip(&self, to: Option<Rect>) {
        unsafe {
            match to {
                Some(to) => {
                    let k = self.size.0 as f32 / W;
                    let (x, y) = ((to.x * k).round() as i32, ((H - to.y - to.h) * k).round() as i32);
                    self.gl.enable(glow::SCISSOR_TEST);
                    self.gl.scissor(x, y, (to.w * k).round().max(0.) as i32, (to.h * k).round().max(0.) as i32);
                }
                None => self.gl.disable(glow::SCISSOR_TEST),
            }
        }
    }

    // -------------------------------------------------------------------- pieces

    pub fn picture(&self, tex: &Tex, to: Rect, look: Look) {
        if look.tint[3] < 0.004 || !to.times(1.3).seen() {
            return;
        }
        let part = look.part;
        self.draw(&self.picture, &[
            ("box", Is::F4(to.middle())),
            ("grow", Is::F(rim(look.radius))),
            ("tilt", Is::F2([look.tilt.0, look.tilt.1])),
            ("tex", Is::T(0, &tex.id)),
            ("tint", Is::F4(look.tint)),
            ("part", Is::F4([part.x, part.y, part.w, part.h])),
            ("r", Is::F(look.radius.min(to.w.min(to.h) / 2.))),
            ("shine", Is::F(look.shine)),
            ("gleam", Is::F2([0.3 + look.tilt.0 * 1.6, 0.02 + look.tilt.1 * 1.6])),
            ("dim", Is::F(look.dim)),
            ("blur", Is::F(look.soft)),
        ]);
    }

    /// Filled to the edges, cut where it is too long.
    pub fn cover(tex: &Tex, to: Rect) -> Rect {
        let (is, wanted) = (tex.w as f32 / tex.h as f32, to.w / to.h);
        if is > wanted {
            let w = wanted / is;
            rect((1. - w) / 2., 0., w, 1.)
        } else {
            let h = is / wanted;
            rect(0., (1. - h) * 0.4, 1., h)
        }
    }

    pub fn rect(&self, to: Rect, radius: f32, color: Color) {
        self.gradient(to, radius, color, color, (0., 1.));
    }

    /// `way`: (0, 1) down, (0, -1) up, (1, 0) to the right.
    pub fn gradient(&self, to: Rect, radius: f32, from: Color, into: Color, way: (f32, f32)) {
        if from[3].max(into[3]) < 0.004 || !to.seen() {
            return;
        }
        self.draw(&self.plain, &[
            ("box", Is::F4(to.middle())),
            ("grow", Is::F(rim(radius))),
            ("tilt", Is::F2([0., 0.])),
            ("tint", Is::F4(from)),
            ("tint2", Is::F4(into)),
            ("way", Is::F2([way.0, way.1])),
            ("r", Is::F(radius.min(to.w.min(to.h) / 2.))),
        ]);
    }

    /// The same with a tilt, for what lies on a tilted card.
    pub fn tilted_rect(&self, to: Rect, radius: f32, color: Color, tilt: (f32, f32)) {
        self.draw(&self.plain, &[
            ("box", Is::F4(to.middle())),
            ("grow", Is::F(rim(radius))),
            ("tilt", Is::F2([tilt.0, tilt.1])),
            ("tint", Is::F4(color)),
            ("tint2", Is::F4(color)),
            ("way", Is::F2([0., 1.])),
            ("r", Is::F(radius.min(to.w.min(to.h) / 2.))),
        ]);
    }

    pub fn shadow(&self, of: Rect, radius: f32, wide: f32, strong: f32) {
        self.glow(of, radius, wide, black(strong));
    }

    /// A shadow of light: all of `of` in one colour, and around it less and less.
    pub fn glow(&self, of: Rect, radius: f32, wide: f32, color: Color) {
        let strong = color[3];
        if strong < 0.01 {
            return;
        }
        self.draw(&self.shadow, &[
            ("box", Is::F4(of.middle())),
            ("grow", Is::F(wide)),
            ("tilt", Is::F2([0., 0.])),
            ("r", Is::F(radius.min(of.w.min(of.h) / 2.))),
            ("wide", Is::F(wide)),
            ("strong", Is::F(strong)),
            ("ink", Is::F3([color[0], color[1], color[2]])),
        ]);
    }

    /// The whole screen darker, but for one card.
    pub fn dim_around(&self, card: Rect, radius: f32, strong: f32) {
        if strong < 0.01 {
            return;
        }
        self.draw(&self.around, &[
            ("box", Is::F4(rect(0., 0., W, H).middle())),
            ("grow", Is::F(0.)),
            ("tilt", Is::F2([0., 0.])),
            ("card", Is::F4(card.middle())),
            ("r", Is::F(radius.min(card.w.min(card.h) / 2.))),
            ("strong", Is::F(strong)),
        ]);
    }

    pub fn glass(&self, to: Rect, glass: Glass) {
        if glass.alpha < 0.01 || to.w < 1. || to.h < 1. {
            return;
        }
        let radius = glass.radius.min(to.w.min(to.h) / 2.);
        let ([_, Some(near)], [_, _, Some(far)]) = (&self.near, &self.far) else { return };
        if !self.real_glass {
            self.shadow(to, radius, 40., 0.25 * glass.alpha);
            self.rect(to, radius, if glass.menu { [0.14, 0.14, 0.16, 0.93 * glass.alpha] } else { [0.24, 0.24, 0.27, 0.62 * glass.alpha] });
            self.rect(to, radius, fade(glass.cover, glass.alpha));
            return;
        }
        self.draw(&self.glass, &[
            ("box", Is::F4(to.middle())),
            ("grow", Is::F(56.)),
            ("tilt", Is::F2([0., 0.])),
            ("near_", Is::T(0, &near.tex.id)),
            ("far_", Is::T(1, &far.tex.id)),
            ("cover", Is::F4(glass.cover)),
            ("r", Is::F(radius)),
            ("menu", Is::F(if glass.menu { 1. } else { 0. })),
            ("s", Is::F(glass.scale)),
            ("alpha", Is::F(glass.alpha)),
            ("clear", Is::F(glass.clear)),
            ("res", Is::F(self.size.0 as f32 / W)),
        ]);
    }

    /// The knob of a slider, as in Apple's film of it: white at rest, and clear glass while it is held (`clear` from 0 to 1),
    /// with the line's own colour (`dye`) in its rim. What is behind it is seen since [`Self::look`].
    pub fn knob(&self, to: Rect, clear: f32, dye: Color, alpha: f32) {
        if alpha < 0.01 {
            return;
        }
        self.shadow(to.moved(0., 3.), f32::MAX, 22., 0.30 * alpha);
        if clear > 0.01
            && let [_, Some(near)] = &self.near
            && self.real_glass
        {
            let knob = self.knob.get_or_init(|| program(&self.gl, &shaders::knob()));
            self.draw(knob, &[
                ("box", Is::F4(to.middle())),
                ("grow", Is::F(2.)),
                ("tilt", Is::F2([0., 0.])),
                ("near_", Is::T(0, &near.tex.id)),
                ("dye", Is::F4(dye)),
                ("alpha", Is::F(alpha)),
                ("res", Is::F(self.size.0 as f32 / W)),
            ]);
        }
        self.rect(to, f32::MAX, white(alpha * if self.real_glass { 1. - clear.clamp(0., 1.) } else { 1. - 0.25 * clear.clamp(0., 1.) }));
    }

    /// Slowly flowing light over the whole screen. `when`: how far round (0 to 1), `at`: where it is brightest.
    pub fn room(&mut self, colors: &[[f32; 3]; 4], when: f32, at: f32, alpha: f32) {
        if alpha < 0.004 {
            return;
        }
        let low = self.low.take().unwrap_or_else(|| self.target(160, 90));
        self.onto(&low);
        unsafe { self.gl.disable(glow::BLEND) }
        let whole = || [("box", Is::F4([W / 2., H / 2., W / 2., H / 2.])), ("grow", Is::F(0.)), ("tilt", Is::F2([0., 0.]))];
        let [a, b, c, d] = *colors;
        let room = self.room.get_or_init(|| program(&self.gl, &shaders::room()));
        self.draw(room, &whole().into_iter().chain([("a", Is::F3(a)), ("b", Is::F3(b)), ("c", Is::F3(c)), ("d", Is::F3(d)), ("when", Is::F2([when, at]))]).collect::<Vec<_>>());
        unsafe { self.gl.enable(glow::BLEND) }
        self.onto(self.stage.as_ref().expect("begun"));
        let spread = self.spread.get_or_init(|| program(&self.gl, &shaders::spread()));
        self.draw(spread, &whole().into_iter().chain([("tex", Is::T(0, &low.tex.id)), ("alpha", Is::F(alpha))]).collect::<Vec<_>>());
        self.low = Some(low);
    }

    /// Clear glass over a picture: only its light, from `light`, so strong, and how dark what is below it gets.
    pub fn lens(&self, to: Rect, radius: f32, light: (f32, f32), strong: f32, shade: f32, tilt: (f32, f32), alpha: f32) {
        if alpha < 0.004 {
            return;
        }
        let lens = self.lens.get_or_init(|| program(&self.gl, &shaders::lens()));
        self.draw(lens, &[
            ("box", Is::F4(to.middle())),
            ("grow", Is::F(rim(radius))),
            ("tilt", Is::F2([tilt.0, tilt.1])),
            ("r", Is::F(radius)),
            ("light", Is::F4([light.0, light.1, strong, shade])),
            ("alpha", Is::F(alpha)),
        ]);
    }

    /// The field a PIN is typed in (300 × 336, `k` times as large), `open` so far into its keys.
    pub fn drops(&self, x: f32, y: f32, k: f32, open: f32, gulp: f32, wrong: f32, alpha: f32) {
        if alpha < 0.004 {
            return;
        }
        let to = rect(x, y, 300. * k, 336. * k);
        let [_, Some(near)] = &self.near else { return };
        if !self.real_glass {
            self.rect(rect(x + 66. * k, y, 168. * k, 40. * k), 20. * k, [0.24 + 0.4 * wrong, 0.24, 0.27, 0.62 * alpha]);
            for i in 0..10 {
                let (c, r) = if i == 9 { (1, 3) } else { (i % 3, i / 3) };
                let (cx, cy, half) = (x + (79. + 71. * c as f32) * k, y + (92. + 69. * r as f32) * k, 28. * k);
                self.rect(rect(cx - half, cy - half, 2. * half, 2. * half), half, [0.24, 0.24, 0.27, 0.62 * alpha * open.clamp(0., 1.)]);
            }
            return;
        }
        let drops = self.drops.get_or_init(|| program(&self.gl, &shaders::drops()));
        self.draw(drops, &[
            ("box", Is::F4(to.middle())),
            ("grow", Is::F(30.)),
            ("tilt", Is::F2([0., 0.])),
            ("near_", Is::T(0, &near.tex.id)),
            ("a", Is::F4([open, gulp, wrong, 0.])),
            ("k_", Is::F(k)),
            ("alpha", Is::F(alpha)),
            ("res", Is::F(self.size.0 as f32 / W)),
        ]);
    }

    /// A drawn landscape, kept as a picture.
    pub fn landscape(&self, w: u32, h: u32, land: &Landscape, t: f32) -> Tex {
        let target = self.target(w, h);
        self.onto(&target);
        unsafe {
            self.gl.disable(glow::BLEND);
            self.gl.disable(glow::SCISSOR_TEST);
        }
        self.draw(&self.scene, &[
            ("box", Is::F4([W / 2., H / 2., W / 2., H / 2.])),
            ("grow", Is::F(0.)),
            ("tilt", Is::F2([0., 0.])),
            ("sky", Is::F3(land.sky)),
            ("hor", Is::F3(land.horizon)),
            ("near", Is::F3(land.near)),
            ("sun", Is::F2(land.sun)),
            ("seed", Is::F(land.seed)),
            ("t", Is::F(t)),
            ("kind", Is::I(land.kind)),
        ]);
        unsafe {
            self.gl.enable(glow::BLEND);
            if let Some(stage) = &self.stage {
                self.onto(stage);
            }
            self.gl.delete_framebuffer(target.buffer);
        }
        // (It stands on its head, as everything drawn into a target does.)
        target.tex
    }

    /// Draws a [`Self::landscape`], the right way up.
    pub fn land(&self, tex: &Tex, to: Rect, look: Look) {
        self.picture(tex, to, Look { part: rect(0., 1., 1., -1.), ..look });
    }

    // -------------------------------------------------------------------- words

    /// `y` is the middle of the (first) line. Returns how wide it is.
    pub fn text(&mut self, words: &str, x: f32, y: f32, font: Font) -> f32 {
        self.text_at(words, x, y, font, 1., (0., 0.), (x, y))
    }

    /// Scaled without being drawn anew, for things that grow for a moment; tilted with the card around `middle`.
    pub fn text_at(&mut self, words: &str, x: f32, y: f32, font: Font, k: f32, tilt: (f32, f32), middle: (f32, f32)) -> f32 {
        if words.is_empty() || font.color[3] < 0.004 {
            return 0.;
        }
        let res = self.size.0 as f32 / W;
        let gl = self.gl.clone();
        let Some(word) = self.text.get(words, font, res, self.frame, |w, h, bytes| upload(&gl, w, h, bytes, false)) else { return 0. };
        let (w, h) = (word.tex.w as f32 / res * k, word.tex.h as f32 / res * k);
        let (wide, pad, line, id) = (word.wide / res * k, word.pad, word.middle, word.tex.id);
        let left = x - wide * font.align - pad / res * k;
        let top = y - line / res * k;
        // On whole points of the screen where nothing moves: sharper.
        let snap = |v: f32| if k == 1. && tilt == (0., 0.) { (v * res).round() / res } else { v };
        let to = rect(snap(left), snap(top), w, h);
        if to.seen() {
            let mut at = to.middle();
            let mut lean = tilt;
            if tilt != (0., 0.) {
                // Around the card's middle, not its own.
                let (ox, oy) = (at[0] - middle.0, at[1] - middle.1);
                let deep = 1. + (ox * tilt.0 + oy * tilt.1) * 0.0011;
                at = [middle.0 + ox / deep, middle.1 + oy / deep, at[2] / deep, at[3] / deep];
                lean = (tilt.0 / deep, tilt.1 / deep);
            }
            self.draw(&self.words, &[
                ("box", Is::F4(at)),
                ("grow", Is::F(0.)),
                ("tilt", Is::F2([lean.0, lean.1])),
                ("tex", Is::T(0, &id)),
                ("tint", Is::F4(font.color)),
            ]);
        }
        wide
    }

    pub fn wide(&mut self, words: &str, font: Font) -> f32 {
        self.text(words, 0., -4000., font)
    }

    pub fn lines(&mut self, words: &str, font: Font) -> usize {
        self.text.count(words, font, self.size.0 as f32 / W)
    }

    /// A sign that changes its size all the time: one large picture of it, drawn as large as needed.
    pub fn large_sign(&mut self, name: &'static str, x: f32, y: f32, size: f32, color: Color) {
        if color[3] < 0.004 {
            return;
        }
        if !self.signs.contains_key(&(name, 512)) {
            let tex = self.upload(512, 512, &crate::signs::draw(name, 512), true);
            self.signs.insert((name, 512), tex);
        }
        let Some(tex) = self.signs.get(&(name, 512)) else { return };
        self.draw(&self.words, &[
            ("box", Is::F4([x, y, size / 2., size / 2.])),
            ("grow", Is::F(0.)),
            ("tilt", Is::F2([0., 0.])),
            ("tex", Is::T(0, &tex.id)),
            ("tint", Is::F4(color)),
        ]);
    }

    /// A small drawn sign, in the middle of `x`, `y`.
    pub fn sign(&mut self, name: &'static str, x: f32, y: f32, size: f32, color: Color) {
        if color[3] < 0.004 {
            return;
        }
        let res = self.size.0 as f32 / W;
        let px = (size * res).round().max(4.) as u32;
        if !self.signs.contains_key(&(name, px)) {
            let bytes = crate::signs::draw(name, px);
            let tex = self.upload(px, px, &bytes, false);
            self.signs.insert((name, px), tex);
        }
        let Some(tex) = self.signs.get(&(name, px)) else { return };
        self.draw(&self.words, &[
            ("box", Is::F4([(x * res).round() / res, (y * res).round() / res, px as f32 / res / 2., px as f32 / res / 2.])),
            ("grow", Is::F(0.)),
            ("tilt", Is::F2([0., 0.])),
            ("tex", Is::T(0, &tex.id)),
            ("tint", Is::F4(color)),
        ]);
    }

    // -------------------------------------------------------------------- motion

    /// Glides to `to` and stops there, without swinging past it. Starts where it is.
    pub fn glide(&mut self, name: &'static str, which: usize, to: f32, quick: f32) -> f32 {
        self.spring(name, which, to, quick, 1.)
    }

    /// `quick`: how many times a second it would swing; `calm`: 1 doesn't swing past, 0.7 a little.
    pub fn spring(&mut self, name: &'static str, which: usize, to: f32, quick: f32, calm: f32) -> f32 {
        let (still, frame, dt) = (self.still, self.frame, self.dt);
        let spring = self.springs.entry((name, which)).or_insert(Spring { at: to, speed: 0., seen: frame });
        // (Not seen for a while: it was somewhere else, on another page.)
        if still || spring.seen + 40 < frame {
            *spring = Spring { at: to, speed: 0., seen: frame };
            return to;
        }
        spring.seen = frame;
        let w = quick * std::f32::consts::TAU;
        let steps = (dt / 0.004).ceil().max(1.);
        let step = dt / steps;
        for _ in 0..steps as u32 {
            let pull = -w * w * (spring.at - to) - 2. * calm * w * spring.speed;
            spring.speed += pull * step;
            spring.at += spring.speed * step;
        }
        let size = to.abs().max(1.);
        if (spring.at - to).abs() < 0.0008 * size && spring.speed.abs() < 0.01 * size {
            spring.at = to;
            spring.speed = 0.;
        } else {
            self.moving = true;
        }
        spring.at
    }

    /// Puts it somewhere, to glide away from there.
    pub fn put(&mut self, name: &'static str, which: usize, at: f32) {
        self.springs.insert((name, which), Spring { at, speed: 0., seen: self.frame });
    }

    /// A push: it leaves and comes back.
    pub fn push(&mut self, name: &'static str, which: usize, speed: f32) {
        let frame = self.frame;
        self.springs.entry((name, which)).or_insert(Spring { at: 0., speed: 0., seen: frame }).speed += speed;
    }

    /// The pixels of what was drawn last, upright.
    pub fn shot(&self) -> (u32, u32, Vec<u8>) {
        let stage = self.stage.as_ref().expect("something was drawn");
        let (w, h) = (stage.tex.w, stage.tex.h);
        let mut bytes = vec![0; (w * h * 4) as usize];
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(stage.buffer));
            self.gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut bytes)));
        }
        let row = (w * 4) as usize;
        let upright = bytes.chunks(row).rev().flatten().copied().collect();
        (w, h, upright)
    }
}

pub struct Landscape {
    pub kind: i32,
    pub sky: [f32; 3],
    pub horizon: [f32; 3],
    pub near: [f32; 3],
    pub sun: [f32; 2],
    pub seed: f32,
}
