//! Servidor web local para jugar desde el navegador.
//!
//! El motor sigue corriendo nativo en el PC (Vulkan/DX12/Metal, audio real, acceso al `.exe` del
//! juego); el navegador es solo una pantalla y un teclado. Un servidor HTTP mínimo sirve la página
//! y un WebSocket transporta los frames del canvas hacia el navegador y las teclas de vuelta.
//!
//! No se usa ninguna librería de red: `std::net` y WebSocket a mano. El tráfico es local (o de la
//! red de casa), así que no hace falta un stack completo; a cambio no se añade ninguna dependencia
//! al motor.
//!
//! Se activa con `OPENGMK_WEB=1` (o `OPENGMK_WEB=127.0.0.1:8080`). Sin esa variable no se abre
//! ningún puerto: el comportamiento por defecto no cambia.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    thread,
};

/// Puerto por defecto; el navegador abre esta dirección.
pub const DEFAULT_PORT: u16 = 8123;

/// Ancho y alto de un frame. El canvas del juego es 320x180 y así viaja; el navegador lo escala.
pub const FRAME_WIDTH: u32 = 320;
pub const FRAME_HEIGHT: u32 = 180;

/// Estado compartido entre el motor (que produce frames y consume teclas) y el servidor.
pub struct WebBridge {
    /// Último frame en RGBA, listo para enviar. Se sobrescribe: si el navegador va lento, se salta
    /// frames en vez de acumular memoria.
    frame: Mutex<Vec<u8>>,
    /// Cambia cada vez que hay un frame nuevo, para no reenviar el mismo.
    frame_id: AtomicU32,
    /// Teclas pulsadas que el motor todavía no ha consumido.
    keys: Mutex<Vec<KeyEvent>>,
    running: AtomicBool,
    /// Último instante en que se capturó un frame, para limitar la copia GPU->CPU.
    last_capture: Mutex<std::time::Instant>,
    /// Cuántos clientes hay conectados. Sin nadie mirando no se captura nada.
    clients: AtomicU32,
    /// Muestras de audio mezcladas, en i16 entrelazado, esperando a que el navegador las recoja.
    audio: Mutex<Vec<i16>>,
    /// Cuántos clientes escuchan audio (endpoint aparte del de vídeo).
    audio_clients: AtomicU32,
    /// El navegador confirmó que está reproduciendo de verdad. Hasta entonces el altavoz del PC
    /// sigue sonando: si el navegador no puede (permisos, sin gesto), no se queda todo en silencio.
    audio_confirmed: AtomicBool,
    /// Formato del audio: canales y frecuencia, para que el navegador monte el AudioContext.
    audio_format: Mutex<(u16, u32)>,
}

#[derive(Clone, Copy, Debug)]
pub struct KeyEvent {
    /// Código de tecla virtual del juego (los mismos que usa `input::Button`).
    pub vk: u8,
    pub pressed: bool,
}

impl WebBridge {
    fn new() -> Self {
        Self {
            frame: Mutex::new(vec![0; (FRAME_WIDTH * FRAME_HEIGHT * 4) as usize]),
            frame_id: AtomicU32::new(0),
            keys: Mutex::new(Vec::new()),
            running: AtomicBool::new(true),
            last_capture: Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1)),
            clients: AtomicU32::new(0),
            audio: Mutex::new(Vec::new()),
            audio_clients: AtomicU32::new(0),
            audio_confirmed: AtomicBool::new(false),
            audio_format: Mutex::new((2, 48_000)),
        }
    }

    /// Publica un frame nuevo. `rgba` debe medir `FRAME_WIDTH * FRAME_HEIGHT * 4`.
    pub fn push_frame(&self, rgba: &[u8]) {
        let expected = (FRAME_WIDTH * FRAME_HEIGHT * 4) as usize;
        if rgba.len() != expected {
            return;
        }
        if let Ok(mut frame) = self.frame.lock() {
            frame.copy_from_slice(rgba);
            self.frame_id.fetch_add(1, Ordering::Release);
        }
    }

    /// Teclas pendientes de aplicar, vaciando la cola.
    pub fn take_keys(&self) -> Vec<KeyEvent> {
        self.keys.lock().map(|mut keys| std::mem::take(&mut *keys)).unwrap_or_default()
    }

    fn queue_key(&self, event: KeyEvent) {
        if let Ok(mut keys) = self.keys.lock() {
            keys.push(event);
        }
    }

    fn frame_snapshot(&self) -> (u32, Vec<u8>) {
        let id = self.frame_id.load(Ordering::Acquire);
        let data = self.frame.lock().map(|frame| frame.clone()).unwrap_or_default();
        (id, data)
    }

    /// `true` si toca capturar un frame: hay alguien conectado y pasaron 50 ms (20 fps).
    pub fn should_capture(&self) -> bool {
        if self.clients.load(Ordering::Acquire) == 0 {
            return false;
        }
        let Ok(mut last) = self.last_capture.lock() else { return false };
        if last.elapsed() < std::time::Duration::from_millis(15) {
            return false;
        }
        *last = std::time::Instant::now();
        true
    }

    /// El mezclador publica aquí lo que está sonando. Se convierte a i16 para que viaje a la mitad
    /// de tamaño que en f32, y se descarta si nadie escucha o si el navegador va muy retrasado.
    pub fn push_audio(&self, samples: &[f32], channels: u16, sample_rate: u32) {
        if self.audio_clients.load(Ordering::Acquire) == 0 {
            return;
        }
        let Ok(mut format) = self.audio_format.lock() else { return };
        *format = (channels.max(1), sample_rate.max(8_000));
        drop(format);
        let Ok(mut queue) = self.audio.lock() else { return };
        // Tope de medio segundo: si el navegador se atasca, se tira lo viejo en vez de acumular
        // memoria y que el sonido vaya cada vez más retrasado.
        let limit = (sample_rate as usize * channels as usize / 2).max(8_192);
        if queue.len() > limit {
            let drop = queue.len() - limit;
            queue.drain(..drop);
        }
        queue.extend(samples.iter().map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16));
    }

    fn take_audio(&self) -> Vec<i16> {
        self.audio.lock().map(|mut queue| std::mem::take(&mut *queue)).unwrap_or_default()
    }

    fn audio_format(&self) -> (u16, u32) {
        self.audio_format.lock().map(|f| *f).unwrap_or((2, 48_000))
    }

    fn audio_joined(&self) {
        self.audio_clients.fetch_add(1, Ordering::AcqRel);
    }

    fn audio_left(&self) {
        if self.audio_clients.fetch_sub(1, Ordering::AcqRel) <= 1 {
            // Se fue el último: el altavoz del PC vuelve a sonar.
            self.audio_confirmed.store(false, Ordering::Release);
        }
    }

    fn client_joined(&self) {
        self.clients.fetch_add(1, Ordering::AcqRel);
    }

    fn client_left(&self) {
        self.clients.fetch_sub(1, Ordering::AcqRel);
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::Release);
    }
}

/// Puente global, para no tener que añadir un campo a `Game` (que tiene decenas de campos).
static BRIDGE: std::sync::OnceLock<Arc<WebBridge>> = std::sync::OnceLock::new();

/// Puente activo, si el servidor está encendido.
pub fn bridge() -> Option<&'static Arc<WebBridge>> {
    BRIDGE.get()
}

/// `true` si algún navegador está escuchando audio, para no mezclar en balde.
pub fn has_audio_listeners() -> bool {
    bridge().is_some_and(|bridge| bridge.audio_clients.load(Ordering::Acquire) > 0)
}

/// `true` solo si hay un navegador conectado que quiere un frame ahora. Los renderers lo consultan
/// ANTES de copiar el lienzo de la GPU a la CPU: esa copia es cara y, en wgpu, bloquea hasta que
/// la GPU termina, asi que no puede hacerse en cada frame cuando el servidor web esta apagado.
pub fn wants_frame() -> bool {
    bridge().is_some_and(|web| web.should_capture())
}

/// Publica el lienzo al navegador si toca capturar. Se llama desde el render, en los dos caminos
/// que presentan (el frame normal y las surfaces del combate/transiciones).
pub fn publish_canvas(canvas: Option<(u32, u32, Vec<u8>)>) {
    let Some(web) = bridge() else { return };
    if !web.should_capture() {
        return;
    }
    let Some((width, height, pixels)) = canvas else { return };
    if width == FRAME_WIDTH && height == FRAME_HEIGHT {
        web.push_frame(&pixels);
    }
}

/// `true` solo cuando el navegador confirmó que está reproduciendo. Es lo que permite silenciar
/// el altavoz del PC sin riesgo de quedarse sin sonido en ningún sitio.
pub fn audio_is_playing_in_browser() -> bool {
    bridge().is_some_and(|bridge| bridge.audio_confirmed.load(Ordering::Acquire))
}

/// Marca que el navegador ya está sonando.
pub fn confirm_browser_audio() {
    if let Some(bridge) = bridge() {
        bridge.audio_confirmed.store(true, Ordering::Release);
    }
}

/// Arranca el servidor si `OPENGMK_WEB` está definido. Devuelve el puente para que el motor
/// publique frames y lea teclas, o `None` si está desactivado.
pub fn start() -> Option<Arc<WebBridge>> {
    let spec = std::env::var("OPENGMK_WEB").ok()?;
    let address = if spec.is_empty() || spec == "1" {
        format!("127.0.0.1:{DEFAULT_PORT}")
    } else if spec.contains(':') {
        spec
    } else {
        format!("127.0.0.1:{spec}")
    };
    let listener = TcpListener::bind(&address).ok()?;
    listener.set_nonblocking(false).ok()?;
    let bridge = Arc::new(WebBridge::new());
    eprintln!("[web] jugando desde el navegador en http://{address}");
    let _ = BRIDGE.set(Arc::clone(&bridge));

    let server = Arc::clone(&bridge);
    thread::Builder::new()
        .name("opengmk-web".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                if !server.is_running() {
                    break;
                }
                let client = Arc::clone(&server);
                // Un hilo por petición: son pocas y de corta vida (HTTP) o una sola larga (WS).
                let _ = thread::Builder::new().name("opengmk-web-client".into()).spawn(move || {
                    let _ = handle_client(stream, &client);
                });
            }
        })
        .ok()?;
    Some(bridge)
}

fn handle_client(mut stream: TcpStream, bridge: &Arc<WebBridge>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10))).ok();
    let mut head = [0u8; 4096];
    let read = stream.read(&mut head)?;
    if read == 0 {
        return Ok(());
    }
    let request = String::from_utf8_lossy(&head[..read]);
    let path = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("/");

    if path == "/ws" {
        return serve_websocket(stream, bridge, &request);
    }
    if path == "/audio" {
        return serve_audio(stream, bridge, &request);
    }
    serve_index(stream)
}

fn serve_index(mut stream: TcpStream) -> std::io::Result<()> {
    let body = include_str!("web/index.html");
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n{}",
        body.len(),
        body,
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

/// Acepta el upgrade y manda frames. Los mensajes del navegador son teclas: 2 bytes
/// (`vk`, `accion`) donde accion es 1 al pulsar y 0 al soltar.
fn serve_websocket(mut stream: TcpStream, bridge: &Arc<WebBridge>, request: &str) -> std::io::Result<()> {
    let Some(key) = header(request, "sec-websocket-key") else {
        return Ok(());
    };
    let accept = websocket_accept(&key);
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()?;
    stream.set_read_timeout(Some(std::time::Duration::from_millis(16))).ok();
    stream.set_nodelay(true).ok();
    bridge.client_joined();
    // Se sale del bucle por cualquier vía, así que el contador se descuenta en un guardia.
    struct Leave<'a>(&'a Arc<WebBridge>);
    impl Drop for Leave<'_> {
        fn drop(&mut self) {
            self.0.client_left();
        }
    }
    let _leave = Leave(bridge);

    let mut last_id = u32::MAX;
    let mut read_buffer = Vec::new();
    loop {
        if !bridge.is_running() {
            break;
        }
        // Leer teclas sin bloquear: el timeout de 16 ms equivale a un frame.
        let mut chunk = [0u8; 256];
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                read_buffer.extend_from_slice(&chunk[..n]);
                for message in drain_messages(&mut read_buffer) {
                    apply_key_message(bridge, &message);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock || error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }

        let (id, frame) = bridge.frame_snapshot();
        if id != last_id && !frame.is_empty() {
            last_id = id;
            if write_binary(&mut stream, &frame).is_err() {
                break;
            }
        }
    }
    Ok(())
}

/// Audio por WebSocket: primero un mensaje de texto con `canales:frecuencia`, después tramas
/// binarias con muestras i16 entrelazadas. El navegador las encola en un AudioContext.
fn serve_audio(mut stream: TcpStream, bridge: &Arc<WebBridge>, request: &str) -> std::io::Result<()> {
    let Some(key) = header(request, "sec-websocket-key") else { return Ok(()) };
    let accept = websocket_accept(&key);
    stream.write_all(format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    ).as_bytes())?;
    stream.flush()?;
    stream.set_nodelay(true).ok();

    let (channels, rate) = bridge.audio_format();
    write_text(&mut stream, &format!("{channels}:{rate}"))?;
    bridge.audio_joined();
    struct Leave<'a>(&'a Arc<WebBridge>);
    impl Drop for Leave<'_> {
        fn drop(&mut self) {
            self.0.audio_left();
        }
    }
    let _leave = Leave(bridge);

    let mut incoming = Vec::new();
    let mut buffer = [0u8; 256];
    loop {
        if !bridge.is_running() {
            break;
        }
        // El navegador avisa con "playing" cuando el AudioContext ya arrancó de verdad.
        stream.set_read_timeout(Some(std::time::Duration::from_millis(1))).ok();
        if let Ok(n) = stream.read(&mut buffer) {
            if n == 0 {
                break;
            }
            incoming.extend_from_slice(&buffer[..n]);
            for message in drain_messages(&mut incoming) {
                if message == b"playing" {
                    confirm_browser_audio();
                }
            }
        }
        let samples = bridge.take_audio();
        if samples.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        if write_binary(&mut stream, &bytes).is_err() {
            break;
        }
    }
    Ok(())
}

/// Tramas de texto: el audio usa una al principio para anunciar su formato.
fn write_text(stream: &mut TcpStream, text: &str) -> std::io::Result<()> {
    let payload = text.as_bytes();
    let mut frame = Vec::with_capacity(payload.len() + 4);
    frame.push(0x81);
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame)?;
    stream.flush()
}

/// Aplica un mensaje del navegador. Muy simple a propósito: `vk` y estado.
fn apply_key_message(bridge: &Arc<WebBridge>, message: &[u8]) {
    let Some((&vk, rest)) = message.split_first() else { return };
    let pressed = rest.first().copied().unwrap_or(1) != 0;
    bridge.queue_key(KeyEvent { vk, pressed });
}

fn header(request: &str, name: &str) -> Option<String> {
    request.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim().to_string())
    })
}

/// `Sec-WebSocket-Accept`: SHA-1 del key + el GUID del protocolo, en base64.
fn websocket_accept(key: &str) -> String {
    let mut input = key.as_bytes().to_vec();
    input.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64(&sha1(&input))
}

/// WebSocket exige frames con máscara del cliente y sin máscara del servidor. Solo se envían
/// tramas binarias completas (FIN=1), que es lo único que hacen falta aquí.
fn write_binary(stream: &mut TcpStream, payload: &[u8]) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(payload.len() + 10);
    frame.push(0x82); // FIN + binario
    let len = payload.len();
    if len < 126 {
        frame.push(len as u8);
    } else if len <= u16::MAX as usize {
        frame.push(126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame)?;
    stream.flush()
}

/// Extrae las tramas completas del búfer y las desenmascara.
fn drain_messages(buffer: &mut Vec<u8>) -> Vec<Vec<u8>> {
    let mut messages = Vec::new();
    loop {
        if buffer.len() < 2 {
            break;
        }
        let masked = buffer[1] & 0x80 != 0;
        let mut length = (buffer[1] & 0x7F) as usize;
        let mut offset = 2;
        if length == 126 {
            if buffer.len() < 4 {
                break;
            }
            length = u16::from_be_bytes([buffer[2], buffer[3]]) as usize;
            offset = 4;
        } else if length == 127 {
            if buffer.len() < 10 {
                break;
            }
            length = u64::from_be_bytes(buffer[2..10].try_into().unwrap()) as usize;
            offset = 10;
        }
        let mask_length = if masked { 4 } else { 0 };
        if buffer.len() < offset + mask_length + length {
            break;
        }
        let mask = if masked { Some(buffer[offset..offset + 4].to_vec()) } else { None };
        offset += mask_length;
        let mut payload = buffer[offset..offset + length].to_vec();
        if let Some(mask) = mask {
            for (index, byte) in payload.iter_mut().enumerate() {
                *byte ^= mask[index % 4];
            }
        }
        messages.push(payload);
        buffer.drain(..offset + length);
    }
    messages
}

/// SHA-1 mínimo. Solo se usa para el handshake del WebSocket.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut message = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks(64) {
        let mut w = [0u32; 80];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([
                chunk[index * 4],
                chunk[index * 4 + 1],
                chunk[index * 4 + 2],
                chunk[index * 4 + 3],
            ]);
        }
        for index in 16..80 {
            w[index] = (w[index - 3] ^ w[index - 8] ^ w[index - 14] ^ w[index - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (index, word) in w.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (index, word) in h.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}
