//! Hooks for driving the game from a test script. They do nothing unless their environment variable
//! is set, and they aren't built for phones.
//!
//! - `HM_PAD_FILE`: a file with the state of pad 0 as seven numbers, `buttons lt rt lx ly rx ry`.
//!   It's read once a step; the pad counts as connected while the file is there.
//! - `HM_GML_FILE`: a file with GML code, which is run at the start of a step and then deleted.

use crate::{
    game::Game,
    gml::{self, Context},
    instance::Instance,
    pad::{self, PadState},
};
use std::{path::PathBuf, sync::OnceLock};

fn variable(cell: &'static OnceLock<Option<PathBuf>>, name: &str) -> Option<&'static PathBuf> {
    cell.get_or_init(|| std::env::var_os(name).map(PathBuf::from)).as_ref()
}

fn parse_pad(text: &str) -> Option<PadState> {
    let values: Vec<i32> = text.split_whitespace().map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [buttons, lt, rt, lx, ly, rx, ry] = values[..] else { return None };
    Some(PadState {
        connected: true,
        buttons: buttons as u16,
        lt: lt as u8,
        rt: rt as u8,
        lx: lx as i16,
        ly: ly as i16,
        rx: rx as i16,
        ry: ry as i16,
    })
}

/// Called at the start of every step.
pub fn step(game: &mut Game) -> gml::Result<()> {
    static PAD: OnceLock<Option<PathBuf>> = OnceLock::new();
    static CODE: OnceLock<Option<PathBuf>> = OnceLock::new();

    if let Some(path) = variable(&PAD, "HM_PAD_FILE") {
        match std::fs::read_to_string(path) {
            // a file that is only half written keeps the last state
            Ok(text) => {
                if let Some(state) = parse_pad(&text) {
                    pad::set_state(state)
                }
            },
            Err(_) => pad::set_state(PadState::default()),
        }
    }

    if let Some(path) = variable(&CODE, "HM_GML_FILE") {
        if let Ok(code) = std::fs::read(path) {
            let _ = std::fs::remove_file(path);
            match game.compiler.compile(&code) {
                Ok(code) => {
                    let instance = game.room.instance_list.insert_dummy(Instance::new_dummy(None));
                    let result = game.execute(&code, &mut Context::with_single_instance(instance));
                    game.room.instance_list.remove_dummy(instance);
                    result?;
                },
                Err(e) => eprintln!("[test] {}", e.message),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_file_format() {
        let state = parse_pad("4096 0 255 -32768 32767 0 0\n").unwrap();
        assert!(state.connected && state.buttons == 4096 && state.rt == 255 && state.lx == -32768 && state.ly == 32767);
        assert!(parse_pad("4096 0 255").is_none() && parse_pad("").is_none());
    }
}
