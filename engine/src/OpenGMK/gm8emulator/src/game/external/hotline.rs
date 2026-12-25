//! Built-in replacements for the DLLs that ship with Hotline Miami.
//!
//! - `bgm.dll` (music, a wrapper around BASS): plays the `.ogg` files through our own mixer.
//! - `GMXInput.dll` (a thin XInput wrapper): reads `crate::pad`.
//! - `Steamworks.dll`, `AlienInMiami.dll` (Alienware lights), and the DLLs only mentioned by unused
//!   scripts (CleanMem, Oddio, vcapture): harmless constant answers.
//!
//! The wrapper scripts call `show_error` when a bgm function returns 0, so failures here are logged
//! and reported as success: a missing song must not put a dialog in front of the game.

use super::dll::{ExternalSignature, ValueType};
use crate::{
    game::audio::{
        bgm::{self, Control, OggStream},
        AudioManager,
    },
    gml,
    pad::{self, button},
};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Component, Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HotlineFn {
    Bgm(BgmFn),
    Pad(PadFn),
    Real(f64),
    EmptyStr,
}

/// The `...ById` and `...ByFname` variants share an entry; the type of the argument tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgmFn {
    Close,
    Load,
    Unload,
    IsLoaded,
    Play,
    Stop,
    Pause,
    Unpause,
    IsPlaying,
    GetLen,
    GetPos,
    GetAttr,
    GetAttrTypeLast,
    SetAttr,
    FadeVol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadFn {
    CheckButton,
    ButtonState,
    CtrlState,
    LeftThumbX,
    LeftThumbY,
    RightThumbX,
    RightThumbY,
    LeftTrigger,
    RightTrigger,
    SetRumble,
}

/// What `XInputGetState` returns when nothing is plugged in.
const ERROR_DEVICE_NOT_CONNECTED: f64 = 1167.0;

/// What `bgm_GetAttr` returns on failure.
const BAD_ATTR: &str = "-1000000";

struct Song {
    name: String,
    path: Option<PathBuf>,
    /// 0 to 100.
    volume: f64,
    looping: bool,
    /// Present from the first `bgm_Play` on.
    control: Option<Arc<Control>>,
}

impl Song {
    fn active(&self) -> Option<&Control> {
        self.control.as_deref().filter(|c| c.active())
    }

    fn stop(&mut self) {
        if let Some(control) = self.control.take() {
            control.stop();
        }
    }
}

pub struct HotlineRuntime {
    songs: BTreeMap<i32, Song>,
    last_id: i32,
    /// The song played last. The game can hold a stale id after `game_load`.
    current: i32,
    /// Volume of the song played last. New songs start with it, since the game only sets the volume
    /// after `bgm_Play` and would otherwise start every song with a burst at full volume.
    last_volume: f64,
    global_volume: f64,
    attr_is_number: bool,
    logged: HashSet<String>,
}

impl HotlineRuntime {
    pub fn new() -> Self {
        Self {
            songs: BTreeMap::new(),
            last_id: 0,
            current: 0,
            last_volume: 100.0,
            global_volume: 100.0,
            attr_is_number: false,
            logged: HashSet::new(),
        }
    }

    fn log_once(&mut self, message: String) {
        if !self.logged.contains(&message) {
            eprintln!("[hotline] {message}");
            self.logged.insert(message);
        }
    }

    /// Finds our replacement for a function, or None if the DLL isn't one of the game's.
    pub fn lookup(&mut self, signature: &ExternalSignature) -> Option<HotlineFn> {
        let symbol = signature.symbol.as_str();
        let function = match dll_name(&signature.dll).as_str() {
            "bgm.dll" => bgm_function(symbol),
            "gmxinput.dll" => pad_function(symbol),
            "steamworks.dll" => steam_function(symbol),
            "alieninmiami.dll" | "cleanmem.dll" | "oddio.dll" | "vcapture.dll" => match signature.type_return {
                ValueType::Real => Some(HotlineFn::Real(0.0)),
                ValueType::Str => Some(HotlineFn::EmptyStr),
            },
            _ => return None,
        };
        Some(function.unwrap_or_else(|| self.unknown(signature)))
    }

    /// Answer for a function nobody implements: logged once, then 0 or an empty string.
    pub fn unknown(&mut self, signature: &ExternalSignature) -> HotlineFn {
        self.log_once(format!("no replacement for {} in {}", signature.symbol, dll_name(&signature.dll)));
        match signature.type_return {
            ValueType::Real => HotlineFn::Real(0.0),
            ValueType::Str => HotlineFn::EmptyStr,
        }
    }

    pub fn call(
        &mut self,
        function: HotlineFn,
        args: &[gml::Value],
        audio: &AudioManager,
        directory: &Path,
    ) -> gml::Value {
        match function {
            HotlineFn::Bgm(function) => self.call_bgm(function, args, audio, directory),
            HotlineFn::Pad(function) => call_pad(function, args).into(),
            HotlineFn::Real(value) => value.into(),
            HotlineFn::EmptyStr => "".to_string().into(),
        }
    }

    fn call_bgm(
        &mut self,
        function: BgmFn,
        args: &[gml::Value],
        audio: &AudioManager,
        directory: &Path,
    ) -> gml::Value {
        let id = args.get(0).and_then(|arg| self.find(arg));
        match function {
            BgmFn::Close => {
                self.songs.values_mut().for_each(Song::stop);
                self.songs.clear();
                1.0.into()
            },
            BgmFn::Load => f64::from(self.load(&text(args, 0), directory)).into(),
            BgmFn::Unload => {
                if let Some(mut song) = id.and_then(|id| self.songs.remove(&id)) {
                    song.stop();
                }
                1.0.into()
            },
            BgmFn::IsLoaded => f64::from(u8::from(self.find_exact(args).is_some())).into(),
            BgmFn::Play => {
                if let Some(id) = id {
                    self.play(id, number(args, 1) != 0.0, audio);
                }
                1.0.into()
            },
            BgmFn::Stop => {
                if let Some(song) = id.and_then(|id| self.songs.get_mut(&id)) {
                    song.stop();
                }
                1.0.into()
            },
            BgmFn::Pause | BgmFn::Unpause => {
                if let Some(control) = id.and_then(|id| self.songs.get(&id)).and_then(Song::active) {
                    control.set_paused(function == BgmFn::Pause);
                }
                1.0.into()
            },
            BgmFn::IsPlaying => match id.and_then(|id| self.songs.get(&id)).and_then(Song::active) {
                Some(control) if control.paused() => 2.0,
                Some(_) => 1.0,
                None => 0.0,
            }
            .into(),
            // Both in whole seconds, as the DLL returns them.
            BgmFn::GetLen => id
                .and_then(|id| self.songs.get(&id)?.path.as_deref())
                .and_then(|path| bgm::length_seconds(path).ok())
                .map_or(0.0, f64::floor)
                .into(),
            BgmFn::GetPos => id
                .and_then(|id| self.songs.get(&id)?.active())
                .map_or(0.0, |control| control.position_seconds().floor())
                .into(),
            BgmFn::GetAttr => {
                let value = self.get_attr(id, args);
                self.attr_is_number = value.as_deref().is_some_and(|v| v.parse::<f64>().is_ok());
                value.unwrap_or_else(|| BAD_ATTR.to_string()).into()
            },
            BgmFn::GetAttrTypeLast => f64::from(u8::from(self.attr_is_number)).into(),
            BgmFn::SetAttr => {
                self.set_attr(id, args);
                1.0.into()
            },
            BgmFn::FadeVol => {
                // Unused by the game; jumps straight to the target.
                if let Some(id) = id {
                    self.set_volume(id, number(args, 1));
                }
                1.0.into()
            },
        }
    }

    fn find_exact(&self, args: &[gml::Value]) -> Option<i32> {
        match args.get(0)? {
            gml::Value::Real(id) => Some(id.round().to_i32()).filter(|id| self.songs.contains_key(id)),
            gml::Value::Str(_) => {
                let name = text(args, 0);
                self.songs.iter().find(|(_, song)| song.name.eq_ignore_ascii_case(&name)).map(|(id, _)| *id)
            },
        }
    }

    /// The song an argument means. An id we don't know is taken for the song now playing.
    fn find(&self, arg: &gml::Value) -> Option<i32> {
        self.find_exact(std::slice::from_ref(arg)).or(match arg {
            gml::Value::Real(id) if id.round().to_i32() > 0 => Some(self.current).filter(|id| self.songs.contains_key(id)),
            _ => None,
        })
    }

    /// Always returns a usable id: a song whose file is missing is just silent.
    fn load(&mut self, name: &str, directory: &Path) -> i32 {
        let path = resolve_path(name, directory);
        if path.is_none() {
            self.log_once(format!("music file not found: {name}"));
        }
        self.last_id += 1;
        self.songs.insert(self.last_id, Song {
            name: name.to_string(),
            path,
            volume: self.last_volume,
            looping: false,
            control: None,
        });
        self.last_id
    }

    /// Plays from the start. The DLL would mix several songs, but the game only ever wants one: where
    /// it loses the id of the old song (a restart of the SWAT level), the two would play on together.
    fn play(&mut self, id: i32, looping: bool, audio: &AudioManager) {
        self.songs.values_mut().for_each(Song::stop);
        self.current = id;
        let Some(song) = self.songs.get_mut(&id) else { return };
        song.looping = looping;
        let Some(path) = song.path.clone() else { return };
        let control = Arc::new(Control::new(gain(song.volume, self.global_volume), looping));
        match OggStream::open(&path, control.clone()) {
            Ok(stream) => {
                song.control = Some(control);
                audio.play_bgm(stream, song.control.clone().unwrap());
            },
            Err(e) => self.log_once(format!("can't play {}: {e}", path.display())),
        }
    }

    fn set_volume(&mut self, id: i32, volume: f64) {
        if let Some(song) = self.songs.get_mut(&id) {
            song.volume = volume.clamp(0.0, 100.0);
            self.last_volume = song.volume;
            if let Some(control) = &song.control {
                control.set_volume(gain(song.volume, self.global_volume));
            }
        }
    }

    fn set_attr(&mut self, id: Option<i32>, args: &[gml::Value]) {
        let name = text(args, 1).to_ascii_lowercase();
        let value = number(args, 2);
        match (name.as_str(), id) {
            ("cvolume", Some(id)) => self.set_volume(id, value),
            ("cvolume", None) => (),
            ("loop", Some(id)) => {
                if let Some(song) = self.songs.get_mut(&id) {
                    song.looping = value != 0.0;
                    if let Some(control) = &song.control {
                        control.set_looping(song.looping);
                    }
                }
            },
            ("volume", _) => {
                self.global_volume = value.clamp(0.0, 100.0);
                for song in self.songs.values() {
                    if let Some(control) = &song.control {
                        control.set_volume(gain(song.volume, self.global_volume));
                    }
                }
            },
            // The game's scripts never set anything but cVolume.
            _ => self.log_once(format!("music attribute {name} is not implemented")),
        }
    }

    fn get_attr(&mut self, id: Option<i32>, args: &[gml::Value]) -> Option<String> {
        let name = text(args, 1).to_ascii_lowercase();
        let song = id.and_then(|id| self.songs.get(&id));
        match (name.as_str(), song) {
            ("cvolume", Some(song)) => Some(song.volume.to_string()),
            ("loop", Some(song)) => Some(u8::from(song.looping).to_string()),
            ("filename", Some(song)) => Some(song.name.clone()),
            ("id", Some(_)) => id.map(|id| id.to_string()),
            ("volume", _) => Some(self.global_volume.to_string()),
            _ => {
                self.log_once(format!("music attribute {name} is not implemented"));
                None
            },
        }
    }
}

fn gain(volume: f64, global: f64) -> f32 {
    (volume * global / 10000.0) as f32
}

fn number(args: &[gml::Value], index: usize) -> f64 {
    match args.get(index) {
        Some(gml::Value::Real(x)) => (*x).into(),
        // Attribute values arrive as strings.
        Some(gml::Value::Str(_)) => text(args, index).trim().parse().unwrap_or(0.0),
        None => 0.0,
    }
}

fn text(args: &[gml::Value], index: usize) -> String {
    match args.get(index) {
        Some(gml::Value::Str(s)) => String::from_utf8_lossy(s.as_ref()).into_owned(),
        _ => String::new(),
    }
}

/// Lower-case file name of a DLL given with either kind of slash.
fn dll_name(dll: &str) -> String {
    dll.rsplit(|c| c == '\\' || c == '/').next().unwrap_or(dll).trim().to_ascii_lowercase()
}

fn bgm_function(symbol: &str) -> Option<HotlineFn> {
    let base = symbol.strip_suffix("ByFname").or_else(|| symbol.strip_suffix("ById")).unwrap_or(symbol);
    Some(HotlineFn::Bgm(match base {
        "bgm_Close" => BgmFn::Close,
        "bgm_Load" | "bgm_LoadStream" | "bgm_LoadSample" | "bgm_LoadMod" | "bgm_LoadNetStream" => BgmFn::Load,
        "bgm_Unload" => BgmFn::Unload,
        "bgm_IsLoaded" => BgmFn::IsLoaded,
        "bgm_Play" => BgmFn::Play,
        "bgm_Stop" => BgmFn::Stop,
        "bgm_Pause" => BgmFn::Pause,
        "bgm_Unpause" => BgmFn::Unpause,
        "bgm_IsPlaying" => BgmFn::IsPlaying,
        "bgm_GetLen" => BgmFn::GetLen,
        "bgm_GetPos" => BgmFn::GetPos,
        "bgm_GetAttr" => BgmFn::GetAttr,
        "bgm_GetAttrTypeLast" => BgmFn::GetAttrTypeLast,
        "bgm_SetAttr" => BgmFn::SetAttr,
        "bgm_FadeVol" => BgmFn::FadeVol,
        "bgm_Init" | "bgm_SetReportErrors" => return Some(HotlineFn::Real(1.0)),
        // Order and row only mean something for tracker modules.
        "bgm_GetOrder" | "bgm_GetRow" | "bgm_VolIsFading" => return Some(HotlineFn::Real(0.0)),
        "bgm_Error" => return Some(HotlineFn::EmptyStr),
        _ => return None,
    }))
}

fn pad_function(symbol: &str) -> Option<HotlineFn> {
    Some(HotlineFn::Pad(match symbol {
        "checkButton" => PadFn::CheckButton,
        "getButtonState" => PadFn::ButtonState,
        "getCtrlState" => PadFn::CtrlState,
        "leftThumbX" => PadFn::LeftThumbX,
        "leftThumbY" => PadFn::LeftThumbY,
        "rightThumbX" => PadFn::RightThumbX,
        "rightThumbY" => PadFn::RightThumbY,
        "leftTrigger" => PadFn::LeftTrigger,
        "rightTrigger" => PadFn::RightTrigger,
        "setRumble" => PadFn::SetRumble,
        _ => return None,
    }))
}

/// Steam that starts fine but never has anything to say. The game ignores every result but the
/// strings and scores it would draw on a leaderboard.
fn steam_function(symbol: &str) -> Option<HotlineFn> {
    match symbol {
        "SteamInit" => Some(HotlineFn::Real(1.0)),
        "SteamGetNameForPosition" => Some(HotlineFn::EmptyStr),
        "SteamShutdown"
        | "SteamRunCallbacks"
        | "SteamStoreStats"
        | "SteamSetAchievement"
        | "SteamSetStatInt"
        | "SteamSetStat"
        | "SteamFindLeaderboard"
        | "SteamUploadScore"
        | "SteamDownloadScores"
        | "SteamGetScoreForPosition"
        | "SteamGetGlobalRankForPosition"
        | "SteamResetAllStats"
        | "SteamIncreaseStat"
        | "SteamCheckFinal" => Some(HotlineFn::Real(0.0)),
        _ => None,
    }
}

/// The game switches to pad controls at start-up if a file called `xbox` exists, and first asks a
/// keyboard-only question about Steam unless `steamon` or `steamoff` does. Creates both, so a pad is
/// enough to play from the first screen on. Does nothing for other games.
pub fn enable_pad_mode(directory: &Path) {
    let exists = |name: &str| find_ignoring_case(&directory.join(name)).is_some();
    if !exists("GMXInput.dll") && !exists("HorseSteppin.ogg") {
        return
    }
    let create = |name: &str| {
        if let Err(e) = std::fs::write(directory.join(name), b"") {
            eprintln!("[hotline] can't create {name}: {e}");
        }
    };
    if !exists("xbox") {
        create("xbox");
    }
    if !exists("steamon") && !exists("steamoff") {
        create("steamoff");
    }
}

/// The game only reads the left stick; the D-pad acts as that stick pushed all the way.
fn dpad_or_stick(state: pad::PadState, negative: u16, positive: u16, stick: i16) -> f64 {
    match (state.buttons & negative != 0, state.buttons & positive != 0) {
        (true, false) => i16::MIN.into(),
        (false, true) => i16::MAX.into(),
        _ => stick.into(),
    }
}

/// GMXInput.dll passes the XInput state through untouched: no deadzone, Y up-positive, buttons as
/// the XInput bit mask, triggers 0 to 255. Checked against its disassembly. The one addition is the
/// D-pad.
fn call_pad(function: PadFn, args: &[gml::Value]) -> f64 {
    let index = number(args, 0);
    let state = if index.trunc() == 0.0 { pad::state() } else { pad::PadState::default() };
    match function {
        PadFn::CheckButton => f64::from(u8::from(state.buttons & number(args, 1) as i64 as u16 != 0)),
        PadFn::ButtonState => state.buttons.into(),
        PadFn::CtrlState => {
            if state.connected {
                0.0
            } else {
                ERROR_DEVICE_NOT_CONNECTED
            }
        },
        PadFn::LeftThumbX => dpad_or_stick(state, button::DPAD_LEFT, button::DPAD_RIGHT, state.lx),
        PadFn::LeftThumbY => dpad_or_stick(state, button::DPAD_DOWN, button::DPAD_UP, state.ly),
        PadFn::RightThumbX => state.rx.into(),
        PadFn::RightThumbY => state.ry.into(),
        PadFn::LeftTrigger => state.lt.into(),
        PadFn::RightTrigger => state.rt.into(),
        PadFn::SetRumble => {
            if index.trunc() == 0.0 {
                pad::set_rumble(number(args, 1) as i64 as u16, number(args, 2) as i64 as u16);
            }
            index
        },
    }
}

/// Finds a file the game names in Windows style: either slash, any case, and possibly with a
/// directory that doesn't exist here (then the file is looked for next to the exe).
fn resolve_path(name: &str, directory: &Path) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let given = Path::new(&name);
    let full = if given.is_absolute() { given.to_path_buf() } else { directory.join(given) };
    find_ignoring_case(&full).or_else(|| find_ignoring_case(&directory.join(given.file_name()?)))
}

fn find_ignoring_case(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf())
    }
    // Directories are only listed below the part that exists as written: on iOS the ones above the
    // app's own can't be read.
    let mut found = PathBuf::new();
    for component in path.components() {
        let next = found.join(component);
        if matches!(component, Component::Normal(_)) && !next.exists() {
            let wanted = component.as_os_str().to_str()?.to_lowercase();
            let listed = if found.as_os_str().is_empty() { Path::new(".") } else { found.as_path() };
            let entry = std::fs::read_dir(listed)
                .ok()?
                .flatten()
                .find(|entry| entry.file_name().to_str().is_some_and(|n| n.to_lowercase() == wanted))?;
            found.push(entry.file_name());
        } else {
            found = next;
        }
    }
    found.is_file().then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        game::external::{dll::CallConv, Call, ExternalManager},
        pad::{hm_get_rumble, hm_set_pad, TEST_LOCK},
    };

    fn signature(dll: &str, symbol: &str, returns: ValueType) -> ExternalSignature {
        ExternalSignature {
            dll: dll.into(),
            symbol: symbol.into(),
            call_conv: CallConv::Cdecl,
            type_args: Vec::new(),
            type_return: returns,
        }
    }

    fn pad_call(symbol: &str, args: &[f64]) -> f64 {
        let args: Vec<gml::Value> = args.iter().map(|x| (*x).into()).collect();
        match pad_function(symbol) {
            Some(HotlineFn::Pad(function)) => call_pad(function, &args),
            _ => panic!("{symbol} is not a pad function"),
        }
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("hotline-{name}-{}", std::process::id()));
            std::fs::create_dir_all(path.join("Music")).unwrap();
            std::fs::copy(bgm::TEST_OGG, path.join("HorseSteppin.ogg")).unwrap();
            std::fs::copy(bgm::TEST_OGG, path.join("Music/Deep Cover.ogg")).unwrap();
            Self(path)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn pad_values_match_gmxinput() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        hm_set_pad(true, button::START | button::Y, 200, 3, -32768, 32767, 12000, -12000);
        assert_eq!(pad_call("getCtrlState", &[0.0]), 0.0);
        assert_eq!(pad_call("getButtonState", &[0.0]), f64::from(0x8010));
        // The game's getid() turns 5 into 16 (start), 11 into 4096 (A) and 14 into 32768 (Y).
        assert_eq!(pad_call("checkButton", &[0.0, 16.0]), 1.0);
        assert_eq!(pad_call("checkButton", &[0.0, 32768.0]), 1.0);
        assert_eq!(pad_call("checkButton", &[0.0, 4096.0]), 0.0);
        assert_eq!(pad_call("leftThumbX", &[0.0]), -32768.0);
        assert_eq!(pad_call("leftThumbY", &[0.0]), 32767.0);
        assert_eq!(pad_call("rightThumbX", &[0.0]), 12000.0);
        assert_eq!(pad_call("rightThumbY", &[0.0]), -12000.0);
        assert_eq!(pad_call("leftTrigger", &[0.0]), 200.0);
        assert_eq!(pad_call("rightTrigger", &[0.0]), 3.0);
        // The D-pad wins over the stick.
        hm_set_pad(true, button::DPAD_LEFT | button::DPAD_DOWN, 200, 3, 500, 500, 0, 0);
        assert_eq!((pad_call("leftThumbX", &[0.0]), pad_call("leftThumbY", &[0.0])), (-32768.0, -32768.0));
        // Only pad 0 exists.
        assert_eq!(pad_call("getCtrlState", &[1.0]), 1167.0);
        assert_eq!(pad_call("leftThumbX", &[1.0]), 0.0);

        assert_eq!(pad_call("setRumble", &[0.0, 65535.0, 100.0]), 0.0);
        assert_eq!(pad_call("setRumble", &[1.0, 5.0, 5.0]), 1.0);
        let (mut left, mut right) = (0, 0);
        hm_get_rumble(&mut left, &mut right);
        assert_eq!((left, right), (65535, 100));

        hm_set_pad(false, 0, 0, 0, 0, 0, 0, 0);
        assert_eq!(pad_call("getCtrlState", &[0.0]), 1167.0);
        assert_eq!(pad_call("checkButton", &[0.0, 16.0]), 0.0);
        pad::set_rumble(0, 0);
    }

    #[test]
    fn paths_match_any_case_and_slash() {
        let dir = Dir::new("paths");
        let song = dir.0.join("HorseSteppin.ogg");
        let windows = |tail: &str| format!("{}{tail}", dir.0.display());
        assert_eq!(resolve_path(&windows("\\HorseSteppin.ogg"), &dir.0), Some(song.clone()));
        assert_eq!(resolve_path(&windows("\\horsesteppin.OGG"), &dir.0), Some(song.clone()));
        assert_eq!(resolve_path("HORSESTEPPIN.ogg", &dir.0), Some(song.clone()));
        assert_eq!(resolve_path("C:\\Games\\Hotline\\horseSteppin.ogg", &dir.0), Some(song));
        assert_eq!(resolve_path("mUSIC\\deep cover.ogg", &dir.0), Some(dir.0.join("Music/Deep Cover.ogg")));
        assert_eq!(resolve_path(&windows("\\Bridal.ogg"), &dir.0), None);
        assert_eq!(resolve_path("Music", &dir.0), None);
        assert_eq!(resolve_path("", &dir.0), None);
    }

    #[test]
    fn pad_mode_files_are_only_made_for_this_game() {
        let dir = Dir::new("padmode");
        enable_pad_mode(&dir.0);
        assert!(dir.0.join("xbox").is_file() && dir.0.join("steamoff").is_file());
        std::fs::rename(dir.0.join("steamoff"), dir.0.join("steamon")).unwrap();
        enable_pad_mode(&dir.0);
        assert!(!dir.0.join("steamoff").exists());

        let other = dir.0.join("Music");
        enable_pad_mode(&other);
        assert!(!other.join("xbox").exists());
    }

    /// Goes through the calls `sxeasy_init`, `sxeasy_play` and `sxeasy_setVolume` make.
    #[test]
    fn music_follows_the_game_scripts() {
        let dir = Dir::new("bgm");
        let audio = AudioManager::new(false, false);
        let mut hotline = HotlineRuntime::new();
        let mut call = |symbol: &str, args: &[gml::Value]| {
            let function = hotline.lookup(&signature("C:\\Hotline\\bgm.dll", symbol, ValueType::Real)).unwrap();
            hotline.call(function, args, &audio, &dir.0)
        };
        let text = |s: &str| gml::Value::from(s.to_string());
        let real = |v: gml::Value| f64::from(v);

        assert_eq!(real(call("bgm_Init", &[])), 1.0);
        // The first song: currentsong is still "".
        assert_eq!(real(call("bgm_StopByFname", &[text("")])), 1.0);
        assert_eq!(real(call("bgm_IsLoadedByFname", &[text("")])), 0.0);
        let first = call("bgm_LoadStream", &[text("horsesteppin.ogg"), 0.0.into()]);
        assert_eq!(real(call("bgm_IsPlayingById", &[first.clone()])), 0.0);
        assert_eq!(real(call("bgm_PlayById", &[first.clone(), 1.0.into()])), 1.0);
        assert_eq!(real(call("bgm_IsPlayingById", &[first.clone()])), 1.0);

        call("bgm_SetAttrById", &[first.clone(), text("cVolume"), text("35.00")]);
        assert_eq!(call("bgm_GetAttrById", &[first.clone(), text("cvolume")]), text("35"));
        assert_eq!(real(call("bgm_GetAttrTypeLast", &[])), 1.0);
        call("bgm_PauseById", &[first.clone()]);
        assert_eq!(real(call("bgm_IsPlayingById", &[first.clone()])), 2.0);
        call("bgm_UnpauseById", &[first.clone()]);
        assert_eq!(real(call("bgm_IsPlayingById", &[first.clone()])), 1.0);

        // The next song replaces it even when the game skips bgm_Stop.
        let second = call("bgm_LoadStream", &[text("Music\\Deep Cover.ogg"), 0.0.into()]);
        call("bgm_PlayById", &[second.clone(), 1.0.into()]);
        assert_eq!(real(call("bgm_IsPlayingById", &[first.clone()])), 0.0);
        assert_eq!(real(call("bgm_IsPlayingById", &[second.clone()])), 1.0);
        call("bgm_UnloadById", &[first.clone()]);
        assert_eq!(real(call("bgm_IsLoadedById", &[first.clone()])), 0.0);

        // A missing file is silent, and nothing reports failure (0 would show an error dialog).
        let missing = call("bgm_LoadStream", &[text("Bridal.ogg"), 0.0.into()]);
        assert!(real(missing.clone()) > 0.0);
        assert_eq!(real(call("bgm_PlayById", &[missing.clone(), 1.0.into()])), 1.0);
        assert_eq!(real(call("bgm_StopById", &[missing])), 1.0);
        assert_eq!(real(call("bgm_StopById", &[999.0.into()])), 1.0);
        assert_eq!(real(call("bgm_Close", &[])), 1.0);
    }

    #[test]
    fn every_dll_the_game_defines_has_an_answer() {
        let mut manager = ExternalManager::new(false);
        let mut answer = |dll: &str, symbol: &str, returns| {
            let id = manager.define(signature(dll, symbol, returns)).unwrap();
            match manager.get_external(id).unwrap().call {
                Call::Hotline(function) => function,
                _ => panic!("{symbol} is not handled here"),
            }
        };
        assert_eq!(answer("/x\\Steamworks.dll", "SteamInit", ValueType::Real), HotlineFn::Real(1.0));
        assert_eq!(answer("Steamworks.dll", "SteamGetNameForPosition", ValueType::Str), HotlineFn::EmptyStr);
        assert_eq!(answer("/x\\AlienInMiami.dll", "DeathBlink", ValueType::Real), HotlineFn::Real(0.0));
        assert_eq!(answer("/x\\GMXInput.dll", "leftThumbX", ValueType::Real), HotlineFn::Pad(PadFn::LeftThumbX));
        // bgm_Init appends to the path again after a restart.
        assert_eq!(answer("/x\\bgm.dll\\bgm.dll", "bgm_Error", ValueType::Str), HotlineFn::EmptyStr);
        assert_eq!(answer("bgm.dll", "bgm_Sing", ValueType::Real), HotlineFn::Real(0.0));
        if cfg!(not(target_os = "windows")) {
            assert_eq!(answer("whatever.dll", "Anything", ValueType::Str), HotlineFn::EmptyStr);
        }
    }
}
