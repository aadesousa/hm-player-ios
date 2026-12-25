use crate::game::audio::GbAudioSettings;
use crate::render::{CrtSettings, GbSettings};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Shaders que vienen con el motor. Se escriben en `mods/<id>/mod.ini` si faltan, así que existen
/// igual en escritorio y en Android sin depender del launcher. Nunca se pisa un `mod.ini` que ya
/// está: ahí vive el interruptor de cada shader y los ajustes que el jugador haya tocado.
const BUILTIN: &[(&str, &str)] = &[
    ("bilinear", include_str!("../../../../shaders/mods/bilinear/mod.ini")),
    ("crt", include_str!("../../../../shaders/mods/crt/mod.ini")),
    ("gb", include_str!("../../../../shaders/mods/gb/mod.ini")),
    ("gba", include_str!("../../../../shaders/mods/gba/mod.ini")),
    ("glow", include_str!("../../../../shaders/mods/glow/mod.ini")),
    ("grayscale", include_str!("../../../../shaders/mods/grayscale/mod.ini")),
    ("lcd", include_str!("../../../../shaders/mods/lcd/mod.ini")),
    ("scale2x", include_str!("../../../../shaders/mods/scale2x/mod.ini")),
    ("scanlines", include_str!("../../../../shaders/mods/scanlines/mod.ini")),
    ("sepia", include_str!("../../../../shaders/mods/sepia/mod.ini")),
    ("sharp", include_str!("../../../../shaders/mods/sharp/mod.ini")),
    ("invert", include_str!("../../../../shaders/mods/invert/mod.ini")),
    ("poster", include_str!("../../../../shaders/mods/poster/mod.ini")),
    ("mosaic", include_str!("../../../../shaders/mods/mosaic/mod.ini")),
    ("contrast", include_str!("../../../../shaders/mods/contrast/mod.ini")),
    ("vivid", include_str!("../../../../shaders/mods/vivid/mod.ini")),
    ("cold", include_str!("../../../../shaders/mods/cold/mod.ini")),
    ("warm", include_str!("../../../../shaders/mods/warm/mod.ini")),
    ("phosphor", include_str!("../../../../shaders/mods/phosphor/mod.ini")),
    ("amber", include_str!("../../../../shaders/mods/amber/mod.ini")),
    ("night", include_str!("../../../../shaders/mods/night/mod.ini")),
    ("vapor", include_str!("../../../../shaders/mods/vapor/mod.ini")),
    ("outline", include_str!("../../../../shaders/mods/outline/mod.ini")),
    ("sharpen", include_str!("../../../../shaders/mods/sharpen/mod.ini")),
    ("vhs", include_str!("../../../../shaders/mods/vhs/mod.ini")),
    ("dither", include_str!("../../../../shaders/mods/dither/mod.ini")),
    ("scale4x", include_str!("../../../../shaders/mods/scale4x/mod.ini")),
    ("gbc", include_str!("../../../../shaders/mods/gbc/mod.ini")),
    ("blur", include_str!("../../../../shaders/mods/blur/mod.ini")),
    ("duo_teal", include_str!("../../../../shaders/mods/duo_teal/mod.ini")),
    ("duo_sunset", include_str!("../../../../shaders/mods/duo_sunset/mod.ini")),
    ("duo_ice", include_str!("../../../../shaders/mods/duo_ice/mod.ini")),
    ("duo_forest", include_str!("../../../../shaders/mods/duo_forest/mod.ini")),
    ("duo_candy", include_str!("../../../../shaders/mods/duo_candy/mod.ini")),
    ("cyberpunk", include_str!("../../../../shaders/mods/cyberpunk/mod.ini")),
    ("toxic", include_str!("../../../../shaders/mods/toxic/mod.ini")),
    ("halftone", include_str!("../../../../shaders/mods/halftone/mod.ini")),
    ("emboss", include_str!("../../../../shaders/mods/emboss/mod.ini")),
    ("interlace", include_str!("../../../../shaders/mods/interlace/mod.ini")),
    ("ntsc", include_str!("../../../../shaders/mods/ntsc/mod.ini")),
    ("glitch", include_str!("../../../../shaders/mods/glitch/mod.ini")),
    ("water", include_str!("../../../../shaders/mods/water/mod.ini")),
    ("heat", include_str!("../../../../shaders/mods/heat/mod.ini")),
    ("solarize", include_str!("../../../../shaders/mods/solarize/mod.ini")),
    ("shadows", include_str!("../../../../shaders/mods/shadows/mod.ini")),
    ("moody", include_str!("../../../../shaders/mods/moody/mod.ini")),
    ("swap_rb", include_str!("../../../../shaders/mods/swap_rb/mod.ini")),
    ("swap_rotate", include_str!("../../../../shaders/mods/swap_rotate/mod.ini")),
    ("miniature", include_str!("../../../../shaders/mods/miniature/mod.ini")),
    ("silent", include_str!("../../../../shaders/mods/silent/mod.ini")),
    ("noir", include_str!("../../../../shaders/mods/noir/mod.ini")),
    ("arcade", include_str!("../../../../shaders/mods/arcade/mod.ini")),
    ("palette8", include_str!("../../../../shaders/mods/palette8/mod.ini")),
];

/// Claves que se completan en un `mod.ini` ya instalado si le faltan: los textos en inglés llegaron
/// después de los primeros manifiestos, y los de los demás ajustes no se tocan nunca.
const BACKFILL_KEYS: &[&str] = &["name_en", "description_en", "name_pt", "description_pt"];

/// Shaders que se incluyeron antes y ya no: se borran de la carpeta del juego al arrancar para que no
/// queden en la lista sin hacer nada.
const OBSOLETE: &[&str] = &["scale6x"];

fn install_builtin(mods_dir: &Path) {
    for id in OBSOLETE {
        let _ = fs::remove_dir_all(mods_dir.join(id));
    }
    for (id, text) in BUILTIN {
        let manifest = mods_dir.join(id).join("mod.ini");
        if manifest.is_file() {
            refresh_manifest(&manifest, text);
            backfill_manifest(&manifest, text);
            continue;
        }
        if let Some(parent) = manifest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(err) = fs::write(&manifest, text) {
            eprintln!("[shaders] no se pudo instalar {id}: {err}");
        }
    }
}

/// El número de revisión de un manifiesto (`rev`); sin él, 0.
fn manifest_rev(text: &str) -> u32 {
    manifest_pairs(text).find(|(k, _)| k == "rev").and_then(|(_, v)| v.parse().ok()).unwrap_or(0)
}

/// Si el manifiesto incluido es de una revisión más nueva que el instalado, lo sustituye. Lo único que
/// se conserva del instalado es el interruptor (`enabled`) y cuándo se activó (`order`).
fn refresh_manifest(manifest: &Path, builtin: &str) {
    let Ok(current) = fs::read_to_string(manifest) else { return };
    if manifest_rev(builtin) <= manifest_rev(&current) {
        return;
    }
    let mut text = builtin.to_string();
    for (key, value) in manifest_pairs(&current) {
        if key == "enabled" || key == "order" {
            text = set_manifest_key(&text, &key, &value);
        }
    }
    let _ = fs::write(manifest, text);
}

/// Añade al manifiesto instalado las claves de [`BACKFILL_KEYS`] que tiene el incluido y a él le
/// faltan. Solo añade: lo que el jugador haya cambiado se queda como está.
fn backfill_manifest(manifest: &Path, builtin: &str) {
    let Ok(current) = fs::read_to_string(manifest) else { return };
    let have: Vec<String> = manifest_pairs(&current).map(|(key, _)| key).collect();
    let mut additions = String::new();
    for key in BACKFILL_KEYS {
        if have.iter().any(|existing| existing == key) {
            continue;
        }
        if let Some((_, value)) = manifest_pairs(builtin).find(|(k, _)| k == key) {
            additions.push_str(&format!("{key}={value}\n"));
        }
    }
    if additions.is_empty() {
        return;
    }
    let mut text = current;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&additions);
    let _ = fs::write(manifest, text);
}

/// Idioma del juego. El launcher escribe en `data/text/config.ini` la posición del idioma en
/// `data/text/lan.txt`: `0` español, `1` inglés y `2` portugués. El menú de shaders sigue el mismo idioma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
    Pt,
}

impl Lang {
    /// Elige el texto que corresponde a este idioma.
    pub fn pick<'a>(self, es: &'a str, en: &'a str, pt: &'a str) -> &'a str {
        match self {
            Lang::Es => es,
            Lang::En => en,
            Lang::Pt => pt,
        }
    }
}

pub fn game_language(root: &Path) -> Lang {
    match fs::read_to_string(root.join("data/text/config.ini")).as_deref().map(str::trim) {
        Ok("1") => Lang::En,
        Ok("2") => Lang::Pt,
        _ => Lang::Es,
    }
}

/// Una línea de `mods/menu.txt`: el id, un tabulador y el texto que se enseña en el menú.
fn menu_line(id: &str, name: &str, enabled: bool) -> String {
    format!("{}\t{}  [{}]\n", id, name, if enabled { "ON" } else { "OFF" })
}

struct ModEntry {
    id: String,
    name: String,
    enabled: bool,
}

/// The master switch is opt-in: no `enabled.flag` means no mods are loaded. `disabled.flag` is
/// still honoured so an old "disabled" choice keeps winning if both files happen to exist.
fn master_enabled(root: &Path) -> bool {
    let mods = root.join("mods");
    mods.join("enabled.flag").is_file() && !mods.join("disabled.flag").is_file()
}

pub fn prepare(game_directory: &str) {
    if let Err(err) = try_prepare(Path::new(game_directory)) {
        eprintln!("[mods] error: {}", err);
    }
}

fn try_prepare(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mods_dir = root.join("mods");
    install_builtin(&mods_dir);
    for off in enforce_limit(root) {
        eprintln!("[shaders] limite de {MAX_ACTIVE}: se apaga {off}");
    }
    let lang = game_language(root);

    let master_enabled = master_enabled(root);
    let mut mods = Vec::new();
    for entry in fs::read_dir(&mods_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() || entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let manifest = path.join("mod.ini");
        if !manifest.is_file() {
            continue;
        }
        let (name, enabled) = parse_manifest(&manifest, lang);
        mods.push(ModEntry {
            id: entry.file_name().to_string_lossy().to_string(),
            name,
            enabled,
        });
    }
    mods.sort_by(|a, b| a.id.cmp(&b.id));

    for entry in &mods {
        if master_enabled && entry.enabled {
            eprintln!("[shaders] {} ({}) activo", entry.name, entry.id);
        } else {
            eprintln!("[shaders] {} ({}) desactivado", entry.name, entry.id);
        }
    }

    // El menú del juego existe mientras los shaders estén activados en el launcher y haya alguno
    // instalado, aunque todos estén apagados: si no, al apagar el último ya no habría forma de
    // volver a encender uno desde el propio juego.
    let menu = mods_dir.join("menu.txt");
    let marker = mods_dir.join("active.flag");
    if master_enabled && !mods.is_empty() {
        let text: String = mods.iter().map(|entry| menu_line(&entry.id, &entry.name, entry.enabled)).collect();
        fs::write(&menu, text)?;
        fs::write(&marker, b"1")?;
        eprintln!("[shaders] menu in-game disponible ({} instalados)", mods.len());
    } else {
        let _ = fs::remove_file(&menu);
        let _ = fs::remove_file(&marker);
    }
    Ok(())
}

/// Junta los ajustes de todos los shaders activos de tipo `effect=crt` o `effect=fx`.
///
/// Los de tipo `crt` parten de la apariencia CRT por defecto; los de tipo `fx` parten de un efecto
/// neutro y solo cambian lo que piden. Si hay varios activos a la vez se combinan: las
/// intensidades se quedan con la mayor, el brillo y la saturación se multiplican y gana el filtro
/// de escalado más avanzado. El efecto en sí vive en el renderer: aquí solo se convierte el texto
/// del manifiesto en el bloque de parámetros que este entiende.
pub fn crt_settings(root: &Path) -> Option<CrtSettings> {
    if !master_enabled(root) {
        return None;
    }
    let mods_dir = root.join("mods");
    let mut ids: Vec<_> = fs::read_dir(&mods_dir)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().join("mod.ini").is_file())
        .collect();
    ids.sort_by_key(|entry| entry.file_name());

    let allowed = active_ids(root);
    let mut merged: Option<CrtSettings> = None;
    for entry in ids {
        if !allowed.contains(&entry.file_name().to_string_lossy().into_owned()) {
            continue;
        }
        let path = entry.path();
        let Ok(text) = fs::read_to_string(path.join("mod.ini")) else { continue };
        let mut enabled = true;
        let mut effect = String::new();
        for (key, value) in manifest_pairs(&text) {
            match key.as_str() {
                "enabled" => enabled = !matches!(value.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"),
                "effect" => effect = value.to_ascii_lowercase(),
                _ => (),
            }
        }
        if !enabled || !matches!(effect.as_str(), "crt" | "fx") {
            continue;
        }
        let mut settings = if effect == "crt" { CrtSettings::default() } else { CrtSettings::neutral() };
        for (key, value) in manifest_pairs(&text) {
            apply_effect_key(&mut settings, &key, &value);
        }
        eprintln!("[shaders] ajustes de {}", path.display());
        merged = Some(match merged {
            None => settings,
            Some(base) => merge_effects(base, settings),
        });
    }
    merged
}

/// Los pares `clave=valor` de un manifiesto, con la clave en minúsculas y sin comentarios.
fn manifest_pairs(text: &str) -> impl Iterator<Item = (String, String)> + '_ {
    text.lines().filter_map(|line| {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            return None;
        }
        let (key, value) = line.split_once('=')?;
        Some((key.trim().to_ascii_lowercase(), value.trim().to_string()))
    })
}

fn apply_effect_key(settings: &mut CrtSettings, key: &str, value: &str) {
    let number = |current: f32| parse_f32(value, current);
    match key {
        "curvature" => settings.curvature = number(settings.curvature),
        "scanline" => settings.scanline = number(settings.scanline),
        "scanline_count" => settings.scanline_count = number(settings.scanline_count),
        "mask" => settings.mask = number(settings.mask),
        "aberration" => settings.aberration = number(settings.aberration),
        "vignette" => settings.vignette = number(settings.vignette),
        "blur" => settings.blur = number(settings.blur),
        "noise" => settings.noise = number(settings.noise),
        "brightness" => settings.brightness = number(settings.brightness),
        "saturation" => settings.saturation = number(settings.saturation),
        "glow" => settings.glow = number(settings.glow),
        "corner" => settings.corner = number(settings.corner),
        "grid" => settings.grid = number(settings.grid),
        "gray" => settings.gray = number(settings.gray),
        "sepia" => settings.sepia = number(settings.sepia),
        "gba" => settings.gba = number(settings.gba),
        "invert" => settings.invert = number(settings.invert),
        "posterize" => settings.posterize = number(settings.posterize),
        "pixelate" => settings.pixelate = number(settings.pixelate),
        "contrast" => settings.contrast = number(settings.contrast),
        "hue" => settings.hue = number(settings.hue),
        "temperature" => settings.temperature = number(settings.temperature),
        "edge" => settings.edge = number(settings.edge),
        "sharpen" => settings.sharpen = number(settings.sharpen),
        "tint" => settings.tint = number(settings.tint),
        "tint_r" => settings.tint_r = number(settings.tint_r),
        "tint_g" => settings.tint_g = number(settings.tint_g),
        "tint_b" => settings.tint_b = number(settings.tint_b),
        "dither" => settings.dither = number(settings.dither),
        "wobble" => settings.wobble = number(settings.wobble),
        "duo" => settings.duo = number(settings.duo),
        "halftone" => settings.halftone = number(settings.halftone),
        "emboss" => settings.emboss = number(settings.emboss),
        "interlace" => settings.interlace = number(settings.interlace),
        "bleed" => settings.bleed = number(settings.bleed),
        "glitch" => settings.glitch = number(settings.glitch),
        "wave" => settings.wave = number(settings.wave),
        "solarize" => settings.solarize = number(settings.solarize),
        "gamma" => settings.gamma = number(settings.gamma),
        "swap" => settings.swap = number(settings.swap),
        "heatmap" => settings.heatmap = number(settings.heatmap),
        "tilt" => settings.tilt = number(settings.tilt),
        "vhs" => settings.vhs = number(settings.vhs),
        // Los colores también se pueden dar como RRGGBB.
        "tint_color" => {
            if let Some((r, g, b)) = parse_hex_rgb(value) {
                settings.tint_r = r;
                settings.tint_g = g;
                settings.tint_b = b;
            }
        },
        "duo_dark" => {
            if let Some((r, g, b)) = parse_hex_rgb(value) {
                settings.dark_r = r;
                settings.dark_g = g;
                settings.dark_b = b;
            }
        },
        "duo_light" => {
            if let Some((r, g, b)) = parse_hex_rgb(value) {
                settings.light_r = r;
                settings.light_g = g;
                settings.light_b = b;
            }
        },
        "filter" => {
            settings.filter = match value.to_ascii_lowercase().as_str() {
                "bilinear" | "bilineal" => 1.0,
                "sharp" | "sharp-bilinear" | "sharp_bilinear" => 2.0,
                "scale2x" | "epx" => 3.0,
                "scale4x" => 4.0,
                "nearest" | "none" | "" => 0.0,
                other => parse_f32(other, settings.filter),
            }
        },
        _ => (),
    }
}

/// «RRGGBB» o «#RRGGBB» como tres canales de 0 a 1.
fn parse_hex_rgb(value: &str) -> Option<(f32, f32, f32)> {
    let hex = value.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    Some((((rgb >> 16) & 0xff) as f32 / 255.0, ((rgb >> 8) & 0xff) as f32 / 255.0, (rgb & 0xff) as f32 / 255.0))
}

fn merge_effects(a: CrtSettings, b: CrtSettings) -> CrtSettings {
    CrtSettings {
        curvature: a.curvature.max(b.curvature),
        scanline: a.scanline.max(b.scanline),
        // El número de bandas lo marca el shader que más scanline pide.
        scanline_count: if b.scanline > a.scanline { b.scanline_count } else { a.scanline_count },
        mask: a.mask.max(b.mask),
        aberration: a.aberration.max(b.aberration),
        vignette: a.vignette.max(b.vignette),
        blur: a.blur.max(b.blur),
        noise: a.noise.max(b.noise),
        brightness: a.brightness * b.brightness,
        saturation: a.saturation * b.saturation,
        glow: a.glow.max(b.glow),
        corner: a.corner.max(b.corner),
        filter: a.filter.max(b.filter),
        grid: a.grid.max(b.grid),
        gray: a.gray.max(b.gray),
        sepia: a.sepia.max(b.sepia),
        gba: a.gba.max(b.gba),
        invert: a.invert.max(b.invert),
        // Menos niveles es un posterizado más fuerte; 0 es «sin posterizar».
        posterize: match (a.posterize > 0.0, b.posterize > 0.0) {
            (true, true) => a.posterize.min(b.posterize),
            (true, false) => a.posterize,
            _ => b.posterize,
        },
        pixelate: a.pixelate.max(b.pixelate),
        contrast: a.contrast + b.contrast,
        hue: a.hue + b.hue,
        temperature: (a.temperature + b.temperature).clamp(-1.0, 1.0),
        edge: a.edge.max(b.edge),
        sharpen: a.sharpen.max(b.sharpen),
        tint: a.tint.max(b.tint),
        // El color del monocromo es el del shader que más lo pide.
        tint_r: if b.tint > a.tint { b.tint_r } else { a.tint_r },
        tint_g: if b.tint > a.tint { b.tint_g } else { a.tint_g },
        tint_b: if b.tint > a.tint { b.tint_b } else { a.tint_b },
        dither: a.dither.max(b.dither),
        wobble: a.wobble.max(b.wobble),
        // Con dos duotonos manda el más fuerte, como con el monocromo.
        duo: a.duo.max(b.duo),
        dark_r: if b.duo > a.duo { b.dark_r } else { a.dark_r },
        dark_g: if b.duo > a.duo { b.dark_g } else { a.dark_g },
        dark_b: if b.duo > a.duo { b.dark_b } else { a.dark_b },
        light_r: if b.duo > a.duo { b.light_r } else { a.light_r },
        light_g: if b.duo > a.duo { b.light_g } else { a.light_g },
        light_b: if b.duo > a.duo { b.light_b } else { a.light_b },
        halftone: a.halftone.max(b.halftone),
        emboss: a.emboss.max(b.emboss),
        interlace: a.interlace.max(b.interlace),
        bleed: a.bleed.max(b.bleed),
        glitch: a.glitch.max(b.glitch),
        wave: a.wave.max(b.wave),
        solarize: a.solarize.max(b.solarize),
        gamma: (a.gamma + b.gamma).clamp(-0.8, 3.0),
        swap: if b.swap != 0.0 { b.swap } else { a.swap },
        heatmap: a.heatmap.max(b.heatmap),
        tilt: a.tilt.max(b.tilt),
        vhs: a.vhs.max(b.vhs),
    }
}

fn parse_f32(value: &str, fallback: f32) -> f32 {
    value.parse().unwrap_or(fallback)
}


/// Cuántos shaders pueden estar activos a la vez. Cada uno suma pasos al mismo shader de pantalla,
/// y más de dos no solo se ven mal: en móviles modestos cuestan fotogramas.
pub const MAX_ACTIVE: usize = 2;

/// Pone `key=value` en un manifiesto: cambia la línea si ya está y la añade si no.
fn set_manifest_key(text: &str, key: &str, value: &str) -> String {
    let mut out = String::new();
    let mut found = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if !found && trimmed.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key)) {
            out.push_str(&format!("{key}={value}\n"));
            found = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !found {
        out.push_str(&format!("{key}={value}\n"));
    }
    out
}

/// Los shaders activados según su manifiesto, del más antiguo al más reciente. El `order` lo escribe
/// el que activa un shader; los que no lo tienen (manifiestos anteriores al límite) cuentan como
/// los más antiguos, y a igualdad manda el nombre para que el resultado sea siempre el mismo.
fn enabled_oldest_first(root: &Path) -> Vec<(u64, String)> {
    let mut list = Vec::new();
    let Ok(entries) = fs::read_dir(root.join("mods")) else { return list };
    for entry in entries.flatten() {
        let path = entry.path();
        let manifest = path.join("mod.ini");
        if !path.is_dir() || !manifest.is_file() {
            continue;
        }
        let Ok(text) = fs::read_to_string(&manifest) else { continue };
        let mut enabled = true;
        let mut order = 0u64;
        for (key, value) in manifest_pairs(&text) {
            match key.as_str() {
                "enabled" => enabled = !matches!(value.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"),
                "order" => order = value.parse().unwrap_or(0),
                _ => (),
            }
        }
        if enabled {
            list.push((order, entry.file_name().to_string_lossy().into_owned()));
        }
    }
    list.sort();
    list
}

/// Los ids que de verdad se aplican: los [`MAX_ACTIVE`] más recientes de los activados.
fn active_ids(root: &Path) -> std::collections::HashSet<String> {
    let list = enabled_oldest_first(root);
    let skip = list.len().saturating_sub(MAX_ACTIVE);
    list.into_iter().skip(skip).map(|(_, id)| id).collect()
}

/// Si hay más de [`MAX_ACTIVE`] shaders activados, apaga los más antiguos. Devuelve los que apagó.
pub fn enforce_limit(root: &Path) -> Vec<String> {
    let list = enabled_oldest_first(root);
    let extra = list.len().saturating_sub(MAX_ACTIVE);
    let mut disabled = Vec::new();
    for (_, id) in list.into_iter().take(extra) {
        let manifest = root.join("mods").join(&id).join("mod.ini");
        if let Ok(text) = fs::read_to_string(&manifest) {
            if fs::write(&manifest, set_manifest_key(&text, "enabled", "0")).is_ok() {
                disabled.push(id);
            }
        }
    }
    disabled
}

/// Enables or disables a mod from inside the game. Only the manifest and the in-game menu are
/// touched. Al activar uno se apunta cuándo, y si ya había [`MAX_ACTIVE`] se apaga el más antiguo.
pub fn set_enabled(root: &Path, id: &str, enabled: bool) -> bool {
    let manifest = root.join("mods").join(id).join("mod.ini");
    let Ok(text) = fs::read_to_string(&manifest) else { return false };
    let mut out = set_manifest_key(&text, "enabled", if enabled { "1" } else { "0" });
    if enabled {
        let newest = fs::read_dir(root.join("mods"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| fs::read_to_string(entry.path().join("mod.ini")).ok())
            .flat_map(|text| manifest_pairs(&text).filter(|(k, _)| k == "order").filter_map(|(_, v)| v.parse::<u64>().ok()).collect::<Vec<_>>())
            .max()
            .unwrap_or(0);
        out = set_manifest_key(&out, "order", &(newest + 1).to_string());
    }
    if fs::write(&manifest, out).is_err() {
        return false;
    }
    if enabled {
        for off in enforce_limit(root) {
            eprintln!("[shaders] limite de {MAX_ACTIVE}: se apaga {off}");
        }
    }
    refresh_menu(root);
    true
}

/// Rewrites `mods/menu.txt` from the manifests, so the in-game list reflects a live toggle.
pub fn refresh_menu(root: &Path) {
    let mods_dir = root.join("mods");
    let lang = game_language(root);
    let Ok(entries) = fs::read_dir(&mods_dir) else { return };
    let mut mods = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest = path.join("mod.ini");
        if !manifest.is_file() {
            continue;
        }
        let (name, enabled) = parse_manifest(&manifest, lang);
        mods.push((entry.file_name().to_string_lossy().into_owned(), name, enabled));
    }
    mods.sort();
    let text: String = mods.iter().map(|(id, name, enabled)| menu_line(id, name, *enabled)).collect();
    let _ = fs::write(mods_dir.join("menu.txt"), text);
    // El menú del juego se queda mientras haya shaders instalados: ver `try_prepare`.
    let marker = mods_dir.join("active.flag");
    if mods.is_empty() {
        let _ = fs::remove_file(marker);
    } else {
        let _ = fs::write(marker, b"1");
    }
}

/// Same as [`crt_settings`], but for a mod whose manifest says `effect=gb`.
pub fn gb_settings(root: &Path) -> Option<GbSettings> {
    if !master_enabled(root) {
        return None;
    }
    let mods_dir = root.join("mods");
    let entries = fs::read_dir(&mods_dir).ok()?;
    let allowed = active_ids(root);
    for entry in entries.flatten() {
        let path = entry.path();
        if !allowed.contains(&entry.file_name().to_string_lossy().into_owned()) {
            continue;
        }
        if !path.is_dir() {
            continue;
        }
        let manifest = path.join("mod.ini");
        if !manifest.is_file() {
            continue;
        }
        let text = fs::read_to_string(&manifest).ok()?;
        let mut settings = GbSettings::default();
        let mut enabled = true;
        let mut is_gb = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            match key.as_str() {
                "enabled" => {
                    enabled = !matches!(value.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off")
                },
                "effect" => is_gb = value.eq_ignore_ascii_case("gb"),
                "strength" => settings.strength = parse_f32(value, settings.strength),
                "dither" => settings.dither = parse_f32(value, settings.dither),
                "contrast" => settings.contrast = parse_f32(value, settings.contrast),
                "brightness" => settings.brightness = parse_f32(value, settings.brightness),
                _ => (),
            }
        }
        if enabled && is_gb {
            eprintln!("[gb] configuracion encontrada en {}", path.display());
            return Some(settings);
        }
    }
    None
}

/// Whether a mod is currently enabled in its manifest.
pub fn is_enabled(root: &Path, id: &str) -> bool {
    if !master_enabled(root) {
        return false;
    }
    parse_manifest(&root.join("mods").join(id).join("mod.ini"), Lang::Es).1
}


/// Lee los ajustes de sonido de los shaders activos: el lo-fi de la Game Boy (`audio=gb`) y la cinta
/// VHS (`audio=vhs`). Se pueden combinar si hay dos activos.
pub fn gb_audio_settings(root: &Path) -> Option<GbAudioSettings> {
    if !master_enabled(root) {
        return None;
    }
    let entries = fs::read_dir(root.join("mods")).ok()?;
    let allowed = active_ids(root);
    let mut result = GbAudioSettings::default();
    let mut any = false;
    for entry in entries.flatten() {
        let path = entry.path();
        if !allowed.contains(&entry.file_name().to_string_lossy().into_owned()) || !path.is_dir() {
            continue;
        }
        let Ok(text) = fs::read_to_string(path.join("mod.ini")) else { continue };
        let mut enabled = true;
        let mut audio = String::new();
        let mut settings = GbAudioSettings::default();
        for (key, value) in manifest_pairs(&text) {
            match key.as_str() {
                "enabled" => enabled = !matches!(value.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"),
                "audio" => audio = value.to_ascii_lowercase(),
                "audio_bits" => {
                    if let Ok(bits) = value.parse::<u32>() {
                        settings.bits = bits;
                    }
                },
                "audio_rate" => {
                    if let Ok(rate) = value.parse::<u32>() {
                        settings.sample_rate = rate;
                    }
                },
                "audio_mono" => settings.mono = !matches!(value.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"),
                "audio_vhs" => settings.vhs = parse_f32(&value, settings.vhs),
                _ => (),
            }
        }
        if !enabled {
            continue;
        }
        match audio.as_str() {
            "gb" | "gameboy" | "game boy" | "1" | "on" | "yes" => {
                eprintln!("[gb-audio] configuracion encontrada en {}", path.display());
                result.bits = settings.bits;
                result.sample_rate = settings.sample_rate;
                result.mono = settings.mono;
                result.lofi = true;
                any = true;
            },
            "vhs" => {
                eprintln!("[vhs-audio] configuracion encontrada en {}", path.display());
                result.vhs = if settings.vhs > 0.0 { settings.vhs } else { 1.0 };
                any = true;
            },
            _ => (),
        }
    }
    any.then_some(result)
}


fn parse_manifest(path: &Path, lang: Lang) -> (String, bool) {
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut name = None;
    let mut name_en = None;
    let mut name_pt = None;
    let mut enabled = true;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        match key.trim().to_ascii_lowercase().as_str() {
            "name" => name = Some(value.trim().to_string()),
            "name_en" => name_en = Some(value.trim().to_string()),
            "name_pt" => name_pt = Some(value.trim().to_string()),
            "enabled" => {
                enabled = !matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off")
            },
            _ => (),
        }
    }
    let name = match lang {
        Lang::En => name_en.filter(|n| !n.is_empty()).or(name),
        Lang::Pt => name_pt.filter(|n| !n.is_empty()).or(name),
        Lang::Es => name,
    };
    (
        name.unwrap_or_else(|| {
            path.parent()
                .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
                .unwrap_or_default()
        }),
        enabled,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_of(text: &str) -> CrtSettings {
        let mut settings = CrtSettings::neutral();
        for (key, value) in manifest_pairs(text) {
            apply_effect_key(&mut settings, &key, &value);
        }
        settings
    }

    #[test]
    fn builtin_manifests_are_valid() {
        let mut ids = std::collections::HashSet::new();
        for (id, text) in BUILTIN {
            assert!(ids.insert(*id), "id repetido: {id}");
            let pairs: Vec<_> = manifest_pairs(text).collect();
            let get = |key: &str| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
            assert!(get("name").is_some_and(|name| !name.is_empty()), "{id} sin nombre");
            assert!(matches!(get("effect"), Some("crt" | "fx" | "gb")), "{id} con effect no valido");
            assert!(get("description").is_some_and(|text| !text.is_empty()), "{id} sin descripcion");
        }
        assert!(BUILTIN.len() >= 11);
    }

    #[test]
    fn every_fx_shader_changes_something() {
        for (id, text) in BUILTIN {
            if !manifest_pairs(text).any(|(k, v)| k == "effect" && v == "fx") {
                continue;
            }
            assert_ne!(settings_of(text), CrtSettings::neutral(), "{id} no cambia ningun ajuste");
        }
    }

    #[test]
    fn every_builtin_has_english_and_portuguese_texts() {
        for (id, text) in BUILTIN {
            let keys: Vec<_> = manifest_pairs(text).map(|(k, v)| (k, v)).collect();
            for key in BACKFILL_KEYS {
                assert!(keys.iter().any(|(k, v)| k == key && !v.is_empty()), "{id} sin {key}");
            }
        }
    }

    #[test]
    fn backfill_adds_only_the_missing_english_keys() {
        let dir = std::env::temp_dir().join(format!("reloaded-backfill-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("mod.ini");
        // Un manifiesto viejo: con el interruptor cambiado por el jugador y sin textos en inglés.
        fs::write(&manifest, "name=Sepia\nenabled=1\nsepia=0.5\n").unwrap();
        let builtin = "name=Sepia\nenabled=0\nname_en=Sepia EN\ndescription_en=Tints it\nname_pt=Sépia PT\ndescription_pt=Tinge\nsepia=0.9\n";
        backfill_manifest(&manifest, builtin);
        let text = fs::read_to_string(&manifest).unwrap();
        assert!(text.contains("enabled=1"), "no debe pisar el interruptor: {text}");
        assert!(text.contains("sepia=0.5"), "no debe pisar los ajustes: {text}");
        assert!(text.contains("name_en=Sepia EN") && text.contains("description_en=Tints it"), "{text}");
        assert!(text.contains("name_pt=Sépia PT") && text.contains("description_pt=Tinge"), "{text}");
        // Una segunda pasada no duplica nada.
        backfill_manifest(&manifest, builtin);
        assert_eq!(fs::read_to_string(&manifest).unwrap(), text);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn menu_shows_the_english_name_when_the_game_is_in_english() {
        let dir = std::env::temp_dir().join(format!("reloaded-menu-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("mods/lcd")).unwrap();
        fs::create_dir_all(dir.join("data/text")).unwrap();
        fs::write(dir.join("mods/lcd/mod.ini"), "name=Rejilla LCD\nname_en=LCD grid\nname_pt=Grade LCD\nenabled=0\n").unwrap();
        fs::write(dir.join("data/text/config.ini"), " 1").unwrap();
        assert_eq!(game_language(&dir), Lang::En);
        assert_eq!(parse_manifest(&dir.join("mods/lcd/mod.ini"), Lang::En).0, "LCD grid");
        assert_eq!(parse_manifest(&dir.join("mods/lcd/mod.ini"), Lang::Es).0, "Rejilla LCD");
        assert_eq!(parse_manifest(&dir.join("mods/lcd/mod.ini"), Lang::Pt).0, "Grade LCD");
        fs::write(dir.join("data/text/config.ini"), " 2").unwrap();
        assert_eq!(game_language(&dir), Lang::Pt);
        fs::write(dir.join("data/text/config.ini"), " 0").unwrap();
        assert_eq!(game_language(&dir), Lang::Es);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_are_parsed_by_name() {
        let filter = |name: &str| settings_of(&format!("filter={name}")).filter;
        assert_eq!(filter("nearest"), 0.0);
        assert_eq!(filter("bilinear"), 1.0);
        assert_eq!(filter("sharp"), 2.0);
        assert_eq!(filter("scale2x"), 3.0);
    }

    #[test]
    fn merging_keeps_the_strongest_and_multiplies_brightness() {
        let lcd = settings_of("filter=sharp\ngrid=0.5\nbrightness=1.1");
        let sepia = settings_of("filter=scale2x\nsepia=0.9\nbrightness=1.2");
        let merged = merge_effects(lcd, sepia);
        assert_eq!(merged.filter, 3.0);
        assert_eq!(merged.grid, 0.5);
        assert_eq!(merged.sepia, 0.9);
        assert!((merged.brightness - 1.32).abs() < 1e-5);
    }

    fn temp_mods(name: &str, ids: &[&str]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("reloaded-limit-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for id in ids {
            fs::create_dir_all(dir.join("mods").join(id)).unwrap();
            fs::write(dir.join("mods").join(id).join("mod.ini"), "name=X\nenabled=0\neffect=fx\ninvert=1\n").unwrap();
        }
        dir
    }

    #[test]
    fn enabling_a_third_shader_turns_off_the_oldest() {
        let dir = temp_mods("third", &["a", "b", "c", "d"]);
        assert!(set_enabled(&dir, "a", true));
        assert!(set_enabled(&dir, "b", true));
        assert!(is_enabled_manifest(&dir, "a") && is_enabled_manifest(&dir, "b"));
        assert!(set_enabled(&dir, "c", true));
        assert!(!is_enabled_manifest(&dir, "a"), "el mas antiguo se apaga");
        assert!(is_enabled_manifest(&dir, "b") && is_enabled_manifest(&dir, "c"));
        assert!(set_enabled(&dir, "d", true));
        assert!(!is_enabled_manifest(&dir, "b"));
        assert!(is_enabled_manifest(&dir, "c") && is_enabled_manifest(&dir, "d"));
        // Apagar uno deja sitio sin tocar al otro.
        assert!(set_enabled(&dir, "c", false));
        assert!(set_enabled(&dir, "a", true));
        assert!(is_enabled_manifest(&dir, "a") && is_enabled_manifest(&dir, "d") && !is_enabled_manifest(&dir, "c"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn is_enabled_manifest(dir: &Path, id: &str) -> bool {
        parse_manifest(&dir.join("mods").join(id).join("mod.ini"), Lang::Es).1
    }

    #[test]
    fn a_manifest_with_too_many_enabled_is_trimmed_to_the_limit() {
        // Estado anterior al limite: cuatro activados y ninguno con `order`.
        let dir = temp_mods("legacy", &["a", "b", "c", "d"]);
        for id in ["a", "b", "c", "d"] {
            let manifest = dir.join("mods").join(id).join("mod.ini");
            let text = fs::read_to_string(&manifest).unwrap().replace("enabled=0", "enabled=1");
            fs::write(&manifest, text).unwrap();
        }
        assert_eq!(active_ids(&dir).len(), MAX_ACTIVE);
        let off = enforce_limit(&dir);
        assert_eq!(off.len(), 2);
        let on: Vec<_> = ["a", "b", "c", "d"].into_iter().filter(|id| is_enabled_manifest(&dir, id)).collect();
        assert_eq!(on, vec!["c", "d"], "a igualdad quedan los ultimos por nombre");
        assert!(enforce_limit(&dir).is_empty(), "una segunda pasada no cambia nada");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_allowed_shaders_reach_the_renderer() {
        let dir = temp_mods("renderer", &["a", "b", "c"]);
        fs::write(dir.join("mods/enabled.flag"), "1").unwrap();
        for (id, order) in [("a", 1), ("b", 2), ("c", 3)] {
            let manifest = dir.join("mods").join(id).join("mod.ini");
            fs::write(&manifest, format!("name=X\nenabled=1\neffect=fx\norder={order}\ninvert=1\nposterize={}\n", 2 + order)).unwrap();
        }
        let merged = crt_settings(&dir).expect("hay efectos");
        // a (el mas antiguo) no cuenta: el posterizado es el menor de b (4) y c (5).
        assert_eq!(merged.posterize, 4.0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_effect_keys_are_parsed() {
        let s = settings_of("invert=1\nposterize=4\npixelate=3\ncontrast=0.4\nhue=0.5\ntemperature=-0.5\nedge=0.8\nsharpen=0.9\ntint=1\ntint_color=33ff55\ndither=1\nwobble=0.7");
        assert_eq!((s.invert, s.posterize, s.pixelate, s.contrast), (1.0, 4.0, 3.0, 0.4));
        assert_eq!((s.hue, s.temperature, s.edge, s.sharpen, s.dither, s.wobble), (0.5, -0.5, 0.8, 0.9, 1.0, 0.7));
        assert!((s.tint_r - 0.2).abs() < 0.01 && (s.tint_g - 1.0).abs() < 0.01 && (s.tint_b - 1.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn merging_new_effects_combines_them_sensibly() {
        let a = settings_of("contrast=0.3\ntemperature=0.8\nposterize=6\ntint=0.5\ntint_color=ff0000");
        let b = settings_of("contrast=0.2\ntemperature=0.6\nposterize=4\ntint=1\ntint_color=00ff00");
        let m = merge_effects(a, b);
        assert!((m.contrast - 0.5).abs() < 1e-6);
        assert_eq!(m.temperature, 1.0, "la temperatura no pasa de 1");
        assert_eq!(m.posterize, 4.0, "gana el posterizado mas fuerte");
        assert_eq!((m.tint_r, m.tint_g), (0.0, 1.0), "el color es el del monocromo mas fuerte");
        assert_eq!(merge_effects(settings_of("posterize=0"), settings_of("posterize=5")).posterize, 5.0);
    }

    #[test]
    fn scale_filters_and_new_keys_are_parsed() {
        assert_eq!(settings_of("filter=scale4x").filter, 4.0);
        let s = settings_of("duo=1\nduo_dark=000000\nduo_light=ff8000\nhalftone=1\nemboss=0.5\ninterlace=0.4\nbleed=1\nglitch=0.8\nwave=0.7\nsolarize=0.5\ngamma=0.6\nswap=2\nheatmap=1\ntilt=1");
        assert_eq!((s.duo, s.halftone, s.emboss, s.interlace, s.bleed, s.glitch), (1.0, 1.0, 0.5, 0.4, 1.0, 0.8));
        assert_eq!((s.wave, s.solarize, s.gamma, s.swap, s.heatmap, s.tilt), (0.7, 0.5, 0.6, 2.0, 1.0, 1.0));
        assert!((s.light_r - 1.0).abs() < 1e-6 && (s.light_g - 128.0 / 255.0).abs() < 1e-6 && s.light_b == 0.0);
    }

    #[test]
    fn merging_the_new_effects_keeps_the_strongest() {
        let a = settings_of("duo=0.5\nduo_light=ff0000\ngamma=0.3\nswap=1\nglitch=0.2");
        let b = settings_of("duo=1\nduo_light=00ff00\ngamma=0.4\nglitch=0.7");
        let m = merge_effects(a, b);
        assert_eq!((m.light_r, m.light_g), (0.0, 1.0));
        assert!((m.gamma - 0.7).abs() < 1e-6);
        assert_eq!(m.swap, 1.0, "si el segundo no cambia canales se queda el primero");
        assert_eq!(m.glitch, 0.7);
    }

    #[test]
    fn a_newer_builtin_manifest_replaces_the_installed_one_but_keeps_the_switch() {
        let dir = std::env::temp_dir().join(format!("reloaded-rev-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("mod.ini");
        fs::write(&manifest, "name=VHS\nenabled=1\norder=7\nwobble=0.9\n").unwrap();
        refresh_manifest(&manifest, "name=VHS\nenabled=0\nrev=2\nvhs=1.0\n");
        let text = fs::read_to_string(&manifest).unwrap();
        assert!(text.contains("vhs=1.0") && !text.contains("wobble"), "{text}");
        assert!(text.contains("enabled=1") && text.contains("order=7"), "se conserva el interruptor: {text}");
        // Con la misma revision no se toca nada.
        fs::write(&manifest, "name=VHS\nenabled=1\nrev=2\nvhs=0.5\n").unwrap();
        refresh_manifest(&manifest, "name=VHS\nenabled=0\nrev=2\nvhs=1.0\n");
        assert!(fs::read_to_string(&manifest).unwrap().contains("vhs=0.5"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn audio_settings_combine_game_boy_and_vhs() {
        let dir = temp_mods("audio", &["a", "b"]);
        fs::write(dir.join("mods/enabled.flag"), "1").unwrap();
        fs::write(dir.join("mods/a/mod.ini"), "name=A\nenabled=1\norder=1\naudio=gb\naudio_bits=8\n").unwrap();
        fs::write(dir.join("mods/b/mod.ini"), "name=B\nenabled=1\norder=2\naudio=vhs\n").unwrap();
        let both = gb_audio_settings(&dir).expect("hay audio");
        assert!(both.lofi && both.bits == 8 && both.vhs == 1.0);
        fs::write(dir.join("mods/a/mod.ini"), "name=A\nenabled=0\naudio=gb\n").unwrap();
        let only_vhs = gb_audio_settings(&dir).expect("hay audio");
        assert!(!only_vhs.lofi && only_vhs.vhs == 1.0);
        fs::write(dir.join("mods/b/mod.ini"), "name=B\nenabled=0\naudio=vhs\n").unwrap();
        assert!(gb_audio_settings(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
