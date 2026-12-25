//! Where the game's code is running, so an error can say more than a function name, and what to do
//! with an error once it has happened.
//!
//! GameMaker's error box has an "Ignore" button that drops the rest of that piece of code and plays
//! on. A phone has no box to press, so for any game but the one with its own error handling that is
//! what happens here, with one line in the log for each distinct fault. A failed cosmetic call
//! (drawing, surfaces, sound) costs only itself: the code around it carries on.

use crate::{
    game::{Game, GetAsset},
    gml::{self, mappings, Error, Value},
};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Script(i32),
    Event { object: i32, kind: usize, number: usize, action: usize },
    InstanceCreation { object: i32 },
    RoomCreation,
}

#[derive(Default)]
pub struct Places {
    /// Outermost first. An entry stays when its code fails, so the list says where the error
    /// happened until whoever handles the error cuts it back.
    stack: Vec<Place>,
    /// The engine function that failed.
    function: Option<&'static str>,
    reported: HashSet<String>,
}

impl Places {
    pub fn enter(&mut self, place: Place) -> usize {
        self.stack.push(place);
        self.stack.len() - 1
    }

    pub fn leave(&mut self, depth: usize) {
        self.stack.truncate(depth);
    }
}

/// The most places an error names. Deep recursion would otherwise fill the log.
const MAX_NAMED: usize = 6;

const COSMETIC: [&str; 16] = [
    "draw_", "surface_", "sprite_", "background_", "texture_", "d3d_", "part_", "effect_", "font_", "screen_",
    "sound_", "tile_", "window_", "display_", "transition_", "external_call",
];

fn is_cosmetic(function: &str) -> bool {
    COSMETIC.iter().any(|prefix| function.starts_with(prefix))
}

/// What a failed call answers: -1 where GameMaker uses that for "no such thing", 0 elsewhere.
fn failed_value(function: &str) -> Value {
    let makes_something = function.contains("_create") || function.contains("_add") || function.contains("_duplicate");
    if makes_something { (-1).into() } else { 0.into() }
}

fn event_name(kind: usize) -> &'static str {
    const NAMES: [&str; 12] = [
        "create", "destroy", "alarm", "step", "collision", "keyboard", "mouse", "other", "draw", "key press",
        "key release", "trigger",
    ];
    NAMES.get(kind).copied().unwrap_or("unknown")
}

impl Game {
    fn describe_place(&self, place: &Place) -> String {
        let object = |id: i32| match self.assets.objects.get_asset(id) {
            Some(object) => object.name.to_string(),
            None => format!("object {id}"),
        };
        match *place {
            Place::Script(id) => match self.assets.scripts.get_asset(id) {
                Some(script) => format!("script {}", script.name),
                None => format!("script {id}"),
            },
            Place::Event { object: id, kind, number, action } => {
                format!("{} {} event {}, action {}", object(id), event_name(kind), number, action + 1)
            },
            Place::InstanceCreation { object: id } => format!("creation code of an {}", object(id)),
            Place::RoomCreation => "room creation code".into(),
        }
    }

    /// " in draw_x, script scrY, called from objZ step event 0, action 1 (room rmFoo)"
    pub fn error_place(&self) -> String {
        let mut names: Vec<String> = self.places.function.iter().map(|f| f.to_string()).collect();
        names.extend(self.places.stack.iter().rev().take(MAX_NAMED).map(|place| self.describe_place(place)));
        let room = match self.assets.rooms.get_asset(self.room.id) {
            Some(room) => room.name.to_string(),
            None => self.room.id.to_string(),
        };
        if names.is_empty() { format!(" (room {room})") } else { format!(" in {} (room {room})", names.join(" < ")) }
    }

    fn report_ignored(&mut self, error: &Error) {
        // By place, not by message: a message can carry a value that changes every frame.
        let place = self.error_place();
        if self.places.reported.insert(place.clone()) {
            eprintln!("[gml] error ignored: {error}{place}");
        }
        self.places.function = None;
    }

    /// Handles the error of an engine function: a cosmetic one is logged and answered, any other
    /// error goes on up.
    #[cold]
    pub(super) fn function_failed(&mut self, function: *const (), depth: usize, error: Error) -> gml::Result<Value> {
        // With places left over, the error comes from code this function ran, not from the function.
        if self.places.function.is_some() || self.places.stack.len() > depth {
            return Err(error)
        }
        let name = mappings::FUNCTIONS.entries().find(|(_, f)| f.addr() == function).map(|(name, _)| *name);
        self.places.function = Some(name.unwrap_or("unknown function"));
        match name {
            Some(name) if is_cosmetic(name) && !self.is_reloaded_game() => {
                self.report_ignored(&error);
                Ok(failed_value(name))
            },
            _ => Err(error),
        }
    }

    pub(super) fn call_depth(&self) -> usize {
        self.places.stack.len()
    }

    /// Runs one piece of the game's code. An error in it ends that piece and the game goes on.
    /// `None` means it failed.
    pub fn run_piece<T>(
        &mut self,
        place: Place,
        code: impl FnOnce(&mut Self) -> gml::Result<T>,
    ) -> gml::Result<Option<T>> {
        let depth = self.places.enter(place);
        let target = self.surface_target;
        let result = match code(self) {
            Ok(value) => Ok(Some(value)),
            // The caller reports it and needs the places.
            Err(error) if self.is_reloaded_game() => return Err(error),
            Err(error) => {
                self.report_ignored(&error);
                // It may have stopped between setting a surface as the target and resetting it.
                if target.is_none() && self.surface_target.is_some() {
                    self.surface_reset_target(&[])?;
                }
                Ok(None)
            },
        };
        self.places.leave(depth);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_can_fail_but_logic_can_not() {
        assert!(is_cosmetic("draw_surface_ext") && is_cosmetic("sprite_create_from_surface") && is_cosmetic("sound_play"));
        assert!(!is_cosmetic("instance_create") && !is_cosmetic("game_load") && !is_cosmetic("room_goto"));
    }

    #[test]
    fn a_failed_creation_answers_minus_one() {
        assert_eq!(i32::from(failed_value("surface_create")), -1);
        assert_eq!(i32::from(failed_value("draw_sprite")), 0);
    }

    #[test]
    fn a_failed_place_stays_until_it_is_handled() {
        let mut places = Places::default();
        let outer = places.enter(Place::RoomCreation);
        places.enter(Place::Script(3));
        assert_eq!(places.stack, [Place::RoomCreation, Place::Script(3)]);
        places.leave(outer);
        assert!(places.stack.is_empty());
    }

    #[test]
    fn every_function_has_its_own_name() {
        let f = mappings::FUNCTIONS.get("sprite_create_from_surface").unwrap();
        let name = mappings::FUNCTIONS.entries().find(|(_, g)| g.addr() == f.addr()).unwrap().0;
        assert_eq!(*name, "sprite_create_from_surface");
    }
}
