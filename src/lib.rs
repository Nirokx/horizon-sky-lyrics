//! Sky Lyrics: the words of the song you are playing, written in the sky.
//!
//! - `engine`: settings, lyric timing, the player and the lookup, the glyph atlas,
//!   layout and animation, the settings screen. No game types, and the tests.
//! - `state`: what the hooks share, and this frame's letters.
//! - this file: the hooks.
//!
//! The letters are quads of the mod's own render pipeline, drawn between the sky
//! and the terrain (`RenderLevelStage::AfterSky`): hills, trees and clouds are
//! drawn over them.

mod state;

use mod_api::client::fog::FogType;
use mod_api::{
    self, ClientHost, ClientHttpResponseEvent, ClientModifiers, ClientResourcesReloadedEvent, ClientSetupEvent,
    ClientTickPreEvent, ComputeFogColorEvent, Corner, Corners, EnvironmentValue, Flow, GuiLayer, GuiLayerDrawEvent,
    GuiLayerPlacement, Hooks, HttpOutcome, Identifier, InstanceDirectory, KeyConflictContext, KeyRegistration,
    PipelineBlend, RegisterGuiLayersEvent, RegisterRenderPipelinesEvent, Registrar, RegistrationContext,
    RenderLevelStage, RenderLevelStageEvent, RenderPipeline, ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent,
    ScreenMouseScrolledPreEvent, ScreenRenderPostEvent, SettingChangedEvent, SettingSpec, Text, WorldDepth,
};
use sky_lyrics_engine::gpu;
use sky_lyrics_engine::ui::Draw;
use state::{Look, State};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const ID: &str = "sky_lyrics";
const HUD_LAYER: &str = "sky_lyrics:hud";
const PIPELINE: &str = "sky_lyrics:letters";
const TOGGLE: &str = "toggle";
const MENU: &str = "menu";
/// The settings that are also on the mod's page in Options > Mods. The config
/// file keeps them, as every other setting; the page follows it.
const SHOWN: &str = "shown";
const ONLINE: &str = "online";

#[derive(Default)]
struct Mod {
    state: Mutex<State>,
    /// The camera is in lava or powder snow, where the game draws no sky.
    buried: AtomicBool,
    /// Whether each key was held at the last tick, to tell a press from a repeat.
    held: [AtomicBool; 2],
    /// What the page in Options > Mods was last seen or asked to show.
    page: Mutex<[Option<bool>; 2]>,
}

fn pipeline_id() -> Identifier {
    Identifier::parse(PIPELINE).expect("a valid id")
}

fn path_of(dir: &InstanceDirectory) -> Option<PathBuf> {
    match dir {
        #[cfg(unix)]
        InstanceDirectory::Unix(bytes) => {
            use std::os::unix::ffi::OsStringExt;
            Some(std::ffi::OsString::from_vec(bytes.clone()).into())
        }
        #[cfg(windows)]
        InstanceDirectory::Windows(units) => {
            use std::os::windows::ffi::OsStringExt;
            Some(std::ffi::OsString::from_wide(units).into())
        }
        _ => None,
    }
}

impl Mod {
    /// Never held across a call to the host, which may call another hook of this mod.
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn resolve_pipeline(&self, host: &dyn ClientHost) {
        let found = host.render_assets().render_pipeline(&pipeline_id());
        self.with(|s| {
            if let Err(error) = found {
                s.note(format!(
                    "Sky Lyrics: the words can't be drawn with this graphics driver or resource pack ({error:?})"
                ));
            }
            s.pipeline = found.ok();
        });
    }

    /// Brings the page in Options > Mods up to the settings, asking once per change.
    fn mirror(&self, host: &dyn ClientHost) {
        let values = self.with(|s| [s.cfg.shown, s.cfg.online]);
        let mut page = self.page.lock().unwrap_or_else(|e| e.into_inner());
        for ((key, value), last) in [SHOWN, ONLINE].into_iter().zip(values).zip(page.iter_mut()) {
            if host.setting_bool(key) != Some(value) && *last != Some(value) {
                host.set_setting(ID, key, if value { "true" } else { "false" });
            }
            *last = Some(value);
        }
    }

    /// Whether key `id` went down since the last tick.
    fn pressed(&self, host: &mut dyn ClientHost, id: &str, slot: usize) -> bool {
        let mut clicked = false;
        while host.consume_click(ID, id) {
            clicked = true;
        }
        // The key itself, not the mapping, which reads as up while a screen is open:
        // the press that closed the settings must not open them again.
        let down = host.mod_key(ID, id).is_some_and(|(key, _)| host.is_key_down(&key));
        let held = self.held[slot].swap(down, Ordering::Relaxed);
        clicked && !held
    }
}

fn ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(ID)
}

/// Whether the game draws an open sky over the player, as `Camera` decides it.
fn open_sky(host: &dyn ClientHost) -> bool {
    let overhead = host
        .client_session()
        .client_level()
        .and_then(|level| level.dimension_type(host))
        .is_some_and(|dimension| dimension.skybox == "overworld");
    let blind = host.local_player().and_then(|player| host.living(player.entity())).is_some_and(|living| {
        ["minecraft:blindness", "minecraft:darkness"]
            .iter()
            .any(|id| host.effect_key(id).is_some_and(|effect| living.potion_affected(host, effect)))
    });
    overhead && !blind
}

/// The sky's colour at `at`, warmed by a sunrise or sunset when there is one.
fn sky_colour(host: &dyn ClientHost, at: [f64; 3]) -> [f32; 3] {
    let level = host.client_session().client_level();
    let read = |name| level.and_then(|level| level.environment_value(host, name, at));
    let base = match read("visual/sky_color") {
        Some(EnvironmentValue::Rgb(rgb)) => rgb,
        _ => [0.47, 0.65, 1.0],
    };
    let Some(EnvironmentValue::Rgba([r, g, b, a])) = read("visual/sunrise_sunset_color") else {
        return base;
    };
    let k = (a * 0.7).clamp(0.0, 1.0);
    [base[0] + (r - base[0]) * k, base[1] + (g - base[1]) * k, base[2] + (b - base[2]) * k]
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, context: &RegistrationContext) {
        let game = context.instance_dir().ok().and_then(path_of).unwrap_or_default();
        self.with(|s| s.start(game));
        for (id, key) in [(TOGGLE, "key.keyboard.j"), (MENU, "key.keyboard.k")] {
            r.register_key_mapping(
                KeyRegistration::new(id, key)
                    .label(&format!("sky_lyrics.key.{id}"))
                    .context(KeyConflictContext::InGame)
                    .modifiers(ClientModifiers::default()),
            );
        }
        for key in [SHOWN, ONLINE] {
            let label = format!("sky_lyrics.setting.{key}");
            let spec = SettingSpec::toggle(key, &label, true).tooltip(format!("{label}.tooltip"));
            if let Err(error) = r.register_setting(spec) {
                self.with(|s| s.note(format!("Sky Lyrics: {error}")));
            }
        }
    }

    fn register_gui_layers(&self, _: &RegistrationContext, event: &mut RegisterGuiLayersEvent<'_>) {
        event.layers.push(GuiLayer { id: HUD_LAYER.into(), placement: GuiLayerPlacement::BelowAll });
    }

    fn register_render_pipelines(&self, _: &RegistrationContext, event: &mut RegisterRenderPipelinesEvent<'_>) {
        event.pipelines.push(
            RenderPipeline::new(pipeline_id(), pipeline_id(), PipelineBlend::Translucent, WorldDepth::Tested)
                .reads_buffer("field", gpu::FIELD_BYTES)
                .reads_buffer("letters", gpu::LETTERS_BYTES)
                .optional(),
        );
    }

    fn client_setup(&self, host: &mut dyn ClientHost, _: &mut ClientSetupEvent) {
        self.resolve_pipeline(host);
    }

    fn client_resources_reloaded(&self, host: &mut dyn ClientHost, _: &mut ClientResourcesReloadedEvent) {
        self.resolve_pipeline(host);
    }

    /// The keys, the screen, messages for the chat and the lookup's requests.
    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        self.mirror(host);
        let active = host.local_player().is_some();
        self.with(|s| s.set_active(active));
        if !active {
            return;
        }
        if self.pressed(host, TOGGLE, 0) {
            self.with(State::toggle);
        }
        if self.pressed(host, MENU, 1) {
            host.mod_screen_open(ID);
        }
        if self.with(State::take_close) {
            host.mod_screen_close(ID);
        }
        let open = ours(host);
        let (notes, requests) = self.with(|s| {
            s.sync_open(open);
            (s.take_notes(), s.take_requests())
        });
        for note in notes {
            let _ = host.chat_line(Text::literal(note));
        }
        for (token, url) in requests {
            if host.http_get(&url, token).is_err() {
                self.with(|s| s.answer(token, None));
            }
        }
    }

    fn client_http_response(&self, _: &mut dyn ClientHost, event: &mut ClientHttpResponseEvent<'_>) {
        let reply = match event.outcome {
            HttpOutcome::Response { status, body } => Some((*status, body.clone())),
            _ => None,
        };
        self.with(|s| s.answer(event.token, reply));
    }

    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        let Some(value) = host.setting_bool(event.key) else {
            return;
        };
        self.with(|s| {
            match event.key {
                SHOWN => s.cfg.shown = value,
                ONLINE => s.cfg.online = value,
                _ => return,
            }
            s.save();
        });
    }

    fn compute_fog_color(&self, _: &dyn ClientHost, event: &mut ComputeFogColorEvent<'_>) {
        let buried = matches!(event.fog_type, FogType::Lava | FogType::PowderSnow);
        self.buried.store(buried, Ordering::Relaxed);
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        if event.stage != RenderLevelStage::AfterSky {
            return;
        }
        let Some(view) = host.camera().filter(|_| self.with(|s| s.wanted())) else {
            self.with(State::rest);
            return;
        };
        let look = Look {
            camera: event.view.camera,
            yaw: view.yaw,
            pitch: view.pitch,
            far: view.far,
            sky: sky_colour(host, event.view.camera),
            open_sky: !self.buried.load(Ordering::Relaxed) && open_sky(host),
        };
        self.with(|s| s.draw(&look, event.draw));
    }

    /// The line being sung in a corner of the HUD, when that setting is on.
    fn gui_layer_draw(&self, host: &dyn ClientHost, event: &mut GuiLayerDrawEvent<'_>) {
        if event.layer != HUD_LAYER {
            return;
        }
        let Some((text, corner)) = self.with(|s| s.hud_line()) else {
            return;
        };
        let corner = Corner::ALL[corner];
        if !host.native_corner_shown(corner) {
            return;
        }
        let [width, height] = event.draw.size();
        let effects = host.hud_layer_bounds("minecraft:effects").map_or(0.0, |[_, y, _, h]| y + h);
        let line = event.draw.text_width(&text) + 6.0;
        let (x, y) = Corners::new(width, height, effects).place(corner, line, 12.0);
        event.draw.fill([x, y, line, 12.0], 0x7800_0000);
        event.draw.text(&text, [x + 3.0, y + 2.0], 0xFFFF_FFFF, true);
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if !ours(host) {
            return;
        }
        let (size, mouse) = (event.draw.size(), event.screen.mouse);
        let drawn = {
            let draw = &*event.draw;
            self.with(|s| s.screen(size, mouse, &|text| draw.text_width(text)))
        };
        for item in drawn {
            match item {
                Draw::Fill(rect, argb) => event.draw.fill(rect, argb),
                Draw::Text(text, at, rgb, shadow) => event.draw.text(&text, at, 0xFF00_0000 | rgb, shadow),
            }
        }
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        if event.button == 0 {
            self.with(|s| s.press(event.screen.mouse));
        }
        Flow::Cancel
    }

    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        _: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        self.with(State::released);
        Flow::Cancel
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        self.with(|s| s.dragged(event.screen.mouse));
        Flow::Cancel
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        self.with(|s| s.wheel(event.scroll[1]));
        Flow::Cancel
    }

    /// Fields first. Otherwise the menu key closes the screen and the game keeps Escape.
    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        if self.with(|s| s.key(event.key)) {
            return Flow::Cancel;
        }
        let menu = host
            .mod_key(ID, MENU)
            .is_some_and(|(key, with)| key == event.key && event.modifiers & with.bits == with.bits);
        if menu && !event.repeat {
            self.with(State::close);
            return Flow::Cancel;
        }
        Flow::Continue
    }

    /// Letters typed into a colour field or the font search.
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        self.with(|s| s.typed(event.c));
        Flow::Cancel
    }
}
