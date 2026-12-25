//! Loader for GameMaker 7.0 executables (gamedata version 700).
//!
//! Layout: the magic number 1234321, the version (700), a debug flag, the settings (version 702, the
//! same fields as a .gmk file), the name and data of the embedded D3DX8.dll, and then one zlib stream
//! that runs to the end of the file. The inflated stream holds two garbage counts, the first garbage
//! block, a seed, the second garbage block, and the assets, which are encrypted with a substitution
//! table made from the seed plus the position in the stream. The assets are not compressed one by one
//! like GM8's: they follow each other, and only pixel, sound and script data is deflated.

use crate::{
    asset::{sound::SoundFX, sprite, *},
    reader::{inflate, ReaderError},
    settings::{GameHelpDialog, Settings},
    AssetList, GameAssets, GameVersion,
};
use byteorder::{ByteOrder, ReadBytesExt, LE};
use rayon::prelude::*;
use std::io::{Cursor, Read};

const MAGIC: u32 = 1234321;
const VERSION: u32 = 700;
/// Seed of the substitution table that script sources are encoded with in every game.
const SCRIPT_SEED: u32 = 12345;

type Data<'a> = Cursor<&'a [u8]>;
type Result<T> = std::result::Result<T, ReaderError>;

/// Returns the offset of the gamedata header if this is a GM7 executable.
pub fn find(exe: &[u8]) -> Option<usize> {
    let mut header = [0u8; 8];
    LE::write_u32(&mut header[..4], MAGIC);
    LE::write_u32(&mut header[4..], VERSION);
    exe.windows(8).position(|w| w == header)
}

fn malformed() -> ReaderError {
    ReaderError::AssetError(Error::MalformedData)
}

/// Decryption table for a seed. This is the same generator that GM5-7 project files use.
fn make_table(seed: u32) -> [u8; 256] {
    let (a, b) = (6 + (seed as usize % 250), seed as usize / 250);
    let mut table: [u8; 256] = std::array::from_fn(|i| i as u8);
    for i in 1..10001 {
        let j = 1 + ((i * a + b) % 254);
        table.swap(j, j + 1);
    }
    let mut reverse = [0u8; 256];
    for (i, x) in table.iter().enumerate() {
        reverse[*x as usize] = i as u8;
    }
    reverse
}

/// A length followed by that many bytes, without copying them.
fn read_slice<'a>(data: &mut Data<'a>) -> Result<&'a [u8]> {
    let len = data.read_u32::<LE>()? as usize;
    let start = data.position() as usize;
    let end = start.checked_add(len).ok_or_else(malformed)?;
    let slice = data.get_ref().get(start..end).ok_or_else(malformed)?;
    data.set_position(end as u64);
    Ok(slice)
}

fn unzip(data: &[u8]) -> Result<Box<[u8]>> {
    let mut out = Vec::new();
    inflate(data).read_to_end(&mut out)?;
    Ok(out.into_boxed_slice())
}

fn read_bool(data: &mut Data) -> Result<bool> {
    Ok(data.read_u32::<LE>()? != 0)
}

fn expect_version(data: &mut Data, expected: u32) -> Result<()> {
    match data.read_u32::<LE>()? {
        got if got == expected => Ok(()),
        got => Err(ReaderError::AssetError(Error::VersionError { expected, got })),
    }
}

/// A section: its version, then the number of slots, then for every slot whether it's used + the asset.
fn read_section<'a, T>(
    data: &mut Data<'a>,
    version: u32,
    mut read: impl FnMut(&mut Data<'a>) -> Result<T>,
) -> Result<AssetList<T>> {
    expect_version(data, version)?;
    let count = data.read_u32::<LE>()?;
    (0..count).map(|_| if read_bool(data)? { Ok(Some(Box::new(read(data)?))) } else { Ok(None) }).collect()
}

/// An image that is still compressed: width, height, deflated BGRA pixels.
type RawImage<'a> = (u32, u32, &'a [u8]);

fn read_image<'a>(data: &mut Data<'a>) -> Result<Option<RawImage<'a>>> {
    expect_version(data, 540)?;
    if read_bool(data)? {
        Ok(Some((data.read_u32::<LE>()?, data.read_u32::<LE>()?, read_slice(data)?)))
    } else {
        Ok(None)
    }
}

fn unzip_image((width, height, pixels): RawImage) -> Result<Box<[u8]>> {
    let pixels = unzip(pixels)?;
    if pixels.len() == width as usize * height as usize * 4 { Ok(pixels) } else { Err(malformed()) }
}

struct RawSprite<'a> {
    name: PascalString,
    /// left, right, bottom, top
    bbox: [i32; 4],
    precise: bool,
    origin_x: i32,
    origin_y: i32,
    frames: Vec<RawImage<'a>>,
}

fn read_sprite<'a>(data: &mut Data<'a>) -> Result<RawSprite<'a>> {
    let name = data.read_pas_string()?;
    expect_version(data, 542)?;
    let (_width, _height) = (data.read_u32::<LE>()?, data.read_u32::<LE>()?);
    let mut bbox = [0; 4];
    data.read_i32_into::<LE>(&mut bbox)?;
    let _transparent = read_bool(data)?; // already applied to the alpha channel
    let _smooth_edges = read_bool(data)?;
    let _preload = read_bool(data)?;
    let _bbox_mode = data.read_u32::<LE>()?;
    let precise = read_bool(data)?;
    let (origin_x, origin_y) = (data.read_i32::<LE>()?, data.read_i32::<LE>()?);
    let count = data.read_u32::<LE>()?;
    let mut frames = Vec::new();
    for _ in 0..count {
        frames.extend(read_image(data)?);
    }
    Ok(RawSprite { name, bbox, precise, origin_x, origin_y, frames })
}

/// GM7 makes the collision masks when it loads the game, so the file has only the bounding box.
fn make_sprite(raw: RawSprite) -> Result<Sprite> {
    let frames = raw
        .frames
        .into_iter()
        .map(|image| Ok(sprite::Frame { width: image.0, height: image.1, data: unzip_image(image)? }))
        .collect::<Result<Vec<_>>>()?;
    let [left, right, bottom, top] = raw.bbox;
    let mask = |frame: &sprite::Frame| {
        let clamp = |x: i32, size: u32| x.clamp(0, size.saturating_sub(1) as i32) as u32;
        let (left, right) = (clamp(left, frame.width), clamp(right, frame.width));
        let (top, bottom) = (clamp(top, frame.height), clamp(bottom, frame.height));
        let data = (0..frame.width * frame.height)
            .map(|i| {
                let (x, y) = (i % frame.width, i / frame.width);
                (left..=right).contains(&x)
                    && (top..=bottom).contains(&y)
                    && (!raw.precise || frame.data[i as usize * 4 + 3] != 0)
            })
            .collect();
        sprite::CollisionMap {
            width: frame.width,
            height: frame.height,
            bbox_left: left,
            bbox_right: right,
            bbox_top: top,
            bbox_bottom: bottom,
            data,
        }
    };
    let colliders = if raw.precise { frames.iter().map(mask).collect() } else { frames.first().map(mask).into_iter().collect() };
    Ok(Sprite {
        name: raw.name,
        origin_x: raw.origin_x,
        origin_y: raw.origin_y,
        frames,
        colliders,
        per_frame_colliders: raw.precise,
    })
}

fn read_sound(data: &mut Data) -> Result<Sound> {
    let name = data.read_pas_string()?;
    expect_version(data, 600)?;
    let kind = SoundKind::from(data.read_u32::<LE>()?);
    let extension = data.read_pas_string()?;
    let source = data.read_pas_string()?;
    let sound = if read_bool(data)? { Some(unzip(read_slice(data)?)?) } else { None };
    let effects = data.read_u32::<LE>()?;
    let fx = SoundFX {
        chorus: effects & 1 != 0,
        echo: effects & 2 != 0,
        flanger: effects & 4 != 0,
        gargle: effects & 8 != 0,
        reverb: effects & 16 != 0,
    };
    let (volume, pan) = (data.read_f64::<LE>()?, data.read_f64::<LE>()?);
    let preload = read_bool(data)?;
    Ok(Sound { name, source, extension, data: sound, kind, volume, pan, preload, fx })
}

fn read_background(data: &mut Data) -> Result<Background> {
    let name = data.read_pas_string()?;
    expect_version(data, 543)?;
    let (mut width, mut height) = (data.read_u32::<LE>()?, data.read_u32::<LE>()?);
    let (_transparent, _smooth_edges, _preload) = (read_bool(data)?, read_bool(data)?, read_bool(data)?);
    let mut pixels = None;
    if read_bool(data)? {
        if let Some(image) = read_image(data)? {
            (width, height) = (image.0, image.1);
            pixels = Some(unzip_image(image)?);
        }
    }
    if pixels.is_none() {
        (width, height) = (0, 0);
    }
    Ok(Background { name, width, height, data: pixels })
}

fn read_script(data: &mut Data, table: &[u8; 256]) -> Result<Script> {
    let name = data.read_pas_string()?;
    expect_version(data, 400)?;
    let source = unzip(read_slice(data)?)?;
    // the first dword isn't part of the text
    let source = source.get(4..).unwrap_or(&[]).iter().map(|x| table[*x as usize]).collect();
    Ok(Script { name, source: PascalString(source) })
}

fn read_font(data: &mut Data) -> Result<Font> {
    let name = data.read_pas_string()?;
    expect_version(data, 540)?;
    let sys_name = data.read_pas_string()?;
    let size = data.read_u32::<LE>()?;
    let (bold, italic) = (read_bool(data)?, read_bool(data)?);
    let (range_start, range_end) = (data.read_u32::<LE>()?, data.read_u32::<LE>()?);
    let mut dmap = Box::new([0u32; 0x600]);
    data.read_u32_into::<LE>(&mut dmap[..])?;
    let (map_width, map_height) = (data.read_u32::<LE>()?, data.read_u32::<LE>()?);
    let pixel_map = unzip(read_slice(data)?)?;
    if pixel_map.len() != map_width as usize * map_height as usize || range_start > range_end || range_end > 255 {
        return Err(malformed())
    }
    Ok(Font {
        name,
        sys_name,
        size,
        bold,
        italic,
        range_start,
        range_end,
        charset: 0,
        aa_level: 0,
        dmap,
        map_width,
        map_height,
        pixel_map,
    })
}

fn read_settings(exe: &mut Data) -> Result<(Settings, Vec<Constant>)> {
    fn read_image_file(exe: &mut Data) -> Result<Option<Box<[u8]>>> {
        if read_bool(exe)? { Ok(Some(unzip(read_slice(exe)?)?)) } else { Ok(None) }
    }

    expect_version(exe, 702)?;
    let fullscreen = read_bool(exe)?;
    let interpolate_pixels = read_bool(exe)?;
    let dont_draw_border = read_bool(exe)?;
    let display_cursor = read_bool(exe)?;
    let scaling = exe.read_i32::<LE>()?;
    let allow_resize = read_bool(exe)?;
    let window_on_top = read_bool(exe)?;
    let clear_colour = exe.read_u32::<LE>()?;
    let set_resolution = read_bool(exe)?;
    let colour_depth = exe.read_u32::<LE>()?;
    let resolution = exe.read_u32::<LE>()?;
    let frequency = exe.read_u32::<LE>()?;
    let dont_show_buttons = read_bool(exe)?;
    let vsync = read_bool(exe)?;
    let f4_fullscreen_toggle = read_bool(exe)?;
    let f1_help_menu = read_bool(exe)?;
    let esc_close_game = read_bool(exe)?;
    let f5_save_f6_load = read_bool(exe)?;
    let f9_screenshot = read_bool(exe)?;
    let treat_close_as_esc = read_bool(exe)?;
    let priority = exe.read_u32::<LE>()?;
    let freeze_on_lose_focus = read_bool(exe)?;
    let loading_bar = exe.read_u32::<LE>()?;
    let (backdata, frontdata) =
        if loading_bar == 2 { (read_image_file(exe)?, read_image_file(exe)?) } else { (None, None) };
    let custom_load_image = read_image_file(exe)?;
    let transparent = read_bool(exe)?;
    let translucency = exe.read_u32::<LE>()?;
    let scale_progress_bar = read_bool(exe)?;
    let show_error_messages = read_bool(exe)?;
    let log_errors = read_bool(exe)?;
    let always_abort = read_bool(exe)?;
    let zero_uninitialized_vars = read_bool(exe)?;
    let constants = (0..exe.read_u32::<LE>()?)
        .map(|_| Ok(Constant { name: exe.read_pas_string()?, expression: exe.read_pas_string()? }))
        .collect::<Result<_>>()?;

    let settings = Settings {
        fullscreen,
        scaling,
        interpolate_pixels,
        clear_colour,
        allow_resize,
        window_on_top,
        dont_draw_border,
        dont_show_buttons,
        display_cursor,
        freeze_on_lose_focus,
        disable_screensaver: true,
        force_cpu_render: true,
        set_resolution,
        colour_depth,
        resolution,
        frequency,
        vsync,
        esc_close_game,
        treat_close_as_esc,
        f1_help_menu,
        f4_fullscreen_toggle,
        f5_save_f6_load,
        f9_screenshot,
        priority,
        custom_load_image,
        transparent,
        translucency,
        loading_bar,
        backdata,
        frontdata,
        scale_progress_bar,
        show_error_messages,
        log_errors,
        always_abort,
        zero_uninitialized_vars,
        error_on_uninitialized_args: false,
        swap_creation_events: false,
    };
    Ok((settings, constants))
}

/// Inflates and decrypts the asset stream. The result starts at the asset data itself.
fn read_stream(stream: &[u8]) -> Result<Vec<u8>> {
    let stream = unzip(stream)?;
    let mut head = Cursor::new(&stream[..]);
    let garbage1 = head.read_u32::<LE>()? as usize * 4;
    let garbage2 = head.read_u32::<LE>()? as usize * 4;
    head.set_position(8 + garbage1 as u64);
    let table = make_table(head.read_u32::<LE>()?);
    let start = 12 + garbage1 + garbage2;
    let data = stream.get(start..).ok_or_else(malformed)?;
    Ok(data.iter().enumerate().map(|(i, x)| table[*x as usize].wrapping_sub((start + i) as u8)).collect())
}

/// Reads a GM7 executable, given the offset that `find` returned.
pub fn read<F>(exe: &[u8], start: usize, logger: Option<F>, ico_file_raw: Option<Vec<u8>>) -> Result<GameAssets>
where
    F: Copy + Fn(&str),
{
    log!(logger, "Found GM7.0 gamedata header at 0x{:X}", start);
    let mut exe = Cursor::new(exe);
    exe.set_position(start as u64 + 8);
    let _debug = read_bool(&mut exe)?;
    let (settings, constants) = read_settings(&mut exe)?;
    let dll_name = exe.read_pas_string()?;
    let dx_dll = read_slice(&mut exe)?.to_vec();
    log!(logger, "Skipped embedded DLL '{}'", dll_name);

    let stream = read_stream(read_slice(&mut exe)?)?;
    let mut data = Cursor::new(&stream[..]);

    let _pro_flag = data.read_u32::<LE>()?;
    let game_id = data.read_u32::<LE>()?;
    let mut guid = [0; 4];
    data.read_u32_into::<LE>(&mut guid)?;

    expect_version(&mut data, 700)?;
    let extension_count = data.read_u32::<LE>()?;
    if extension_count != 0 {
        log!(logger, "GM7 extension packages are not supported ({} in this game)", extension_count);
        return Err(ReaderError::UnknownFormat)
    }

    // GM7 stores these the way GM8 does, except for the version numbers.
    let version = GameVersion::GameMaker8_0;
    let sounds = read_section(&mut data, 400, read_sound)?;
    let sprites = read_section(&mut data, 400, read_sprite)?
        .into_par_iter()
        .map(|sprite| sprite.map(|x| make_sprite(*x).map(Box::new)).transpose())
        .collect::<Result<AssetList<Sprite>>>()?;
    let backgrounds = read_section(&mut data, 400, read_background)?;
    let paths = read_section(&mut data, 420, |x| Ok(Path::deserialize_exe(x, version, false)?))?;
    let script_table = make_table(SCRIPT_SEED);
    let scripts = read_section(&mut data, 400, |x| read_script(x, &script_table))?;
    let fonts = read_section(&mut data, 540, read_font)?;
    let timelines = read_section(&mut data, 500, |x| Ok(Timeline::deserialize_exe(x, version, false)?))?;
    let objects = read_section(&mut data, 400, |x| Ok(Object::deserialize_exe(x, version, false)?))?;
    let rooms = read_section(&mut data, 420, |x| Ok(Room::deserialize_exe(x, version, false)?))?;
    let last_instance_id = data.read_i32::<LE>()?;
    let last_tile_id = data.read_i32::<LE>()?;

    expect_version(&mut data, 620)?;
    let included_count = data.read_u32::<LE>()?;
    if included_count != 0 {
        log!(logger, "GM7 included files are not supported ({} in this game)", included_count);
        return Err(ReaderError::UnknownFormat)
    }

    expect_version(&mut data, 600)?;
    let help_dialog = GameHelpDialog {
        bg_colour: data.read_u32::<LE>()?.into(),
        new_window: !read_bool(&mut data)?, // "mimic the main form"
        caption: data.read_pas_string()?,
        left: data.read_i32::<LE>()?,
        top: data.read_i32::<LE>()?,
        width: data.read_u32::<LE>()?,
        height: data.read_u32::<LE>()?,
        border: read_bool(&mut data)?,
        resizable: read_bool(&mut data)?,
        window_on_top: read_bool(&mut data)?,
        freeze_game: read_bool(&mut data)?,
        info: PascalString(unzip(read_slice(&mut data)?)?),
    };

    expect_version(&mut data, 500)?;
    let library_init_strings =
        (0..data.read_u32::<LE>()?).map(|_| Ok(data.read_pas_string()?)).collect::<Result<Vec<_>>>()?;
    expect_version(&mut data, 700)?;
    let room_order = (0..data.read_u32::<LE>()?).map(|_| Ok(data.read_i32::<LE>()?)).collect::<Result<Vec<_>>>()?;

    log!(
        logger,
        " + GM7 assets: {} sounds, {} sprites, {} backgrounds, {} paths, {} scripts, {} fonts, {} timelines, {} objects, {} rooms ({} in order)",
        sounds.iter().flatten().count(),
        sprites.iter().flatten().count(),
        backgrounds.iter().flatten().count(),
        paths.iter().flatten().count(),
        scripts.iter().flatten().count(),
        fonts.iter().flatten().count(),
        timelines.iter().flatten().count(),
        objects.iter().flatten().count(),
        rooms.iter().flatten().count(),
        room_order.len()
    );

    Ok(GameAssets {
        triggers: Vec::new(),
        constants,
        extensions: Vec::new(),
        sprites,
        sounds,
        backgrounds,
        paths,
        scripts,
        fonts,
        timelines,
        objects,
        rooms,
        included_files: Vec::new(),
        version,
        dx_dll,
        ico_file_raw,
        help_dialog,
        last_instance_id,
        last_tile_id,
        library_init_strings,
        room_order,
        settings,
        game_id,
        guid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_table_decodes_known_text() {
        // "//scr_rotate(dir" as stored in a real game
        let encoded = [0x69, 0x69, 0xae, 0x9d, 0xac, 0x99, 0xac, 0xa9, 0x03, 0x9c, 0x03, 0x0a, 0x62, 0x9f, 0xa3, 0xac];
        let table = make_table(SCRIPT_SEED);
        let text: Vec<u8> = encoded.iter().map(|x| table[*x as usize]).collect();
        assert_eq!(&text, b"//scr_rotate(dir");
    }

    #[test]
    fn header_is_found_by_magic_and_version() {
        let mut file = vec![0u8; 100];
        file[10..14].copy_from_slice(&MAGIC.to_le_bytes());
        assert_eq!(find(&file), None);
        file[14..18].copy_from_slice(&VERSION.to_le_bytes());
        assert_eq!(find(&file), Some(10));
    }
}
