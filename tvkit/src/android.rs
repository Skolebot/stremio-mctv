//! The way in on Android: the window, the remote, and a thin line to the Java side.

// Android only gives an app the graphics library that it names.
#[link(name = "EGL")]
unsafe extern "C" {}

use crate::{App, Gfx, Press, idle, run::on_wake, work};
use android_activity::{
    AndroidApp, InputStatus, MainEvent, PollEvent,
    input::{InputEvent, KeyAction, Keycode},
};
use jni::{
    JavaVM,
    objects::{JObject, JValue},
};
use khronos_egl as egl;
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

pub use android_activity;
pub use jni;

static TELL: OnceLock<Box<dyn Fn(&str) + Send + Sync>> = OnceLock::new();

/// Says something to `told(String)` of the activity.
pub fn tell(words: &str) {
    if let Some(tell) = TELL.get() {
        tell(words);
    }
}

pub fn begin(app: &AndroidApp, tag: &'static str) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag(tag));
    std::panic::set_hook(Box::new(|info| log::error!("it fell over: {info}")));
    // SAFETY: both are Android's own and live as long as the activity.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.expect("there is a Java machine");
    let activity = {
        let env = vm.attach_current_thread_permanently().expect("this thread can talk to Java");
        env.new_global_ref(unsafe { JObject::from_raw(app.activity_as_ptr().cast()) }).expect("the activity is there")
    };
    let _ = TELL.set(Box::new(move |words| {
        let told = vm.attach_current_thread_permanently().and_then(|mut env| {
            let words = env.new_string(words)?;
            env.call_method(&activity, "told", "(Ljava/lang/String;)V", &[JValue::Object(&words)])?;
            env.delete_local_ref(words)
        });
        if let Err(error) = told {
            log::error!("Java didn't hear that: {error}");
        }
    }));
}

struct Screen {
    egl: egl::Instance<egl::Static>,
    display: egl::Display,
    config: egl::Config,
    context: egl::Context,
    surface: Option<egl::Surface>,
}

impl Screen {
    fn new() -> Self {
        let egl = egl::Instance::new(egl::Static);
        let display = unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }.expect("a display");
        egl.initialize(display).expect("EGL starts");
        let config = egl
            .choose_first_config(display, &[
                egl::SURFACE_TYPE, egl::WINDOW_BIT, egl::RENDERABLE_TYPE, 0x40, egl::RED_SIZE, 8, egl::GREEN_SIZE, 8, egl::BLUE_SIZE, 8, egl::ALPHA_SIZE, 8, egl::NONE,
            ])
            .expect("a config")
            .expect("a config that fits");
        let context = egl.create_context(display, config, None, &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE]).expect("a context");
        Self { egl, display, config, context, surface: None }
    }

    fn open(&mut self, window: &android_activity::ndk::native_window::NativeWindow) -> bool {
        self.close();
        let made = unsafe { self.egl.create_window_surface(self.display, self.config, window.ptr().as_ptr().cast(), None) };
        match made {
            Ok(surface) => {
                let _ = self.egl.make_current(self.display, Some(surface), Some(surface), Some(self.context));
                let _ = self.egl.swap_interval(self.display, 1);
                self.surface = Some(surface);
                true
            }
            Err(error) => {
                log::error!("no surface: {error}");
                false
            }
        }
    }

    fn close(&mut self) {
        if let Some(surface) = self.surface.take() {
            let _ = self.egl.make_current(self.display, None, None, None);
            let _ = self.egl.destroy_surface(self.display, surface);
        }
    }

    fn size(&self) -> (u32, u32) {
        let ask = |what| self.surface.and_then(|surface| self.egl.query_surface(self.display, surface, what).ok()).unwrap_or(0) as u32;
        (ask(egl::WIDTH), ask(egl::HEIGHT))
    }
}

fn name(key: Keycode) -> Option<&'static str> {
    Some(match key {
        Keycode::DpadUp => "up",
        Keycode::DpadDown => "down",
        Keycode::DpadLeft => "left",
        Keycode::DpadRight => "right",
        Keycode::DpadCenter | Keycode::Enter | Keycode::NumpadEnter | Keycode::ButtonA => "ok",
        Keycode::Back | Keycode::Escape | Keycode::ButtonB => "back",
        Keycode::Menu | Keycode::ButtonY => "menu",
        Keycode::Del => "delete",
        Keycode::Space => " ",
        _ => return None,
    })
}

fn letter(key: Keycode) -> Option<char> {
    let code: u32 = key.into();
    match code {
        7..=16 => char::from_digit(code - 7, 10),
        29..=54 => char::from_u32(u32::from(b'a') + code - 29),
        _ => None,
    }
}

pub fn run(android: AndroidApp, make: impl FnOnce(&mut Gfx) -> Box<dyn App>) {
    let wake = android.create_waker();
    on_wake(move || wake.wake());
    let mut screen = Screen::new();
    let mut make = Some(make);
    let mut both: Option<(Gfx, Box<dyn App>)> = None;
    let (mut shown, mut dirty, mut last) = (false, true, Instant::now());
    let mut slow = (0u32, 0u32, Instant::now());
    loop {
        let busy = shown && screen.surface.is_some() && both.as_ref().is_some_and(|(g, _)| dirty || g.moving);
        let wait = if busy { Some(Duration::ZERO) } else { idle(both.as_ref().filter(|_| shown).and_then(|(_, app)| app.rest())) };
        let mut end = false;
        let mut input = false;
        android.poll_events(wait, |event| match event {
            PollEvent::Main(MainEvent::InitWindow { .. }) => {
                if let Some(window) = android.native_window()
                    && screen.open(&window)
                {
                    if both.is_none() && let Some(make) = make.take() {
                        let gl = unsafe { glow::Context::from_loader_function(|name| screen.egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const _)) };
                        {
                            use glow::HasContext;
                            log::info!("drawn by {}", unsafe { gl.get_parameter_string(glow::RENDERER) });
                        }
                        let mut g = Gfx::new(gl);
                        let app = make(&mut g);
                        both = Some((g, app));
                    }
                    shown = true;
                    dirty = true;
                }
            }
            PollEvent::Main(MainEvent::TerminateWindow { .. }) => screen.close(),
            PollEvent::Main(MainEvent::WindowResized { .. } | MainEvent::RedrawNeeded { .. } | MainEvent::ConfigChanged { .. }) => dirty = true,
            PollEvent::Main(MainEvent::Resume { .. }) => {
                shown = true;
                dirty = true;
                if let Some((_, app)) = &mut both {
                    app.shown(true);
                }
            }
            PollEvent::Main(MainEvent::Stop) => {
                shown = false;
                if let Some((_, app)) = &mut both {
                    app.shown(false);
                }
            }
            PollEvent::Main(MainEvent::Destroy) => end = true,
            PollEvent::Main(MainEvent::InputAvailable) => input = true,
            PollEvent::Timeout | PollEvent::Wake => {}
            _ => {}
        });
        if end {
            // (Android keeps the program for the next time, but what is made once here can't be made twice.)
            std::process::exit(0);
        }
        if let Some((g, app)) = &mut both {
            dirty |= work(&mut **app);
            if (input || busy) && let Ok(mut events) = android.input_events_iter() {
                while events.next(|event| {
                    let InputEvent::KeyEvent(key) = event else { return InputStatus::Unhandled };
                    let press = match key.action() {
                        KeyAction::Down if key.repeat_count() == 0 => Press::Down,
                        KeyAction::Down => Press::Again,
                        KeyAction::Up => Press::Up,
                        _ => return InputStatus::Unhandled,
                    };
                    let own;
                    let words = match (name(key.key_code()), letter(key.key_code())) {
                        (Some(words), _) => words,
                        (None, Some(letter)) => {
                            own = letter.to_string();
                            &own
                        }
                        _ => return InputStatus::Unhandled,
                    };
                    dirty = true;
                    if app.key(words, press) { InputStatus::Handled } else { InputStatus::Unhandled }
                }) {}
            }
            if app.rest().is_some_and(|rest| last.elapsed() >= rest) {
                dirty = true;
            }
            if shown && screen.surface.is_some() && (dirty || g.moving) {
                let size = screen.size();
                if size.0 == 0 {
                    continue;
                }
                let was_moving = g.moving;
                let now = Instant::now();
                // (The first picture after a rest: one step, not the length of the rest.)
                let dt = if was_moving { (now - last).as_secs_f32().min(0.05) } else { 1. / 60. };
                last = now;
                if was_moving {
                    slow.0 += 1;
                    slow.1 += u32::from(dt > 0.025);
                }
                g.begin(size, dt);
                app.frame(g);
                g.end();
                dirty = false;
                if let Some(surface) = screen.surface
                    && screen.egl.swap_buffers(screen.display, surface).is_err()
                {
                    screen.close();
                }
                if slow.2.elapsed() > Duration::from_secs(20) && slow.0 > 60 {
                    log::info!("{} pictures in motion, {} came late", slow.0, slow.1);
                    slow = (0, 0, Instant::now());
                }
            }
        }
    }
}
