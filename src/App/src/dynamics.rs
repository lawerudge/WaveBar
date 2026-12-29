//! Player-only dynamics. The UI sees the word accent and four frequency levels, never samples or a desktop mix.
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::core::{implement, Interface, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{Endpoints::IAudioMeterInformation, *};
use windows::Win32::System::Com::{CoCreateInstance, StructuredStorage::*, BLOB, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VT_BLOB;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

#[derive(Default)]
struct Readings {
    accent: AtomicU32,
    bars: AtomicU32,
}

#[derive(Default)]
pub struct Listener {
    source: String,
    level: Arc<Readings>,
}

impl Listener {
    pub fn follow(&mut self, source: &str) {
        if source == self.source {
            return;
        }
        // Replacing the Arc also disconnects the previous worker, including a late activation.
        self.source = source.to_owned();
        self.level = Arc::default();
        if source.is_empty() {
            return;
        }
        let level = self.level.clone();
        let player = player_key(source);
        let _ = std::thread::Builder::new()
            .name("WaveBar dynamics".into())
            .spawn(move || {
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                    return;
                }
                listen(&player, &level);
                unsafe {
                    RoUninitialize();
                }
            });
    }

    pub fn value(&self) -> f32 {
        f32::from_bits(self.level.accent.load(Ordering::Relaxed))
    }
    #[cfg(test)]
    pub(crate) fn set_test_bars(&self, heights: [u8; 4]) {
        self.level
            .bars
            .store(u32::from_le_bytes(heights), Ordering::Relaxed);
    }

    pub fn bars(&self) -> [u8; 4] {
        self.level.bars.load(Ordering::Relaxed).to_le_bytes()
    }
}

pub(crate) fn player_key(name: &str) -> String {
    let name = name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(name)
        .to_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    if stem.starts_with("spotifyab.spotifymusic_") {
        return "spotify".into();
    }
    if stem.starts_with("appleinc.applemusic_") {
        return "applemusic".into();
    }
    if stem.starts_with("microsoft.zunemusic_") {
        return "microsoft.media.player".into();
    }
    // A media session often reports an AppUserModelID while Core Audio
    // reports a localized executable path. Match the music app, never a browser.
    let package = stem.split('!').next().unwrap_or(stem);
    let known = |package:&str| {
        let compact: String = package.chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-' | '_' | '·'))
            .collect();
        matches!(compact.as_str(),
            "ruyandexmusic" | "yandexmusic" | "яндексмузыка" |
            "musicyandexru" | "musicyandexcom" | "musicyandex" |
            "ruyandexdesktopmusic" | "ruyandexmusicdesktop" | "yandexmusicdesktop" |
            "comyandexmusic" | "comyandexmusicdesktop" | "comyandexdesktopmusic" |
            "comsquirrelyandexmusicyandexmusic" | "comsquirrelyandexmusicяндексмузыка" |
            "comsquirrelyandexmusic" | "comsquirrelяндексмузыкаяндексмузыка" |
            "yandexllcyandexmusic" | "yandexyandexmusic" | "yandexmusicclient" |
            "electronappyandexmusic" | "electronappяндексмузыка" | "appyandexmusic" |
            "yandexmusicapp" | "yandexmusicbeta" | "яндексмузыкабета"
        )
    };
    if known(package) || package.rsplit_once('_').is_some_and(|(id,_)|known(id)) {
        return "yandexmusic".into();
    }
    stem.to_owned()
}

pub(crate) unsafe fn matches_player(pid: u32, player: &str) -> bool {
    if pid == 0 || player.is_empty() {
        return false;
    }
    let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return false;
    };
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    let ok = QueryFullProcessImageNameW(
        handle,
        Default::default(),
        PWSTR(path.as_mut_ptr()),
        &mut len,
    );
    let _ = CloseHandle(handle);
    ok.is_ok() && player_key(&String::from_utf16_lossy(&path[..len as usize])) == player
}

struct Player {
    pid: u32,
    session: IAudioSessionControl,
    meter: Option<IAudioMeterInformation>,
    volume: Option<ISimpleAudioVolume>,
    output: Option<Endpoints::IAudioEndpointVolume>,
}

impl Player {
    // Process loopback can contain samples even with the Windows mixer muted.
    unsafe fn audible(&self) -> bool {
        !self.volume.as_ref().is_some_and(|v| {
            v.GetMute().is_ok_and(|m| m.as_bool())
                || v.GetMasterVolume().is_ok_and(|gain| gain <= 0.0)
        }) && !self.output.as_ref().is_some_and(|v| {
            v.GetMute().is_ok_and(|m| m.as_bool())
                || v.GetMasterVolumeLevelScalar().is_ok_and(|gain| gain <= 0.0)
        })
    }
    unsafe fn find(name: &str) -> Option<Self> {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let outputs = devices
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .ok()?;
        for i in 0..outputs.GetCount().ok()? {
            let Ok(device) = outputs.Item(i) else {
                continue;
            };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                continue;
            };
            for n in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(session) = sessions.GetSession(n) else {
                    continue;
                };
                if session.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let Ok(pid) = session
                    .cast::<IAudioSessionControl2>()
                    .and_then(|s| s.GetProcessId())
                else {
                    continue;
                };
                if matches_player(pid, name) {
                    return Some(Self {
                        pid,
                        meter: session.cast().ok(),
                        volume: session.cast().ok(),
                        output: device.Activate(CLSCTX_ALL, None).ok(),
                        session,
                    });
                }
            }
        }
        None
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(
        &self,
        _: windows_core::Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows_core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

struct Stream {
    client: IAudioClient,
    input: IAudioCaptureClient,
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

impl Stream {
    // This virtual endpoint is restricted to the matched music process. Never substitute
    // a system-wide output or microphone if process loopback isn't available.
    unsafe fn open(pid: u32) -> windows_core::Result<Self> {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        let blob = BLOB {
            cbSize: size_of_val(&params) as u32,
            pBlobData: std::ptr::addr_of_mut!(params).cast(),
        };
        // The blob borrows stack data. PropVariantClear would try to CoTaskMemFree it.
        let variant = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    Anonymous: PROPVARIANT_0_0_0 { blob },
                    ..Default::default()
                }),
            },
        });
        let (tx, rx) = mpsc::channel();
        let ready: IActivateAudioInterfaceCompletionHandler = Ready(tx).into();
        let op = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &ready,
        )?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| windows_core::Error::from_hresult(windows::Win32::Foundation::E_ABORT))?;
        let mut result = windows_core::HRESULT::default();
        let mut obj = None;
        op.GetActivateResult(&mut result, &mut obj)?;
        result.ok()?;
        let client: IAudioClient = obj.ok_or_else(windows_core::Error::empty)?.cast()?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 192000,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            1_000_000,
            0,
            &format,
            None,
        )?;
        let input = client.GetService()?;
        client.Start()?;
        Ok(Self { client, input })
    }

    unsafe fn read(&self, band: &mut Band, spectrum: &mut Spectrum) -> windows_core::Result<()> {
        for _ in 0..16 {
            if self.input.GetNextPacketSize()? == 0 {
                break;
            }
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            self.input
                .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            if frames == 0 {
                break;
            }
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                *band = Band::default();
                spectrum.silence(frames);
            } else {
                let samples = std::slice::from_raw_parts(data.cast::<i16>(), frames as usize * 2);
                for pair in samples.as_chunks::<2>().0 {
                    band.add((pair[0] as f32 + pair[1] as f32) / 65536.0);
                    spectrum.add([pair[0] as f32 / 32768., pair[1] as f32 / 32768.]);
                }
            }
            self.input.ReleaseBuffer(frames)?;
        }
        Ok(())
    }
}

// Separate stereo energy for bass, low mids, presence and treble.
// The process loopback format is fixed at 48 kHz. A pair of low-pass
// stages per crossover limits leakage into non-adjacent bands.
#[derive(Default)]
struct Spectrum {
    filters: [[[f32; 2]; 3]; 2],
    energy: [f32; 4],
    frames: u32,
}

impl Spectrum {
    fn silence(&mut self, frames: u32) {
        self.filters = Default::default();
        self.frames += frames;
    }

    fn add(&mut self, stereo: [f32; 2]) {
        self.frames += 1;
        for (x, filters) in stereo.into_iter().zip(&mut self.filters) {
            let mut last = 0.;
            // 1 - exp(-2*pi*f/fs), for 180, 850 and 3800 Hz.
            for (i, k) in [0.02329, 0.1053, 0.3919].into_iter().enumerate() {
                let [a, b] = &mut filters[i];
                *a += k * (x - *a);
                *b += k * (*a - *b);
                self.energy[i] += (*b - last).powi(2);
                last = *b;
            }
            self.energy[3] += (x - last).powi(2);
        }
    }

    fn take(&mut self) -> Option<[f32; 4]> {
        let n = std::mem::take(&mut self.frames);
        if n == 0 {
            return None;
        }
        Some(std::mem::take(&mut self.energy).map(|v| (v / (n * 2) as f32).sqrt()))
    }
}

#[derive(Default)]
struct Bars {
    heights: [f32; 4],
    reference: f32,
    quiet: f32,
}
impl Bars {
    fn update(&mut self, rms: Option<[f32; 4]>, dt: f32) -> [u8; 4] {
        let values = rms.unwrap_or_default();
        // Quiet players can deliver only a few 16-bit steps of signal.
        // Gate before applying gain so digital silence and quantization
        // noise never get amplified into a moving display.
        let peak = values.iter().copied().fold(0., f32::max);
        let audible = peak > 0.000055;
        self.reference = (self.reference * (-dt / 2.5).exp()).max(peak).max(0.00032);
        if audible {
            self.quiet = 0.;
        } else {
            self.quiet += dt;
            if self.quiet >= 0.12 {
                self.heights = [0.; 4];
            }
        }
        // A common reference preserves the relative strength of each band.
        // Attack is short enough for a kick. Release smooths between packets.
        for (h, v) in self.heights.iter_mut().zip(values) {
            let target = if audible {
                ((v - 0.00002) / (self.reference * 1.15))
                    .clamp(0., 1.)
                    .sqrt()
            } else {
                0.
            };
            let tau = if target > *h { 0.02 } else { 0.074 };
            *h += (target - *h) * (1. - (-dt / tau).exp());
        }
        self.heights.map(|v| (v * 255.).round() as u8)
    }
}

// 40 ms of the centre channel, averaged down to 8 kHz. Attenuate bass and treble
// so that kick drums and cymbals don't dominate the periodicity estimate.
struct Band {
    samples: [f32; 320],
    cursor: usize,
    sum: f32,
    count: u32,
    low: f32,
    mid: f32,
}

impl Default for Band {
    fn default() -> Self {
        Self {
            samples: [0.0; 320],
            cursor: 0,
            sum: 0.0,
            count: 0,
            low: 0.0,
            mid: 0.0,
        }
    }
}

impl Band {
    fn add(&mut self, x: f32) {
        self.sum += x;
        self.count += 1;
        if self.count != 6 {
            return;
        }
        let sample = self.sum / 6.0;
        self.low += 0.155 * (sample - self.low);
        self.mid += 0.68 * (sample - self.low - self.mid);
        self.samples[self.cursor] = self.mid;
        self.cursor = (self.cursor + 1) % self.samples.len();
        self.count = 0;
        self.sum = 0.0;
    }

    fn measure(&self) -> (f32, Option<f32>) {
        let mut x = self.samples;
        x.rotate_left(self.cursor);
        let energy: f32 = x.iter().map(|v| v * v).sum();
        let rms = (energy / x.len() as f32).sqrt();
        if rms < 0.0001 {
            return (0.0, None);
        }
        let mut scores = [0.0f32; 83];
        let reference: f32 = x[82..].iter().map(|v| v * v).sum();
        for lag in 12..=82 {
            let (mut dot, mut other) = (0.0, 0.0);
            for i in 82..x.len() {
                dot += x[i] * x[i - lag];
                other += x[i - lag] * x[i - lag];
            }
            scores[lag] = 2.0 * dot / (reference + other + 1e-10);
        }
        let floor = 0.54f32.max(scores.iter().copied().fold(0.0, f32::max) * 0.90);
        let lag = (13..82).find(|&i| {
            scores[i] >= floor && scores[i] > scores[i - 1] && scores[i] >= scores[i + 1]
        });
        (rms, lag.map(|i| 8000.0 / i as f32))
    }
}

#[derive(Default)]
struct Envelope {
    mean: f32,
    pitch: f32,
    accent: f32,
    quiet: u32,
}

impl Envelope {
    fn update(&mut self, amplitude: f32, pitch: Option<f32>) -> f32 {
        if self.mean == 0.0 {
            self.mean = amplitude;
        }
        let rise = ((amplitude / self.mean.max(0.0001) - 1.08) * 1.2).clamp(0.0, 1.0);
        self.mean += (amplitude - self.mean) * if amplitude > self.mean { 0.045 } else { 0.016 };
        let mut bend = 0.0;
        if let Some(hz) = pitch {
            if self.pitch > 0.0 {
                let semitones = (12.0 * (hz / self.pitch).log2()).abs();
                if semitones < 9.0 {
                    bend = ((semitones - 0.9) * 0.26).clamp(0.0, 1.0);
                }
            }
            self.pitch = hz;
            self.quiet = 0;
        } else {
            self.quiet = self.quiet.saturating_add(1);
            if self.quiet > 5 {
                self.pitch = 0.0;
            }
        }
        let target = (rise + bend * 0.78).min(1.0);
        self.accent += (target - self.accent) * if target > self.accent { 0.68 } else { 0.12 };
        self.accent
    }
}

fn listen(name: &str, level: &Arc<Readings>) {
    while Arc::strong_count(level) > 1 {
        let Some(player) = (unsafe { Player::find(name) }) else {
            std::thread::sleep(Duration::from_millis(1200));
            continue;
        };
        let mut stream = unsafe { Stream::open(player.pid) }.ok();
        let mut band = Band::default();
        let mut envelope = Envelope::default();
        let mut spectrum = Spectrum::default();
        let mut bars = Bars::default();
        let mut last = Instant::now();
        let mut last_packet = last;
        let mut check = last;
        let mut audible = unsafe { player.audible() };
        while Arc::strong_count(level) > 1 {
            if check.elapsed() >= Duration::from_millis(100) {
                if unsafe { player.session.GetState() }.ok() != Some(AudioSessionStateActive) {
                    break;
                }
                audible = unsafe { player.audible() };
                check = Instant::now();
            }
            if let Some(s) = &stream {
                if unsafe { s.read(&mut band, &mut spectrum) }.is_err() {
                    stream = None;
                }
            }
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32();
            last = now;
            let energy = spectrum.take();
            if energy.is_some() {
                last_packet = now;
            }
            if now.duration_since(last_packet) > Duration::from_millis(80) {
                band = Band::default();
            }
            let (rms, pitch) = if stream.is_some() {
                band.measure()
            } else {
                (0., None)
            };
            let peak = if stream.is_none() || rms == 0. {
                player
                    .meter
                    .as_ref()
                    .and_then(|m| unsafe { m.GetPeakValue() }.ok())
                    .unwrap_or_default()
            } else {
                0.
            };
            // Older Windows provides only a session peak, so all four bars
            // show the same measured level there. Never simulate a spectrum.
            let levels = if !audible {
                bars = Bars::default();
                [0; 4]
            } else if stream.is_some() {
                bars.update(energy, dt)
            } else {
                bars.update(Some([peak * 0.7; 4]), dt)
            };
            level
                .bars
                .store(u32::from_le_bytes(levels), Ordering::Relaxed);
            level.accent.store(
                envelope
                    .update(if rms > 0. { rms } else { peak * 0.22 }, pitch)
                    .to_bits(),
                Ordering::Relaxed,
            );
            std::thread::sleep(Duration::from_millis(16));
        }
        level.accent.store(0, Ordering::Relaxed);
        level.bars.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, volume: f32) -> (f32, Option<f32>) {
        let mut band = Band::default();
        for i in 0..2400 {
            band.add(volume * (i as f32 * hz * std::f32::consts::TAU / 48000.0).sin());
        }
        band.measure()
    }

    #[test]
    fn volume_and_pitch_changes_accent_steady_notes_then_settle() {
        let (rms, pitch) = tone(200.0, 0.1);
        assert!((pitch.unwrap() - 200.0).abs() < 5.0);
        let mut env = Envelope::default();
        assert_eq!(env.update(rms, pitch), 0.0);
        let (_, higher) = tone(250.0, 0.1);
        assert!(env.update(rms, higher) > 0.3);
        for _ in 0..50 {
            env.update(rms, higher);
        }
        assert!(env.accent < 0.01);
        assert!(env.update(rms * 3.0, higher) > 0.6);
        assert_eq!(tone(220.0, 0.0), (0.0, None));
    }

    #[test]
    fn equalizer_separates_stereo_tones_and_stops_without_packets() {
        for (channel, hz) in [53., 400., 1800., 9500.].into_iter().enumerate() {
            let mut spectrum = Spectrum::default();
            let mut bars = Bars::default();
            for frame in 0..12 {
                for sample in 0..768 {
                    let x = 0.15
                        * ((frame * 768 + sample) as f32 * hz * std::f32::consts::TAU / 48000.)
                            .sin();
                    spectrum.add([x, -x]);
                }
                let levels = bars.update(spectrum.take(), 0.016);
                if frame == 11 {
                    assert!(levels[channel] > 100);
                    assert_eq!(
                        levels.iter().enumerate().max_by_key(|(_, v)| *v).unwrap().0,
                        channel,
                        "{hz}: {levels:?}"
                    );
                }
            }
            for _ in 0..9 {
                bars.update(spectrum.take(), 0.016);
            }
            assert_eq!(bars.update(None, 0.016), [0; 4]);
            spectrum.silence(768);
            assert_eq!(bars.update(spectrum.take(), 0.016), [0; 4]);
        }
        assert_eq!(
            Bars::default().update(Some([1. / 32768.; 4]), 0.016),
            [0; 4]
        );
    }

    #[test]
    fn quiet_music_above_the_pcm_noise_floor_still_moves() {
        let mut bars = Bars::default();
        for _ in 0..10 {
            bars.update(Some([0.000177, 0.0002, 0.000152, 0.000105]), 0.016);
        }
        let live = bars.update(Some([0.000177, 0.0002, 0.000152, 0.000105]), 0.016);
        assert!(live[1] > 120 && live[1] > live[0] && live[0] > live[2] && live[2] > live[3]);
        for _ in 0..8 {
            bars.update(Some([0.; 4]), 0.016);
        }
        assert_eq!(bars.update(Some([0.; 4]), 0.016), [0; 4]);
    }

    #[test]
    fn match_player_executable_without_substring_matches() {
        assert_eq!(
            player_key("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            player_key("Spotify.exe")
        );
        assert_ne!(player_key("Spotify.exe"), player_key("SpotifyHelper.exe"));
        for name in [
            "Yandex Music.exe",
            "YandexMusic.exe",
            "Yandex-Music.exe",
            "Яндекс Музыка.exe",
            "ru.yandex.music!App",
        ] {
            assert_eq!(player_key("ru.yandex.music"), player_key(name));
        }
    }

    #[test]
    #[ignore = "Checks Windows process loopback on a playing Spotify session or the test process"]
    fn audio_endpoint_smoke() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let player = Player::find("spotify");
            let pid = player
                .as_ref()
                .map(|p| p.pid)
                .unwrap_or_else(std::process::id);
            let stream = Stream::open(pid).expect("per-player endpoint");
            let mut band = Band::default();
            let mut spectrum = Spectrum::default();
            let mut bars = Bars::default();
            let mut max_levels = [0u8; 4];
            let mut peak = [0f32; 4];
            let mut readings = std::collections::BTreeSet::new();
            let mut received = false;
            let mut tonal = false;
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(16));
                stream
                    .read(&mut band, &mut spectrum)
                    .expect("process loopback packet");
                let (rms, pitch) = band.measure();
                let packet = spectrum.take();
                let heights = bars.update(packet, 0.016);
                for i in 0..4 {
                    peak[i] = peak[i].max(packet.unwrap_or_default()[i]);
                    max_levels[i] = max_levels[i].max(heights[i]);
                }
                readings.insert(heights);
                received |= rms > 0.0;
                tonal |= pitch.is_some();
            }
            println!("session matched = {}, signal = {received}, pitched = {tonal}, rms {peak:?}, audible {:?}, maxima {max_levels:?}, distinct samples {}",player.is_some(),player.as_ref().map(|p|p.audible()),readings.len());
            drop(stream);
            drop(player);
            RoUninitialize();
        }
    }
}
