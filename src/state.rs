//! Everything the hooks share: the settings, the song, the lyrics, the glyph
//! atlas and this frame's letters. The hooks in `lib.rs` talk to the game; this
//! only needs it for the two buffers and the quads it hands to the renderer.

use crate::ID;
use mod_api::{PipelineQuad, RenderPipelineRef, WorldDrawContext};
use sky_lyrics_engine::atlas::{self, Atlas, FontFile};
use sky_lyrics_engine::config::Config;
use sky_lyrics_engine::gpu;
use sky_lyrics_engine::lrc::Lyrics;
use sky_lyrics_engine::media::{Clock, Found, NowPlaying, Paths, Reply, Service};
use sky_lyrics_engine::scene::{self, Motion, Quad, View};
use sky_lyrics_engine::ui::{Draw, Effect, Info, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

struct AtlasJob {
    id: u64,
    font: String,
    text: String,
}

/// An atlas and its texels as the shader reads them.
struct Built {
    id: u64,
    atlas: Atlas,
    field: Vec<u8>,
}

/// Builds atlases off the game's thread, keeping loaded fonts.
fn atlas_worker(own: &Path, jobs: mpsc::Receiver<AtlasJob>, done: &Mutex<Option<Built>>, list: Arc<Mutex<Arc<Vec<FontFile>>>>) {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let _ = std::fs::create_dir_all(own);
    let found = Arc::new(atlas::scan(own, home.as_deref()));
    // The list shows only fonts that can write text; missing letters may
    // still come from any of them.
    let all = found.clone();
    let _ = std::thread::Builder::new().name("sky-lyrics-fonts".into()).spawn(move || {
        let good: Vec<FontFile> = all.iter().filter(|f| atlas::usable(&f.path)).cloned().collect();
        *list.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(good);
    });
    let mut loaded: HashMap<PathBuf, Option<atlas::FontArc>> = HashMap::new();
    while let Ok(mut job) = jobs.recv() {
        while let Ok(newer) = jobs.try_recv() {
            job = newer;
        }
        let chars = atlas::letters(&job.text);
        let mut fonts = Vec::new();
        let mut used = Vec::new();
        for path in atlas::resolve(&job.font, &found) {
            let font = loaded.entry(path.clone()).or_insert_with(|| atlas::load_font(&path)).clone();
            let Some(font) = font else {
                continue;
            };
            fonts.push(font);
            used.push(path);
            // Further fonts load only for letters the ones so far lack.
            use atlas::Font as _;
            if chars.iter().all(|c| c.is_whitespace() || fonts.iter().any(|f| f.glyph_id(*c).0 != 0)) {
                break;
            }
        }
        loaded.retain(|path, _| used.contains(path));
        let mut atlas = atlas::build(fonts, &chars);
        let field = gpu::pack_field(&atlas);
        atlas.pixels = Vec::new();
        *done.lock().unwrap_or_else(|e| e.into_inner()) = Some(Built { id: job.id, atlas, field });
    }
}

/// The view a frame is drawn from.
pub struct Look {
    /// The camera in the world, which the letters are drawn round.
    pub camera: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// How far the view reaches, in blocks.
    pub far: f32,
    /// The sky's colour, warmed by a sunrise or sunset when there is one.
    pub sky: [f32; 3],
    /// Whether an open sky is overhead to write in.
    pub open_sky: bool,
}

/// How far out the letters go, as a part of the view's reach. That reach is at
/// least four times the render distance, so no terrain is ever behind them.
const REACH: f32 = 0.55;

pub struct State {
    game: PathBuf,
    pub cfg: Config,
    ui: Ui,
    open: bool,
    close_asked: bool,
    active: bool,
    notes: Vec<String>,
    service: Option<Service>,
    clock: Clock,
    motion: Motion,
    started: Instant,
    last_draw: Option<Instant>,
    sky: Option<[f32; 3]>,
    now_playing: Option<NowPlaying>,
    found: Found,
    players: Vec<String>,
    no_playerctl: bool,
    sample: Lyrics,
    atlas: Atlas,
    /// The atlas's texels until the renderer has them.
    field: Option<Vec<u8>>,
    /// The newest atlas asked for.
    atlas_id: u64,
    atlas_font: Option<String>,
    polled: Option<Instant>,
    found_generation: Option<u64>,
    jobs: Option<mpsc::Sender<AtlasJob>>,
    atlas_done: Arc<Mutex<Option<Built>>>,
    fonts: Arc<Mutex<Arc<Vec<FontFile>>>>,
    pub pipeline: Option<RenderPipelineRef>,
    letters: Vec<u8>,
    quads: Vec<PipelineQuad>,
}

impl Default for State {
    fn default() -> Self {
        State {
            game: PathBuf::new(),
            cfg: Config::default(),
            ui: Ui::default(),
            open: false,
            close_asked: false,
            active: false,
            notes: Vec::new(),
            service: None,
            clock: Clock::default(),
            motion: Motion::default(),
            started: Instant::now(),
            last_draw: None,
            sky: None,
            now_playing: None,
            found: Found::Nothing,
            players: Vec::new(),
            no_playerctl: false,
            sample: scene::sample(),
            atlas: Atlas::empty(),
            field: None,
            atlas_id: 0,
            atlas_font: None,
            polled: None,
            found_generation: None,
            jobs: None,
            atlas_done: Arc::new(Mutex::new(None)),
            fonts: Arc::new(Mutex::new(Arc::new(Vec::new()))),
            pipeline: None,
            letters: Vec::new(),
            quads: Vec::new(),
        }
    }
}

impl State {
    /// Reads the settings of the game in `game`, its folder.
    pub fn start(&mut self, game: PathBuf) {
        self.game = game;
        self.reload();
    }

    fn data_dir(&self) -> PathBuf {
        self.game.join("config").join(ID)
    }

    fn config_path(&self) -> PathBuf {
        self.game.join("config").join("sky_lyrics.cfg")
    }

    /// Whether the player is in a world. Leaving one drops its requests, so a
    /// lookup cut short that way is made again in the next.
    pub fn set_active(&mut self, active: bool) {
        if active == self.active {
            return;
        }
        self.active = active;
        let Some(service) = &self.service else {
            return;
        };
        if !active {
            service.web.hang_up();
        } else if service.shared.lock().unwrap_or_else(|e| e.into_inner()).found == Found::Offline {
            service.refetch();
        }
    }

    pub fn note(&mut self, text: String) {
        self.notes.push(text);
    }

    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    pub fn take_close(&mut self) -> bool {
        std::mem::take(&mut self.close_asked)
    }

    /// The addresses to fetch now. With the online lookup off nothing is sent,
    /// whatever was asked before.
    pub fn take_requests(&mut self) -> Vec<(u64, String)> {
        let Some(service) = &self.service else {
            return Vec::new();
        };
        let asked = service.web.take();
        if self.cfg.online {
            return asked;
        }
        for (token, _) in asked {
            service.web.answer(token, None);
        }
        Vec::new()
    }

    pub fn answer(&self, token: u64, reply: Reply) {
        if let Some(service) = &self.service {
            service.web.answer(token, reply);
        }
    }

    pub fn sync_open(&mut self, open: bool) {
        if self.open && !open {
            self.ui.close_views();
            self.save();
        }
        self.open = open;
    }

    pub fn toggle(&mut self) {
        self.cfg.shown = !self.cfg.shown;
        self.save();
    }

    pub fn save(&mut self) {
        if let Err(e) = self.cfg.save(&self.config_path()) {
            self.note(format!("Sky Lyrics: could not save the config: {e}"));
        }
    }

    fn reload(&mut self) {
        let (cfg, bad) = Config::load(&self.config_path());
        self.cfg = cfg;
        if !bad.is_empty() {
            self.note(format!("Sky Lyrics: ignored in the config file: {}", bad.join(", ")));
        }
    }

    /// Whether there is anything to draw or keep up with.
    pub fn wanted(&self) -> bool {
        self.active && (self.cfg.shown || self.open)
    }

    /// Background work starts once the lyrics are wanted.
    fn wake(&mut self) {
        let dir = self.data_dir();
        if self.jobs.is_none() {
            let (send, receive) = mpsc::channel();
            self.jobs = Some(send);
            let (own, done, list) = (dir.join("fonts"), self.atlas_done.clone(), self.fonts.clone());
            let _ = std::thread::Builder::new()
                .name("sky-lyrics-atlas".into())
                .spawn(move || atlas_worker(&own, receive, &done, list));
        }
        if self.service.is_none() {
            self.service = Some(Service::start(Paths { lyrics: dir.join("lyrics"), cache: dir.join("cache") }));
        }
    }

    /// Copies what the threads found, only when they found something new, and
    /// asks for an atlas when the text or the font changed.
    fn refresh(&mut self) {
        self.wake();
        let mut new_text = false;
        if let Some(service) = &self.service {
            service.keep_alive(&self.cfg.player, self.cfg.online);
            let shared = service.shared.lock().unwrap_or_else(|e| e.into_inner());
            if shared.polled != self.polled {
                self.polled = shared.polled;
                self.now_playing.clone_from(&shared.now);
                self.players.clone_from(&shared.players);
                self.no_playerctl = shared.no_playerctl;
            }
            if self.found_generation != Some(shared.generation) {
                self.found_generation = Some(shared.generation);
                self.now_playing.clone_from(&shared.now);
                self.found.clone_from(&shared.found);
                // The search's answer brings the letters; until then the last set stands.
                new_text = !matches!(self.found, Found::Searching);
            }
        }
        if let (Some(np), Some(polled)) = (&self.now_playing, self.polled) {
            self.clock.update(np, polled);
        }
        if new_text || self.atlas_font.as_deref() != Some(self.cfg.font.as_str()) {
            let (title, artist) = self.now_playing.as_ref().map_or(("", ""), |n| (n.title.as_str(), n.artist.as_str()));
            let lyric_text = match &self.found {
                Found::Lyrics(l) => l.text(),
                _ => String::new(),
            };
            let text = format!("{title} {artist} {lyric_text} {}", self.sample.text());
            self.atlas_font = Some(self.cfg.font.clone());
            self.atlas_id += 1;
            if let Some(jobs) = &self.jobs {
                let _ = jobs.send(AtlasJob { id: self.atlas_id, font: self.cfg.font.clone(), text });
            }
        }
        let built = self.atlas_done.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(built) = built.filter(|b| b.id == self.atlas_id) {
            self.atlas = built.atlas;
            self.field = Some(built.field);
        }
    }

    /// The lyrics to show now and where in them we are.
    fn current(&self, now: Instant) -> Option<(Arc<Lyrics>, i64)> {
        let np = self.now_playing.as_ref()?;
        let Found::Lyrics(lyrics) = &self.found else {
            return None;
        };
        if !np.playing && self.cfg.when_paused == "hide" {
            return None;
        }
        if !lyrics.synced && self.cfg.unsynced == "hide" {
            return None;
        }
        Some((lyrics.clone(), i64::from(self.clock.now(now)) + self.cfg.offset as i64))
    }

    /// This frame's letters, laid out round the camera.
    fn lay_out(&mut self, look: &Look, now: Instant, dt: f32) -> Vec<Quad> {
        // The game gives the colour of one place; ease over the step between two biomes.
        let k = 1.0 - (-3.0 * dt).exp();
        let sky = self.sky.map_or(look.sky, |was| std::array::from_fn(|i| was[i] + (look.sky[i] - was[i]) * k));
        self.sky = Some(sky);
        if self.atlas.glyphs.is_empty() {
            return Vec::new();
        }
        let time = self.started.elapsed();
        let view = View { yaw: look.yaw, pitch: look.pitch, dt, time: time.as_secs_f32(), sky };
        let live = self.current(now);
        let mut at = 0;
        let mut paras = Vec::new();
        if let Some((lyrics, now_at)) = &live {
            at = *now_at;
            let title = self.now_playing.as_ref().map(|n| (n.title.as_str(), n.artist.as_str()));
            paras = scene::timeline(&self.cfg, lyrics, at, title);
        }
        // With no line up the settings screen still needs something to preview on.
        if paras.is_empty() && self.open {
            at = time.as_millis() as i64 % scene::SAMPLE_LOOP_MS;
            paras = scene::timeline(&self.cfg, &self.sample, at, None);
        }
        if paras.is_empty() {
            return Vec::new();
        }
        scene::build(&self.cfg, &self.atlas, &view, &mut self.motion, &paras, at)
    }

    /// Once a frame: keeps up with the song and draws the letters.
    pub fn draw(&mut self, look: &Look, draw: &mut dyn WorldDrawContext) {
        let now = Instant::now();
        let dt = self.last_draw.map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
        self.last_draw = Some(now);
        self.refresh();
        let Some(pipeline) = self.pipeline.filter(|_| look.open_sky) else {
            return;
        };
        let quads = self.lay_out(look, now, dt);
        // The view's quads are shared by every mod. Short of room, the shadows, which
        // come first, are the ones to go.
        let usage = draw.usage();
        let room = (usage.quad_capacity.saturating_sub(usage.quads) as usize).min(gpu::MAX_LETTERS);
        let quads = &quads[quads.len().saturating_sub(room)..];
        if quads.is_empty() {
            return;
        }
        // The renderer must hold the very atlas the letters were laid out with.
        if let Some(field) = &self.field {
            if draw.write_pipeline_buffer(pipeline, 0, 0, field).is_err() {
                return;
            }
            self.field = None;
        }
        gpu::pack_letters(&mut self.letters, quads, self.atlas.size);
        if draw.write_pipeline_buffer(pipeline, 1, 0, &self.letters).is_err() {
            return;
        }
        let scale = f64::from(look.far * REACH / scene::RADIUS);
        self.quads.clear();
        self.quads.extend(quads.iter().enumerate().map(|(index, quad)| {
            let uvs = gpu::corner_uvs(index);
            // The game takes the corners the other way round.
            let order = [0usize, 3, 2, 1];
            let place = |c: usize| std::array::from_fn(|i| look.camera[i] + f64::from(quad.corners[c][i]) * scale);
            PipelineQuad::new(order.map(place), order.map(|c| uvs[c]), u32::MAX)
        }));
        // Refused only for a pipeline a resource reload replaced; the next frame has the new one.
        let _ = draw.pipeline_quads(pipeline, &self.quads);
    }

    /// Forgets the time of the last frame, so nothing jumps when the letters come back.
    pub fn rest(&mut self) {
        self.last_draw = None;
    }

    /// The line for the HUD, when that is on: (text, corner index).
    pub fn hud_line(&self) -> Option<(String, usize)> {
        let corner = ["top_left", "top_right", "bottom_left", "bottom_right"]
            .iter()
            .position(|c| *c == self.cfg.hud)?;
        if !self.active || !self.cfg.shown {
            return None;
        }
        let (lyrics, at) = self.current(Instant::now())?;
        Some((scene::current_text(&self.cfg, &lyrics, at)?, corner))
    }

    fn status(&self) -> String {
        if self.no_playerctl {
            "playerctl is not installed".to_owned()
        } else {
            self.found.describe().to_owned()
        }
    }

    fn song(&self) -> String {
        self.now_playing.as_ref().map_or_else(
            || "nothing".to_owned(),
            |n| if n.artist.is_empty() { n.title.clone() } else { format!("{} - {}", n.artist, n.title) },
        )
    }

    /// The settings screen's drawing.
    pub fn screen(&mut self, size: [f32; 2], mouse: [f32; 2], measure: &dyn Fn(&str) -> f32) -> Vec<Draw> {
        let (status, song) = (self.status(), self.song());
        let fonts = self.fonts.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let info = Info { song: &song, status: &status, players: &self.players, fonts: &fonts };
        self.ui.render(&self.cfg, size, mouse, &info, measure)
    }

    pub fn press(&mut self, mouse: [f32; 2]) {
        let effect = self.ui.press(&mut self.cfg, mouse, &self.players);
        self.apply(effect);
    }

    fn apply(&mut self, effect: Effect) {
        match effect {
            Effect::None => {}
            // A held slider writes the file when it is let go.
            Effect::Changed => {
                if !self.ui.sliding() {
                    self.save();
                }
            }
            Effect::LookUpAgain => {
                if let Some(service) = &self.service {
                    service.refetch();
                }
            }
            Effect::ReloadFile => self.reload(),
            Effect::Close => self.close_asked = true,
        }
    }

    pub fn dragged(&mut self, mouse: [f32; 2]) {
        self.ui.dragged(&mut self.cfg, mouse);
    }

    pub fn released(&mut self) {
        if self.ui.released() {
            self.save();
        }
    }

    pub fn wheel(&mut self, steps: f64) {
        self.ui.wheel(steps);
    }

    /// True when the screen used the key.
    pub fn key(&mut self, key: &str) -> bool {
        let (used, effect) = self.ui.key(&mut self.cfg, key);
        self.apply(effect);
        used
    }

    pub fn typed(&mut self, c: char) {
        self.ui.typed(c);
    }

    pub fn close(&mut self) {
        self.close_asked = true;
    }
}
