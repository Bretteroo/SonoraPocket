// SPDX-License-Identifier: AGPL-3.0-only

//! The panel: DRM for mode setting and page flips, GBM for buffers, EGL and
//! OpenGL ES 2.0 for drawing. One shader, one vertex buffer.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::ptr;
use std::time::{Duration, Instant};

use sonora_ui::gpu::{Batch, Tessellator, Texture, Upload, Vertex, ATLAS_SIZE};
use sonora_ui::image::{ImageId, Images};

type Error = Box<dyn std::error::Error>;

// ---- libdrm ----

#[repr(C)]
struct DrmModeRes {
    count_fbs: c_int,
    fbs: *mut u32,
    count_crtcs: c_int,
    crtcs: *mut u32,
    count_connectors: c_int,
    connectors: *mut u32,
    count_encoders: c_int,
    encoders: *mut u32,
    min_width: u32,
    max_width: u32,
    min_height: u32,
    max_height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DrmModeModeInfo {
    clock: u32,
    hdisplay: u16,
    hsync_start: u16,
    hsync_end: u16,
    htotal: u16,
    hskew: u16,
    vdisplay: u16,
    vsync_start: u16,
    vsync_end: u16,
    vtotal: u16,
    vscan: u16,
    vrefresh: u32,
    flags: u32,
    kind: u32,
    name: [c_char; 32],
}

#[repr(C)]
struct DrmModeConnector {
    connector_id: u32,
    encoder_id: u32,
    connector_type: u32,
    connector_type_id: u32,
    connection: c_uint,
    mm_width: u32,
    mm_height: u32,
    subpixel: c_uint,
    count_modes: c_int,
    modes: *mut DrmModeModeInfo,
    count_props: c_int,
    props: *mut u32,
    prop_values: *mut u64,
    count_encoders: c_int,
    encoders: *mut u32,
}

#[repr(C)]
struct DrmModeEncoder {
    encoder_id: u32,
    encoder_type: u32,
    crtc_id: u32,
    possible_crtcs: u32,
    possible_clones: u32,
}

type FlipHandler = unsafe extern "C" fn(c_int, c_uint, c_uint, c_uint, *mut c_void);

#[repr(C)]
struct DrmEventContext {
    version: c_int,
    vblank_handler: Option<FlipHandler>,
    page_flip_handler: Option<FlipHandler>,
}

const DRM_MODE_CONNECTED: c_uint = 1;
const DRM_MODE_PAGE_FLIP_EVENT: u32 = 1;

unsafe extern "C" {
    fn drmModeGetResources(fd: c_int) -> *mut DrmModeRes;
    fn drmModeFreeResources(res: *mut DrmModeRes);
    fn drmModeGetConnector(fd: c_int, id: u32) -> *mut DrmModeConnector;
    fn drmModeFreeConnector(connector: *mut DrmModeConnector);
    fn drmModeGetEncoder(fd: c_int, id: u32) -> *mut DrmModeEncoder;
    fn drmModeFreeEncoder(encoder: *mut DrmModeEncoder);
    fn drmModeAddFB(fd: c_int, w: u32, h: u32, depth: u8, bpp: u8, pitch: u32, handle: u32, id: *mut u32) -> c_int;
    fn drmModeSetCrtc(fd: c_int, crtc: u32, fb: u32, x: u32, y: u32, connectors: *mut u32, count: c_int, mode: *mut DrmModeModeInfo) -> c_int;
    fn drmSetMaster(fd: c_int) -> c_int;
    fn drmModePageFlip(fd: c_int, crtc: u32, fb: u32, flags: u32, user: *mut c_void) -> c_int;
    fn drmHandleEvent(fd: c_int, context: *mut DrmEventContext) -> c_int;
}

// ---- GBM ----

#[repr(C)]
#[derive(Clone, Copy)]
union GbmBoHandle {
    ptr: *mut c_void,
    u32_: u32,
    u64_: u64,
}

const GBM_FORMAT_XRGB8888: u32 = 0x3432_5258;
const GBM_BO_USE_SCANOUT: u32 = 1;
const GBM_BO_USE_RENDERING: u32 = 4;

unsafe extern "C" {
    fn gbm_create_device(fd: c_int) -> *mut c_void;
    fn gbm_surface_create(device: *mut c_void, w: u32, h: u32, format: u32, flags: u32) -> *mut c_void;
    fn gbm_surface_lock_front_buffer(surface: *mut c_void) -> *mut c_void;
    fn gbm_surface_release_buffer(surface: *mut c_void, bo: *mut c_void);
    fn gbm_bo_get_handle(bo: *mut c_void) -> GbmBoHandle;
    fn gbm_bo_get_stride(bo: *mut c_void) -> u32;
}

// ---- EGL ----

const EGL_PLATFORM_GBM_KHR: c_uint = 0x31D7;
const EGL_OPENGL_ES_API: c_uint = 0x30A0;
const EGL_SURFACE_TYPE: i32 = 0x3033;
const EGL_WINDOW_BIT: i32 = 0x0004;
const EGL_RENDERABLE_TYPE: i32 = 0x3040;
const EGL_OPENGL_ES2_BIT: i32 = 0x0004;
const EGL_RED_SIZE: i32 = 0x3024;
const EGL_GREEN_SIZE: i32 = 0x3023;
const EGL_BLUE_SIZE: i32 = 0x3022;
const EGL_NONE: i32 = 0x3038;
const EGL_NATIVE_VISUAL_ID: i32 = 0x302E;
const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;

unsafe extern "C" {
    fn eglGetPlatformDisplay(platform: c_uint, native: *mut c_void, attribs: *const isize) -> *mut c_void;
    fn eglInitialize(display: *mut c_void, major: *mut i32, minor: *mut i32) -> c_uint;
    fn eglBindAPI(api: c_uint) -> c_uint;
    fn eglChooseConfig(display: *mut c_void, attribs: *const i32, configs: *mut *mut c_void, size: i32, count: *mut i32) -> c_uint;
    fn eglGetConfigAttrib(display: *mut c_void, config: *mut c_void, attribute: i32, value: *mut i32) -> c_uint;
    fn eglCreateContext(display: *mut c_void, config: *mut c_void, share: *mut c_void, attribs: *const i32) -> *mut c_void;
    fn eglCreateWindowSurface(display: *mut c_void, config: *mut c_void, window: *mut c_void, attribs: *const i32) -> *mut c_void;
    fn eglMakeCurrent(display: *mut c_void, draw: *mut c_void, read: *mut c_void, context: *mut c_void) -> c_uint;
    fn eglSwapInterval(display: *mut c_void, interval: i32) -> c_uint;
    fn eglSwapBuffers(display: *mut c_void, surface: *mut c_void) -> c_uint;
    fn eglGetError() -> i32;
}

// ---- OpenGL ES 2.0 ----

const GL_TRIANGLES: c_uint = 0x0004;
const GL_SRC_ALPHA: c_uint = 0x0302;
const GL_ONE_MINUS_SRC_ALPHA: c_uint = 0x0303;
const GL_ONE: c_uint = 1;
const GL_BLEND: c_uint = 0x0BE2;
const GL_UNPACK_ALIGNMENT: c_uint = 0x0CF5;
const GL_PACK_ALIGNMENT: c_uint = 0x0D05;
const GL_TEXTURE_2D: c_uint = 0x0DE1;
const GL_UNSIGNED_BYTE: c_uint = 0x1401;
const GL_FLOAT: c_uint = 0x1406;
const GL_RGBA: c_uint = 0x1908;
const GL_LUMINANCE_ALPHA: c_uint = 0x190A;
const GL_LINEAR: i32 = 0x2601;
const GL_TEXTURE_MAG_FILTER: c_uint = 0x2800;
const GL_TEXTURE_MIN_FILTER: c_uint = 0x2801;
const GL_TEXTURE_WRAP_S: c_uint = 0x2802;
const GL_TEXTURE_WRAP_T: c_uint = 0x2803;
const GL_CLAMP_TO_EDGE: i32 = 0x812F;
const GL_COLOR_BUFFER_BIT: c_uint = 0x4000;
const GL_ARRAY_BUFFER: c_uint = 0x8892;
const GL_STREAM_DRAW: c_uint = 0x88E0;
const GL_FRAGMENT_SHADER: c_uint = 0x8B30;
const GL_VERTEX_SHADER: c_uint = 0x8B31;
const GL_COMPILE_STATUS: c_uint = 0x8B81;
const GL_LINK_STATUS: c_uint = 0x8B82;
const GL_RENDERER: c_uint = 0x1F01;

unsafe extern "C" {
    fn glCreateShader(kind: c_uint) -> c_uint;
    fn glShaderSource(shader: c_uint, count: i32, strings: *const *const c_char, lengths: *const i32);
    fn glCompileShader(shader: c_uint);
    fn glGetShaderiv(shader: c_uint, name: c_uint, value: *mut i32);
    fn glGetShaderInfoLog(shader: c_uint, size: i32, length: *mut i32, log: *mut c_char);
    fn glCreateProgram() -> c_uint;
    fn glAttachShader(program: c_uint, shader: c_uint);
    fn glBindAttribLocation(program: c_uint, index: c_uint, name: *const c_char);
    fn glLinkProgram(program: c_uint);
    fn glGetProgramiv(program: c_uint, name: c_uint, value: *mut i32);
    fn glUseProgram(program: c_uint);
    fn glGetUniformLocation(program: c_uint, name: *const c_char) -> i32;
    fn glUniform1i(location: i32, value: i32);
    fn glUniform2f(location: i32, x: f32, y: f32);
    fn glGenTextures(count: i32, textures: *mut c_uint);
    fn glDeleteTextures(count: i32, textures: *const c_uint);
    fn glBindTexture(target: c_uint, texture: c_uint);
    fn glTexParameteri(target: c_uint, name: c_uint, value: i32);
    fn glTexImage2D(target: c_uint, level: i32, internal: i32, w: i32, h: i32, border: i32, format: c_uint, kind: c_uint, data: *const c_void);
    fn glTexSubImage2D(target: c_uint, level: i32, x: i32, y: i32, w: i32, h: i32, format: c_uint, kind: c_uint, data: *const c_void);
    fn glPixelStorei(name: c_uint, value: i32);
    fn glGenBuffers(count: i32, buffers: *mut c_uint);
    fn glBindBuffer(target: c_uint, buffer: c_uint);
    fn glBufferData(target: c_uint, size: isize, data: *const c_void, usage: c_uint);
    fn glEnableVertexAttribArray(index: c_uint);
    fn glVertexAttribPointer(index: c_uint, size: i32, kind: c_uint, normalized: u8, stride: i32, offset: *const c_void);
    fn glViewport(x: i32, y: i32, w: i32, h: i32);
    fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    fn glClear(mask: c_uint);
    fn glEnable(cap: c_uint);
    fn glBlendFuncSeparate(src_rgb: c_uint, dst_rgb: c_uint, src_a: c_uint, dst_a: c_uint);
    fn glDrawArrays(mode: c_uint, first: i32, count: i32);
    fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: c_uint, kind: c_uint, data: *mut c_void);
    fn glGetString(name: c_uint) -> *const c_char;
    fn glFinish();
}

const VERTEX_SHADER: &CStr = c"
attribute vec2 a_pos;
attribute vec2 a_uv;
attribute vec4 a_color;
uniform vec2 u_scale;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    v_uv = a_uv;
    v_color = a_color;
    gl_Position = vec4(a_pos.x * u_scale.x - 1.0, 1.0 - a_pos.y * u_scale.y, 0.0, 1.0);
}";

// The texture coordinate goes to the sampler untouched: on the Mali-400 a
// coordinate computed in the fragment shader loses precision.
const FRAGMENT_SHADER: &CStr = c"
precision mediump float;
uniform sampler2D u_tex;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    gl_FragColor = v_color * texture2D(u_tex, v_uv);
}";

/// A page flip that is waited for: when it came, by the clock the kernel
/// tells it on, once it has.
type Flipped = Option<Duration>;

unsafe extern "C" fn flip_done(_fd: c_int, _seq: c_uint, sec: c_uint, usec: c_uint, user: *mut c_void) {
    unsafe {
        *(user as *mut Flipped) = Some(Duration::new(u64::from(sec), usec.min(999_999) * 1000));
    }
}

/// The moment that was, given what that clock says now. (Where the kernel
/// tells it on another, it is now.)
fn moment(told: Duration) -> Instant {
    let mut clock = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut clock) };
    let now = Instant::now();
    let passed = Duration::new(clock.tv_sec as u64, clock.tv_nsec as u32).checked_sub(told);
    passed.filter(|passed| *passed < Duration::from_millis(100)).and_then(|passed| now.checked_sub(passed)).unwrap_or(now)
}

pub struct Display {
    card: File,
    crtc: u32,
    connector: u32,
    mode: DrmModeModeInfo,
    pub width: u32,
    pub height: u32,
    surface: *mut c_void,
    egl_display: *mut c_void,
    egl_surface: *mut c_void,
    /// The buffer on screen, held until the next one replaces it.
    shown: *mut c_void,
    framebuffers: HashMap<u32, u32>,
    mode_set: bool,
    /// The boot splash, between its release of the panel and our first frame.
    splash: Option<std::os::unix::net::UnixStream>,
    asked_splash: bool,
    splash_socket: Option<&'static str>,
    atlas: c_uint,
    images: HashMap<ImageId, (c_uint, u64)>,
    pub renderer: String,
}

fn egl_error(what: &str) -> Error {
    format!("{what} failed (EGL error {:#x})", unsafe { eglGetError() }).into()
}

unsafe fn compile(kind: c_uint, source: &CStr) -> Result<c_uint, Error> {
    unsafe {
        let shader = glCreateShader(kind);
        let text = source.as_ptr();
        glShaderSource(shader, 1, &text, ptr::null());
        glCompileShader(shader);
        let mut ok = 0;
        glGetShaderiv(shader, GL_COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut log = [0 as c_char; 512];
            glGetShaderInfoLog(shader, 511, ptr::null_mut(), log.as_mut_ptr());
            return Err(format!("shader: {}", CStr::from_ptr(log.as_ptr()).to_string_lossy()).into());
        }
        Ok(shader)
    }
}

/// The first card with a connected display: (card, connector, crtc, mode).
unsafe fn find_output() -> Result<(File, u32, u32, DrmModeModeInfo), Error> {
    unsafe {
        for n in 0..16 {
            let Ok(card) = OpenOptions::new().read(true).write(true).open(format!("/dev/dri/card{n}")) else {
                continue;
            };
            let fd = card.as_raw_fd();
            let res = drmModeGetResources(fd);
            if res.is_null() {
                continue;
            }
            let mut found = None;
            for i in 0..(*res).count_connectors {
                let connector = drmModeGetConnector(fd, *(*res).connectors.offset(i as isize));
                if connector.is_null() {
                    continue;
                }
                if (*connector).connection == DRM_MODE_CONNECTED && (*connector).count_modes > 0 {
                    let mode = *(*connector).modes;
                    let mut crtc = 0;
                    let ids: Vec<u32> = std::iter::once((*connector).encoder_id)
                        .chain((0..(*connector).count_encoders).map(|e| *(*connector).encoders.offset(e as isize)))
                        .filter(|id| *id != 0)
                        .collect();
                    for id in ids {
                        let encoder = drmModeGetEncoder(fd, id);
                        if encoder.is_null() {
                            continue;
                        }
                        crtc = (*encoder).crtc_id;
                        if crtc == 0 {
                            // Not driving anything yet: take the first CRTC it can use.
                            for c in 0..(*res).count_crtcs {
                                if (*encoder).possible_crtcs & (1 << c) != 0 {
                                    crtc = *(*res).crtcs.offset(c as isize);
                                    break;
                                }
                            }
                        }
                        drmModeFreeEncoder(encoder);
                        if crtc != 0 {
                            break;
                        }
                    }
                    if crtc != 0 {
                        found = Some(((*connector).connector_id, crtc, mode));
                    }
                }
                drmModeFreeConnector(connector);
                if found.is_some() {
                    break;
                }
            }
            drmModeFreeResources(res);
            if let Some((connector, crtc, mode)) = found {
                return Ok((card, connector, crtc, mode));
            }
        }
        Err("no connected display found under /dev/dri".into())
    }
}

impl Display {
    /// The panel, and the boot splash's control socket if the system has one.
    pub fn open(splash: Option<&'static str>) -> Result<Display, Error> {
        unsafe {
            let (card, connector, crtc, mode) = find_output()?;
            let (width, height) = (mode.hdisplay as u32, mode.vdisplay as u32);

            let gbm = gbm_create_device(card.as_raw_fd());
            if gbm.is_null() {
                return Err("gbm_create_device failed".into());
            }
            let surface = gbm_surface_create(gbm, width, height, GBM_FORMAT_XRGB8888, GBM_BO_USE_SCANOUT | GBM_BO_USE_RENDERING);
            if surface.is_null() {
                return Err("gbm_surface_create failed".into());
            }

            let egl_display = eglGetPlatformDisplay(EGL_PLATFORM_GBM_KHR, gbm, ptr::null());
            if egl_display.is_null() || eglInitialize(egl_display, ptr::null_mut(), ptr::null_mut()) == 0 {
                return Err(egl_error("eglInitialize"));
            }
            eglBindAPI(EGL_OPENGL_ES_API);
            let wanted = [
                EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
                EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8,
                EGL_NONE,
            ];
            let mut configs = [ptr::null_mut(); 64];
            let mut count = 0;
            if eglChooseConfig(egl_display, wanted.as_ptr(), configs.as_mut_ptr(), 64, &mut count) == 0 {
                return Err(egl_error("eglChooseConfig"));
            }
            // The config whose pixels are laid out like the scanout buffer.
            let config = configs[..count as usize]
                .iter()
                .copied()
                .find(|&c| {
                    let mut visual = 0;
                    eglGetConfigAttrib(egl_display, c, EGL_NATIVE_VISUAL_ID, &mut visual);
                    visual as u32 == GBM_FORMAT_XRGB8888
                })
                .ok_or("no EGL config matches the panel's pixel format")?;
            let context = eglCreateContext(egl_display, config, ptr::null_mut(), [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE].as_ptr());
            if context.is_null() {
                return Err(egl_error("eglCreateContext"));
            }
            let egl_surface = eglCreateWindowSurface(egl_display, config, surface, ptr::null());
            if egl_surface.is_null() {
                return Err(egl_error("eglCreateWindowSurface"));
            }
            if eglMakeCurrent(egl_display, egl_surface, egl_surface, context) == 0 {
                return Err(egl_error("eglMakeCurrent"));
            }
            // Page flips pace the frames.
            eglSwapInterval(egl_display, 0);

            let program = glCreateProgram();
            glAttachShader(program, compile(GL_VERTEX_SHADER, VERTEX_SHADER)?);
            glAttachShader(program, compile(GL_FRAGMENT_SHADER, FRAGMENT_SHADER)?);
            glBindAttribLocation(program, 0, c"a_pos".as_ptr());
            glBindAttribLocation(program, 1, c"a_uv".as_ptr());
            glBindAttribLocation(program, 2, c"a_color".as_ptr());
            glLinkProgram(program);
            let mut ok = 0;
            glGetProgramiv(program, GL_LINK_STATUS, &mut ok);
            if ok == 0 {
                return Err("the shader program did not link".into());
            }
            glUseProgram(program);
            glUniform1i(glGetUniformLocation(program, c"u_tex".as_ptr()), 0);
            glUniform2f(glGetUniformLocation(program, c"u_scale".as_ptr()), 2.0 / width as f32, 2.0 / height as f32);

            let mut buffer = 0;
            glGenBuffers(1, &mut buffer);
            glBindBuffer(GL_ARRAY_BUFFER, buffer);
            let stride = std::mem::size_of::<Vertex>() as i32;
            for (index, (size, offset)) in [(2, 0usize), (2, 8), (4, 16)].into_iter().enumerate() {
                glEnableVertexAttribArray(index as c_uint);
                glVertexAttribPointer(index as c_uint, size, GL_FLOAT, 0, stride, offset as *const c_void);
            }

            glViewport(0, 0, width as i32, height as i32);
            glEnable(GL_BLEND);
            glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glPixelStorei(GL_PACK_ALIGNMENT, 1);

            let atlas = new_texture();
            let renderer = glGetString(GL_RENDERER);
            let renderer = if renderer.is_null() { String::new() } else { CStr::from_ptr(renderer).to_string_lossy().into_owned() };

            Ok(Display {
                card,
                crtc,
                connector,
                mode,
                width,
                height,
                surface,
                egl_display,
                egl_surface,
                shown: ptr::null_mut(),
                framebuffers: HashMap::new(),
                mode_set: false,
                splash: None,
                asked_splash: false,
                splash_socket: splash,
                atlas,
                images: HashMap::new(),
                renderer,
            })
        }
    }

    /// Bring the textures up to date and draw one frame into the back
    /// buffer. Call `present` to show it.
    pub fn draw(&mut self, frame: &mut Tessellator, images: &Images) {
        unsafe {
            glBindTexture(GL_TEXTURE_2D, self.atlas);
            if frame.reset {
                let clear = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE * 2) as usize];
                let size = ATLAS_SIZE as i32;
                glTexImage2D(GL_TEXTURE_2D, 0, GL_LUMINANCE_ALPHA as i32, size, size, 0, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE, clear.as_ptr().cast());
            }
            for Upload { x, y, w, h, data } in &frame.uploads {
                // Coverage becomes alpha under a white luminance, so the
                // one shader serves masks and pictures alike.
                let texels: Vec<u8> = data.iter().flat_map(|&a| [255, a]).collect();
                glTexSubImage2D(GL_TEXTURE_2D, 0, *x as i32, *y as i32, *w as i32, *h as i32, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
            }
            frame.uploaded();

            self.images.retain(|id, (texture, generation)| {
                let keep = images.generation(*id) == Some(*generation);
                if !keep {
                    glDeleteTextures(1, texture);
                }
                keep
            });
            for &Batch { texture, .. } in &frame.batches {
                let Texture::Image(id) = texture else { continue };
                if self.images.contains_key(&id) {
                    continue;
                }
                let Some(image) = images.get(id) else { continue };
                let name = new_texture();
                glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, image.w as i32, image.h as i32, 0, GL_RGBA, GL_UNSIGNED_BYTE, image.rgba.as_ptr().cast());
                self.images.insert(id, (name, images.generation(id).unwrap_or(0)));
            }

            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            let bytes = std::mem::size_of_val(frame.vertices.as_slice()) as isize;
            glBufferData(GL_ARRAY_BUFFER, bytes, frame.vertices.as_ptr().cast(), GL_STREAM_DRAW);
            for &Batch { texture, first, count } in &frame.batches {
                let name = match texture {
                    Texture::Atlas => self.atlas,
                    Texture::Image(id) => match self.images.get(&id) {
                        Some((name, _)) => *name,
                        None => continue,
                    },
                };
                glBindTexture(GL_TEXTURE_2D, name);
                glDrawArrays(GL_TRIANGLES, first as i32, count as i32);
            }
        }
    }

    /// The back buffer as rows of RGB, top row first.
    pub fn read_pixels(&self) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut rgba = vec![0u8; w * h * 4];
        unsafe {
            glFinish();
            glReadPixels(0, 0, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_mut_ptr().cast());
        }
        let mut rgb = Vec::with_capacity(w * h * 3);
        for row in (0..h).rev() {
            for px in rgba[row * w * 4..(row + 1) * w * 4].chunks(4) {
                rgb.extend_from_slice(&px[..3]);
            }
        }
        rgb
    }

    /// Seconds from one refresh of the panel to the next, by its mode.
    pub fn refresh(&self) -> f64 {
        let mode = &self.mode;
        if mode.clock > 0 { f64::from(mode.htotal) * f64::from(mode.vtotal) / (f64::from(mode.clock) * 1000.0) } else { 1.0 / f64::from(mode.vrefresh.max(1)) }
    }

    /// Show the frame just drawn and wait for it to reach the panel: at which
    /// refresh that was, unless the panel was only just turned on for it.
    pub fn present(&mut self) -> Result<Option<Instant>, Error> {
        let mut came = None;
        unsafe {
            if eglSwapBuffers(self.egl_display, self.egl_surface) == 0 {
                return Err(egl_error("eglSwapBuffers"));
            }
            let bo = gbm_surface_lock_front_buffer(self.surface);
            if bo.is_null() {
                return Err("no front buffer after swap".into());
            }
            let fd = self.card.as_raw_fd();
            let handle = gbm_bo_get_handle(bo).u32_;
            let fb = match self.framebuffers.get(&handle) {
                Some(fb) => *fb,
                None => {
                    let mut fb = 0;
                    if drmModeAddFB(fd, self.width, self.height, 24, 32, gbm_bo_get_stride(bo), handle, &mut fb) != 0 {
                        return Err(format!("drmModeAddFB: {}", std::io::Error::last_os_error()).into());
                    }
                    self.framebuffers.insert(handle, fb);
                    fb
                }
            };

            if !self.mode_set {
                if !self.asked_splash {
                    self.asked_splash = true;
                    self.splash = self.splash_socket.and_then(splash_release);
                    if self.splash.is_some() {
                        drmSetMaster(fd);
                    }
                }
                if drmModeSetCrtc(fd, self.crtc, fb, 0, 0, &mut self.connector, 1, &mut self.mode) != 0 {
                    return Err(format!("drmModeSetCrtc: {}", std::io::Error::last_os_error()).into());
                }
                self.mode_set = true;
                if let Some(mut splash) = self.splash.take() {
                    use std::io::Write;
                    let _ = splash.write_all(b"PRESENTED 1\n");
                }
            } else {
                let mut flipped: Flipped = None;
                if drmModePageFlip(fd, self.crtc, fb, DRM_MODE_PAGE_FLIP_EVENT, (&mut flipped as *mut Flipped).cast()) != 0 {
                    return Err(format!("drmModePageFlip: {}", std::io::Error::last_os_error()).into());
                }
                let mut context = DrmEventContext { version: 2, vblank_handler: None, page_flip_handler: Some(flip_done) };
                while flipped.is_none() {
                    let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                    let ready = libc::poll(&mut pfd, 1, 1000);
                    if ready < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    if ready <= 0 {
                        return Err("the page flip did not complete".into());
                    }
                    drmHandleEvent(fd, &mut context);
                }
                came = flipped.map(moment);
            }
            if !self.shown.is_null() {
                gbm_surface_release_buffer(self.surface, self.shown);
            }
            self.shown = bo;
        }
        Ok(came)
    }

    /// Turn the panel's scanout off. The next `present` sets the mode again.
    pub fn sleep(&mut self) {
        unsafe {
            drmModeSetCrtc(self.card.as_raw_fd(), self.crtc, 0, 0, 0, ptr::null_mut(), 0, ptr::null_mut());
        }
        self.mode_set = false;
    }
}

/// Ask the boot splash, if one is showing, to let go of the panel. Returns
/// the connection to report the first frame on.
fn splash_release(socket: &str) -> Option<std::os::unix::net::UnixStream> {
    use std::io::{Read, Write};
    let mut splash = std::os::unix::net::UnixStream::connect(socket).ok()?;
    splash.set_read_timeout(Some(std::time::Duration::from_secs(2))).ok()?;
    splash.write_all(b"READY 1\n").ok()?;
    let mut answer = [0u8; 11];
    splash.read_exact(&mut answer).ok()?;
    (&answer == b"RELEASED 1\n").then_some(splash)
}

unsafe fn new_texture() -> c_uint {
    unsafe {
        let mut name = 0;
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        name
    }
}
