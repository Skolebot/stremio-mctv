//! Light beside the film: where the screen is black round it, its colours go on, soft and dim.
//!
//! The film is made very small, which follows it with a little delay, that is softened, and it's
//! drawn into the bars only. It's added to what's there, so subtitles down there stay readable.
//! Many films have their bars in the picture itself: once a quarter of a second its rows are
//! looked at, and bars that stay the same for a while count as bars too.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use glow::HasContext;

/// The small picture's size.
const SMALL: (i32, i32) = (80, 45);
/// How slowly the light follows the film, and comes and goes (seconds).
const FOLLOWS: f32 = 0.28;
const COMES: f32 = 0.5;
/// The film's rows are looked at this often, and have to agree this many times.
const LOOKS: Duration = Duration::from_millis(250);
const AGREE: u32 = 10;
/// How many spots across each row.
const ACROSS: i32 = 8;

/// What it should be like now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AmbientLight {
    /// 0: none.
    pub strength: f32,
    /// The film's shape, width by height; 0 if it isn't known or fills the window anyway.
    pub aspect: f32,
}

impl AmbientLight {
    fn goal(self) -> f32 {
        if self.aspect > 0.0 {
            self.strength.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Where something is, in pixels: from the left, from the top, width, height.
type Area = [i32; 4];

/// Where the film is in a window of this size, whole and in its middle.
fn film_in(width: i32, height: i32, aspect: f32) -> Area {
    let (w, h) = (width as f32, height as f32);
    if !aspect.is_finite() || aspect <= 0.05 || width <= 0 || height <= 0 {
        return [0, 0, width, height];
    }
    let (fw, fh) = if aspect > w / h {
        (w, w / aspect)
    } else {
        (h * aspect, h)
    };
    let (fw, fh) = (
        (fw.round() as i32).clamp(1, width),
        (fh.round() as i32).clamp(1, height),
    );
    [(width - fw) / 2, (height - fh) / 2, fw, fh]
}

/// What's beside it: up to four areas, none of them empty.
fn beside(width: i32, height: i32, film: Area) -> impl Iterator<Item = Area> {
    let [x, y, w, h] = film;
    [
        [0, 0, width, y],
        [0, y + h, width, height - y - h],
        [0, y, x, h],
        [x + w, y, width - x - w, h],
    ]
    .into_iter()
    .filter(|a| a[2] > 0 && a[3] > 0)
}

/// Bars that are part of the film, above and below alike.
#[derive(Debug, Default)]
struct Baked {
    /// How much of its height each of them has.
    share: f32,
    maybe: u32,
    times: u32,
}

impl Baked {
    /// `rows`: the brightest there is in each row of the film, from the top.
    fn look(&mut self, rows: &[u8]) {
        const BLACK: u8 = 3;
        const SEEN: u8 = 14;
        let n = rows.len();
        if n < 100 {
            return;
        }
        // Something shows in the upper one (below there may be subtitles): it's none.
        let now = (self.share * n as f32) as usize;
        if self.share > 0.0 && rows[..now.saturating_sub(3)].iter().any(|r| *r > SEEN) {
            *self = Self::default();
            return;
        }
        let top = rows.iter().take_while(|r| **r <= BLACK).count();
        // A clear edge, and room for a film between them. (Else it's a dark scene.)
        let clear = rows[top.min(n - 1)..(top + 6).min(n)].iter().any(|r| *r > SEEN);
        if !clear || top * 100 < n * 3 || top * 100 > n * 30 {
            return;
        }
        let below = rows.iter().rev().take(top.saturating_sub(4)).filter(|r| **r <= BLACK).count();
        if below * 10 < top.saturating_sub(4) * 9 {
            return;
        }
        if self.maybe.abs_diff(top as u32) <= 2 {
            self.times += 1;
        } else {
            (self.maybe, self.times) = (top as u32, 1);
        }
        if self.times >= AGREE {
            self.share = top as f32 / n as f32;
        }
    }

    fn within(&self, [x, y, w, h]: Area) -> Area {
        let bar = (self.share * h as f32).ceil() as i32;
        [x, y + bar, w, h - 2 * bar]
    }
}

struct Program {
    is: glow::NativeProgram,
    picture: Option<glow::NativeUniformLocation>,
}

impl Program {
    fn new(gl: &glow::Context, fragment: &str) -> Result<Self, String> {
        // SAFETY: made and used in Slint's current context; what's made on the way is deleted.
        unsafe {
            let is = gl.create_program()?;
            let mut parts = Vec::new();
            let mut wrong = None;
            for (kind, source) in [
                (glow::VERTEX_SHADER, include_str!("ambient/whole.vert")),
                (glow::FRAGMENT_SHADER, fragment),
            ] {
                match gl.create_shader(kind) {
                    Ok(shader) => {
                        gl.shader_source(shader, source);
                        gl.compile_shader(shader);
                        if !gl.get_shader_compile_status(shader) {
                            wrong = Some(gl.get_shader_info_log(shader));
                        }
                        gl.attach_shader(is, shader);
                        parts.push(shader);
                    }
                    Err(error) => wrong = Some(error),
                }
            }
            if wrong.is_none() {
                gl.bind_frag_data_location(is, 0, "color");
                gl.link_program(is);
                if !gl.get_program_link_status(is) {
                    wrong = Some(gl.get_program_info_log(is));
                }
            }
            for shader in parts {
                gl.detach_shader(is, shader);
                gl.delete_shader(shader);
            }
            if let Some(wrong) = wrong {
                gl.delete_program(is);
                return Err(wrong);
            }
            let picture = gl.get_uniform_location(is, "picture");
            Ok(Self { is, picture })
        }
    }
}

struct Sheet {
    texture: glow::NativeTexture,
    framebuffer: glow::NativeFramebuffer,
    size: (i32, i32),
}

impl Sheet {
    /// `fine`: with more steps than a screen has, for what changes slowly.
    fn new(gl: &glow::Context, size: (i32, i32), fine: bool) -> Result<Self, String> {
        // SAFETY: as above.
        unsafe {
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (what, how) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, what, how as i32);
            }
            let (inner, kind) = if fine {
                (glow::RGBA16F, glow::HALF_FLOAT)
            } else {
                (glow::RGBA8, glow::UNSIGNED_BYTE)
            };
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                inner as i32,
                size.0,
                size.1,
                0,
                glow::RGBA,
                kind,
                glow::PixelUnpackData::Slice(None),
            );
            let framebuffer = match gl.create_framebuffer() {
                Ok(framebuffer) => framebuffer,
                Err(error) => {
                    gl.delete_texture(texture);
                    return Err(error);
                }
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            let sheet = Self {
                texture,
                framebuffer,
                size,
            };
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                sheet.delete(gl);
                return Err("a small picture can't be drawn on".to_owned());
            }
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            Ok(sheet)
        }
    }

    unsafe fn delete(&self, gl: &glow::Context) {
        // SAFETY: the caller has the context current, and doesn't use it any more.
        unsafe {
            gl.delete_framebuffer(self.framebuffer);
            gl.delete_texture(self.texture);
        }
    }
}

/// The film's rows, on their way from the graphics card.
struct Rows {
    sheet: Sheet,
    buffer: glow::NativeBuffer,
    asked: bool,
    at: Instant,
}

/// Everything it needs on the graphics card.
pub(crate) struct Ambient {
    gl: Rc<glow::Context>,
    vertices: glow::NativeVertexArray,
    shrink: Program,
    soften: Program,
    glow: Program,
    /// The small film as it follows, half softened, softened.
    small: [Sheet; 3],
    rows: Option<Rows>,
    baked: Baked,
    shown: f32,
    last: Instant,
    aspect: f32,
}

impl Ambient {
    pub(crate) fn new(gl: Rc<glow::Context>) -> Result<Self, String> {
        let shrink = Program::new(&gl, include_str!("ambient/shrink.frag"))?;
        let soften = Program::new(&gl, include_str!("ambient/soften.frag"))?;
        let glow = Program::new(&gl, include_str!("ambient/glow.frag"))?;
        let small = [
            Sheet::new(&gl, SMALL, true)?,
            Sheet::new(&gl, SMALL, true)?,
            Sheet::new(&gl, SMALL, true)?,
        ];
        // SAFETY: made in the current context.
        let vertices = unsafe { gl.create_vertex_array() }?;
        Ok(Self {
            gl,
            vertices,
            shrink,
            soften,
            glow,
            small,
            rows: None,
            baked: Baked::default(),
            shown: 0.0,
            last: Instant::now(),
            aspect: 0.0,
        })
    }

    /// There's light, or some on its way.
    pub(crate) fn lit(&self) -> bool {
        self.shown > 0.0
    }

    /// It isn't yet as bright as it should be: a film that stands still has to be drawn some more.
    pub(crate) fn on_its_way(&self, wish: AmbientLight) -> bool {
        self.shown != wish.goal()
    }

    fn whole(&self, program: &Program, texture: glow::NativeTexture, sheet: Option<&Sheet>) {
        // SAFETY: objects of this context; the state is put back by the caller's guard.
        unsafe {
            if let Some(sheet) = sheet {
                self.gl
                    .bind_framebuffer(glow::FRAMEBUFFER, Some(sheet.framebuffer));
                self.gl.viewport(0, 0, sheet.size.0, sheet.size.1);
            }
            self.gl.use_program(Some(program.is));
            self.gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            self.gl.uniform_1_i32(program.picture.as_ref(), 0);
        }
    }

    fn set(&self, program: &Program, name: &str, value: &[f32]) {
        // SAFETY: the program is in use.
        unsafe {
            let place = self.gl.get_uniform_location(program.is, name);
            match value {
                [a] => self.gl.uniform_1_f32(place.as_ref(), *a),
                [a, b] => self.gl.uniform_2_f32(place.as_ref(), *a, *b),
                [a, b, c, d] => self.gl.uniform_4_f32(place.as_ref(), *a, *b, *c, *d),
                _ => {}
            }
        }
    }

    /// Draws a part of `picture` small on `sheet`.
    fn shrunk(&self, picture: glow::NativeTexture, (w, h): (f32, f32), part: Area, sheet: &Sheet, mixed: f32) {
        let part = [part[0] as f32 / w, part[1] as f32 / h, part[2] as f32 / w, part[3] as f32 / h];
        self.whole(&self.shrink, picture, Some(sheet));
        self.set(&self.shrink, "part", &part);
        self.set(&self.shrink, "cell", &[part[2] / sheet.size.0 as f32, part[3] / sheet.size.1 as f32]);
        self.set(&self.shrink, "mixed", &[mixed]);
        // SAFETY: as above.
        unsafe { self.gl.draw_arrays(glow::TRIANGLES, 0, 3) };
    }

    /// Asks for the film's rows, or reads those asked for last time. (They're long there by then: nothing waits.)
    fn look(&mut self, picture: glow::NativeTexture, size: (f32, f32), film: Area) -> Result<(), String> {
        let high = film[3].clamp(100, 2160);
        if self.rows.as_ref().is_some_and(|r| r.sheet.size.1 != high)
            && let Some(old) = self.rows.take()
        {
            // SAFETY: not used any more.
            unsafe {
                old.sheet.delete(&self.gl);
                self.gl.delete_buffer(old.buffer);
            }
        }
        if self.rows.is_none() {
            let sheet = Sheet::new(&self.gl, (ACROSS, high), false)?;
            // SAFETY: made in the current context.
            let buffer = unsafe {
                let buffer = self.gl.create_buffer()?;
                self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(buffer));
                self.gl
                    .buffer_data_size(glow::PIXEL_PACK_BUFFER, ACROSS * high * 4, glow::STREAM_READ);
                self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
                buffer
            };
            self.rows = Some(Rows {
                sheet,
                buffer,
                asked: false,
                at: Instant::now() - LOOKS,
            });
        }
        let Some(rows) = &mut self.rows else {
            return Ok(());
        };
        if rows.at.elapsed() < LOOKS {
            return Ok(());
        }
        rows.at = Instant::now();
        if std::mem::replace(&mut rows.asked, true) {
            let mut px = vec![0u8; (ACROSS * high * 4) as usize];
            // SAFETY: as long as the buffer is.
            unsafe {
                self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(rows.buffer));
                self.gl
                    .get_buffer_sub_data(glow::PIXEL_PACK_BUFFER, 0, &mut px);
                self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            }
            let brightest: Vec<u8> = px
                .chunks_exact(ACROSS as usize * 4)
                .map(|row| row.chunks_exact(4).flat_map(|p| &p[..3]).copied().max().unwrap_or(0))
                .collect();
            let before = self.baked.share;
            self.baked.look(&brightest);
            if self.baked.share > before {
                // Bars nobody had seen yet: it comes in anew, instead of being there at once.
                self.shown = 0.0;
            }
        }
        let Some(rows) = &self.rows else {
            return Ok(());
        };
        self.shrunk(picture, size, film, &rows.sheet, 1.0);
        // SAFETY: into the bound buffer, which has just that size.
        unsafe {
            self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(rows.buffer));
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            self.gl.read_pixels(
                0,
                0,
                ACROSS,
                high,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::BufferOffset(0),
            );
            self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        }
        Ok(())
    }

    /// Lights what's beside the film in `picture`, which `framebuffer` draws on. The caller has put the state in
    /// order, and puts back what was there.
    pub(crate) fn draw(
        &mut self,
        picture: glow::NativeTexture,
        framebuffer: glow::NativeFramebuffer,
        (width, height): (i32, i32),
        wish: AmbientLight,
    ) -> Result<(), String> {
        let dt = self.last.elapsed().as_secs_f32().min(1.0);
        self.last = Instant::now();
        let goal = wish.goal();
        self.shown += (goal - self.shown) * (1.0 - (-dt / COMES).exp());
        if (goal - self.shown).abs() < 0.004 {
            self.shown = goal;
        }
        if self.shown <= 0.0 {
            return Ok(());
        }
        if wish.aspect > 0.0 && wish.aspect != self.aspect {
            self.aspect = wish.aspect;
            self.baked = Baked::default();
        }
        let size = (width as f32, height as f32);
        let film = film_in(width, height, self.aspect);

        // SAFETY: Slint keeps the context current; the caller's guard puts everything back.
        unsafe {
            self.gl.bind_vertex_array(Some(self.vertices));
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.disable(glow::FRAMEBUFFER_SRGB);
            self.gl.blend_equation(glow::FUNC_ADD);
        }
        self.look(picture, size, film)?;
        let film = self.baked.within(film);
        if beside(width, height, film).next().is_none() {
            return Ok(());
        }

        // The small one follows the film.
        // SAFETY: as above.
        unsafe {
            self.gl.enable(glow::BLEND);
            self.gl
                .blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
        }
        self.shrunk(picture, size, film, &self.small[0], 1.0 - (-dt / FOLLOWS).exp());
        // SAFETY: as above.
        unsafe { self.gl.disable(glow::BLEND) };
        for (from, to, along) in [
            (0, 1, [1.0 / SMALL.0 as f32, 0.0]),
            (1, 2, [0.0, 1.0 / SMALL.1 as f32]),
        ] {
            self.whole(&self.soften, self.small[from].texture, Some(&self.small[to]));
            self.set(&self.soften, "along", &along);
            // SAFETY: as above.
            unsafe { self.gl.draw_arrays(glow::TRIANGLES, 0, 3) };
        }

        // Into the bars, over what's there without taking anything away.
        self.whole(&self.glow, self.small[2].texture, None);
        let (w, h) = size;
        self.set(
            &self.glow,
            "film",
            &[film[0] as f32 / w, film[1] as f32 / h, film[2] as f32 / w, film[3] as f32 / h],
        );
        self.set(&self.glow, "light", &[self.shown]);
        // SAFETY: as above.
        unsafe {
            self.gl
                .bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            self.gl.viewport(0, 0, width, height);
            self.gl.enable(glow::BLEND);
            self.gl.blend_func(glow::ONE_MINUS_DST_COLOR, glow::ONE);
            self.gl.enable(glow::SCISSOR_TEST);
            for [x, y, w, h] in beside(width, height, film) {
                self.gl.scissor(x, y, w, h);
                self.gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.disable(glow::BLEND);
        }
        Ok(())
    }
}

impl Drop for Ambient {
    fn drop(&mut self) {
        // SAFETY: dropped with the render context, while Slint's context is current.
        unsafe {
            for program in [&self.shrink, &self.soften, &self.glow] {
                self.gl.delete_program(program.is);
            }
            for sheet in &self.small {
                sheet.delete(&self.gl);
            }
            if let Some(rows) = &self.rows {
                rows.sheet.delete(&self.gl);
                self.gl.delete_buffer(rows.buffer);
            }
            self.gl.delete_vertex_array(self.vertices);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_film_and_what_is_beside_it() {
        // A 16:9 film on a 16:10 screen, a wide one, and an old one with bars left and right.
        assert_eq!(film_in(2560, 1600, 16.0 / 9.0), [0, 80, 2560, 1440]);
        assert_eq!(film_in(2560, 1600, 2.4), [0, 266, 2560, 1067]);
        let old = film_in(2560, 1600, 4.0 / 3.0);
        assert_eq!(old, [213, 0, 2133, 1600]);
        assert_eq!(beside(2560, 1600, old).collect::<Vec<_>>(), [[0, 0, 213, 1600], [2346, 0, 214, 1600]]);
        assert_eq!(beside(2560, 1600, film_in(2560, 1600, 1.6)).count(), 0);
        assert_eq!(film_in(2560, 1600, f32::NAN), [0, 0, 2560, 1600]);
    }

    #[test]
    fn bars_in_the_film_are_found_and_let_go() {
        let film = |bar: usize, light: u8| -> Vec<u8> { (0..1000).map(|y| if y < bar || y >= 1000 - bar { 1 } else { light }).collect() };
        let mut b = Baked::default();
        for _ in 0..AGREE - 1 {
            b.look(&film(130, 90));
        }
        assert_eq!(b.share, 0.0);
        b.look(&film(130, 90));
        assert!((b.share - 0.13).abs() < 1e-6);
        assert_eq!(b.within([0, 80, 2560, 1000]), [0, 210, 2560, 740]);
        // Subtitles below, and a dark scene, change nothing.
        let mut with_words = film(130, 90);
        with_words[930..960].fill(240);
        b.look(&with_words);
        b.look(&film(130, 2));
        assert!(b.share > 0.0);
        // The picture opens up, as some do for a few scenes.
        b.look(&film(0, 90));
        assert_eq!(b.share, 0.0);
        // No bars: a film that's only dark at the top, and one that's black.
        let mut d = Baked::default();
        for _ in 0..40 {
            d.look(&(0..1000).map(|y| if y < 200 { 0 } else { 80 }).collect::<Vec<u8>>());
            d.look(&vec![0; 1000]);
        }
        assert_eq!(d.share, 0.0);
    }
}
