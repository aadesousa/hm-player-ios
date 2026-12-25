//! Pone en marcha la interfaz tactil que el propio juego dibuja.
//!
//! Desde The Last Beta 1.9.3 el juego trae su propia interfaz tactil en GML: el script
//! `DrawTouchControls` dibuja el joystick y los botones, y los scripts de accion leen los
//! toques con `mouse_check_button(mb_left)` contra zonas de la pantalla. No hacen falta
//! kernels nuevos: el motor ya entrega los toques como raton.
//!
//! Lo unico que falta es encender el interruptor del juego, `global.touch_control`, y ajustar
//! las opciones que el propio juego expone (visibilidad del raton, transparencia y cruceta).

use crate::{gml::Value, math::Real};
use std::sync::{Mutex, OnceLock};

/// Opciones vigentes. El launcher las cambia desde sus ajustes; el motor las lee en cada frame.
static OPTIONS: OnceLock<Mutex<GameTouchOptions>> = OnceLock::new();

fn store() -> &'static Mutex<GameTouchOptions> {
    OPTIONS.get_or_init(|| Mutex::new(GameTouchOptions::default()))
}

/// Opciones que hay que aplicar ahora mismo.
pub fn options() -> GameTouchOptions {
    *store().lock().unwrap()
}

/// Cambia las opciones. Se aplican en el siguiente frame.
pub fn set_options(options: GameTouchOptions) {
    *store().lock().unwrap() = options;
}

/// Enciende o apaga la interfaz tactil del juego.
pub fn set_enabled(enabled: bool) {
    store().lock().unwrap().enabled = enabled;
}

/// Ajusta la transparencia de los botones del juego, 0..1.
pub fn set_alpha(alpha: f32) {
    store().lock().unwrap().alpha = alpha.clamp(0.0, 1.0);
}

/// Muestra u oculta el puntero del raton del juego.
pub fn set_show_mouse(show: bool) {
    store().lock().unwrap().show_mouse = show;
}

/// Usa cruceta en vez del joystick del juego.
pub fn set_dpad(dpad: bool) {
    store().lock().unwrap().dpad = dpad;
}

/// Opciones que se aplican al juego. Cambian en caliente desde los ajustes del launcher.
#[derive(Clone, Copy, Debug)]
pub struct GameTouchOptions {
    /// Enciende la interfaz tactil del juego (`global.touch_control`).
    pub enabled: bool,
    /// Deja el puntero del raton visible (`global.touch_show_mouse`).
    pub show_mouse: bool,
    /// Transparencia de los botones, 0..1 (`global.touch_alpha`).
    pub alpha: f32,
    /// Cruceta en vez de joystick (`global.touch_cruceta`).
    pub dpad: bool,
}

impl Default for GameTouchOptions {
    fn default() -> Self {
        // Los valores de partida son los que trae el juego.
        // Apagada por defecto: el launcher dibuja sus propios controles, y encender los del juego
        // a la vez los pondria unos encima de otros. Se activa desde los ajustes cuando el jugador
        // prefiere la interfaz del juego, y entonces el launcher calla la suya.
        Self { enabled: false, show_mouse: false, alpha: 0.5, dpad: false }
    }
}

fn flag(value: bool) -> Value {
    Value::Real(Real::from(if value { 1.0 } else { 0.0 }))
}

/// Variables del juego que hay que fijar, en el orden en que se escriben.
const VARS: &[(&str, fn(&GameTouchOptions) -> Value)] = &[
    ("touch_control", |o| flag(o.enabled)),
    ("touch_show_mouse", |o| flag(o.show_mouse)),
    ("touch_alpha", |o| Value::Real(Real::from(o.alpha.clamp(0.0, 1.0) as f64))),
    ("touch_cruceta", |o| flag(o.dpad)),
];

/// Escribe las variables del juego que activan su interfaz tactil.
///
/// Se llama cuando el juego ya ha arrancado, y otra vez cuando el usuario cambia las opciones.
/// Si el juego no define alguna de las variables no pasa nada: se crea con el valor pedido y el
/// script del juego la leera igual.
pub fn apply(game: &mut crate::game::Game, options: GameTouchOptions) {
    for (name, value) in VARS {
        let args = [Value::Str((*name).into()), value(&options)];
        let _ = game.variable_global_set(&args);
    }
}

/// Lee una de las variables del juego, para comprobar que se aplico.
pub fn read(game: &mut crate::game::Game, name: &str) -> Option<f64> {
    let args = [Value::Str(name.into())];
    match game.variable_global_get(&args).ok()? {
        Value::Real(value) => Some(f64::from(value)),
        _ => None,
    }
}

/// Si el juego esta dibujando su propia interfaz tactil ahora mismo.
///
/// El launcher lo consulta para no poner sus controles encima de los del juego.
pub fn shows_own_overlay() -> bool {
    *ACTIVE.lock().unwrap()
}

static ACTIVE: Mutex<bool> = Mutex::new(false);

/// La llama el motor al entrar y salir de una sala de juego.
pub fn set_active(active: bool) {
    *ACTIVE.lock().unwrap() = active;
}