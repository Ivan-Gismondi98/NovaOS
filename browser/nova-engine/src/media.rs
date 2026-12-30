//! Audio e video, da `nova-media` alle interfacce di Servo.
//!
//! Servo chiede il file alla rete e lo passa qui a pezzi; le immagini tornano alla pagina, il suono va al browser. Il motore non
//! raggiunge nessun dispositivo audio.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use nova_engine_protocol::{Event, MAX_PART, SOUND_FRAME, SOUND_RATE};
use nova_media::{
    Feed, Fetch, Frame, Full, News, Picture, RATE, Screen, Speaker, Support, support,
};
use servo_base::generic_channel::{self, GenericCallback};
use servo_malloc_size_of::{MallocSizeOf, MallocSizeOfOps};
use servo_media::audio::context::{AudioContext, AudioContextOptions};
use servo_media::audio::sink::AudioSinkError;
use servo_media::player::audio::AudioRenderer;
use servo_media::player::context::PlayerGLContext;
use servo_media::player::metadata::Metadata;
use servo_media::player::video::{Buffer, VideoFrame, VideoFrameData, VideoFrameRenderer};
use servo_media::player::{PlaybackState, Player, PlayerError, PlayerEvent, SeekLock, StreamType};
use servo_media::streams::capture::MediaTrackConstraintSet;
use servo_media::streams::device_monitor::MediaDeviceMonitor;
use servo_media::streams::registry::MediaStreamId;
use servo_media::streams::{MediaOutput, MediaSocket, MediaStreamType};
use servo_media::webrtc::{WebRtcController, WebRtcSignaller};
use servo_media::{
    Backend, ClientContextId, MediaInstance, MediaInstanceError, ServoMedia, SupportsMediaType,
};
use servo_media_dummy::DummyBackend;

use crate::output::Output;
use crate::pace;

const _: () = assert!(SOUND_RATE == RATE);

/// Lettori aperti insieme. Ognuno ha due thread e tiene immagini pronte.
const MAX_PLAYERS: usize = 24;

/// Suoni in corso, e quanto ne è uscito.
static HEARD: Mutex<BTreeMap<u32, Arc<AtomicU64>>> = Mutex::new(BTreeMap::new());

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Il browser dice quanto di un suono è uscito.
pub(crate) fn hear(sound: u32, count: u64) {
    if let Some(heard) = lock(&HEARD).get(&sound) {
        heard.store(count, Ordering::Release);
    }
}

/// Va chiamata prima di avviare Servo.
pub(crate) fn prepare(output: Output) {
    ServoMedia::init_with_backend(move || {
        Box::new(Media {
            output: output.clone(),
            players: Mutex::default(),
        })
    });
    ServoMedia::get();
}

struct Media {
    output: Output,
    players: Mutex<Vec<(ClientContextId, Weak<Mutex<Film>>)>>,
}

impl Media {
    fn each(&self, context: &ClientContextId, act: impl Fn(&Film)) {
        // Il lettore si blocca dopo aver lasciato l'elenco: la pagina può tenerlo mentre ne crea un altro.
        let players: Vec<_> = lock(&self.players)
            .iter()
            .filter(|(owner, _)| owner == context)
            .filter_map(|(_, player)| player.upgrade())
            .collect();
        for player in players {
            act(&lock(&player));
        }
    }
}

impl Backend for Media {
    fn create_player(
        &self,
        id: &ClientContextId,
        _: StreamType,
        sender: GenericCallback<PlayerEvent>,
        renderer: Option<Arc<Mutex<dyn VideoFrameRenderer>>>,
        _: Option<Arc<Mutex<dyn AudioRenderer>>>,
        _: Box<dyn PlayerGLContext>,
    ) -> Arc<Mutex<dyn Player>> {
        let mut players = lock(&self.players);
        players.retain(|(_, player)| player.strong_count() > 0);
        let is_allowed = players.len() < MAX_PLAYERS;
        let film = Film::new(sender, renderer, self.output.clone(), is_allowed);
        let film = Arc::new(Mutex::new(film));
        players.push((*id, Arc::downgrade(&film)));
        film
    }

    fn can_play_type(&self, kind: &str) -> SupportsMediaType {
        match support(kind) {
            Support::No => SupportsMediaType::No,
            Support::Maybe => SupportsMediaType::Maybe,
            Support::Yes => SupportsMediaType::Probably,
        }
    }

    fn mute(&self, id: &ClientContextId, is_muted: bool) {
        self.each(id, |film| film.player.set_silenced(is_muted));
    }

    fn suspend(&self, id: &ClientContextId) {
        self.each(id, Film::suspend);
    }

    fn resume(&self, id: &ClientContextId) {
        self.each(id, Film::resume);
    }

    // Ciò che manca ancora resta com'era: registrazione, chiamate e suoni creati dalla pagina.
    fn create_audiostream(&self) -> MediaStreamId {
        DummyBackend.create_audiostream()
    }

    fn create_videostream(&self) -> MediaStreamId {
        DummyBackend.create_videostream()
    }

    fn create_stream_output(&self) -> Box<dyn MediaOutput> {
        DummyBackend.create_stream_output()
    }

    fn create_stream_and_socket(
        &self,
        kind: MediaStreamType,
    ) -> (Box<dyn MediaSocket>, MediaStreamId) {
        DummyBackend.create_stream_and_socket(kind)
    }

    fn create_audioinput_stream(&self, wanted: MediaTrackConstraintSet) -> Option<MediaStreamId> {
        DummyBackend.create_audioinput_stream(wanted)
    }

    fn create_videoinput_stream(&self, wanted: MediaTrackConstraintSet) -> Option<MediaStreamId> {
        DummyBackend.create_videoinput_stream(wanted)
    }

    fn create_audio_context(
        &self,
        id: &ClientContextId,
        options: AudioContextOptions,
    ) -> Result<Arc<Mutex<AudioContext>>, AudioSinkError> {
        DummyBackend.create_audio_context(id, options)
    }

    fn create_webrtc(&self, signaller: Box<dyn WebRtcSignaller>) -> WebRtcController {
        DummyBackend.create_webrtc(signaller)
    }

    fn get_device_monitor(&self) -> Box<dyn MediaDeviceMonitor> {
        DummyBackend.get_device_monitor()
    }
}

/// Un elemento `video` o `audio`.
struct Film {
    number: usize,
    player: nova_media::Player,
    /// Che cosa vuole la pagina, anche mentre è messa da parte.
    is_wanted: AtomicBool,
    is_suspended: AtomicBool,
}

impl Film {
    fn new(
        sender: GenericCallback<PlayerEvent>,
        renderer: Option<Arc<Mutex<dyn VideoFrameRenderer>>>,
        output: Output,
        is_allowed: bool,
    ) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let feed = Feed::new(Box::new(Link(sender.clone())));
        if is_allowed {
            // Da qui Servo passa i pezzi.
            tell(&sender, PlayerEvent::NeedData);
        } else {
            tell(&sender, PlayerEvent::Error("troppi lettori".into()));
            feed.close();
        }
        let show = Arc::new(Show { sender, renderer });
        let player = nova_media::Player::new(feed, show, Arc::new(Voice::new(output)));
        Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            player,
            is_wanted: AtomicBool::new(false),
            is_suspended: AtomicBool::new(false),
        }
    }

    fn want(&self, is_wanted: bool) {
        self.is_wanted.store(is_wanted, Ordering::Relaxed);
        if is_wanted && !self.is_suspended.load(Ordering::Relaxed) {
            self.player.play();
        } else {
            self.player.pause();
        }
    }

    fn suspend(&self) {
        self.is_suspended.store(true, Ordering::Relaxed);
        self.player.pause();
    }

    fn resume(&self) {
        self.is_suspended.store(false, Ordering::Relaxed);
        self.want(self.is_wanted.load(Ordering::Relaxed));
    }
}

impl MallocSizeOf for Film {
    fn size_of(&self, _: &mut MallocSizeOfOps) -> usize {
        0
    }
}

impl MediaInstance for Film {
    fn get_id(&self) -> usize {
        self.number
    }

    fn mute(&self, is_muted: bool) -> Result<(), MediaInstanceError> {
        self.player.set_silenced(is_muted);
        Ok(())
    }

    fn suspend(&self) -> Result<(), MediaInstanceError> {
        self.suspend();
        Ok(())
    }

    fn resume(&self) -> Result<(), MediaInstanceError> {
        self.resume();
        Ok(())
    }
}

impl Player for Film {
    fn play(&self) -> Result<(), PlayerError> {
        self.want(true);
        Ok(())
    }

    fn pause(&self) -> Result<(), PlayerError> {
        self.want(false);
        Ok(())
    }

    fn paused(&self) -> bool {
        !self.player.is_playing()
    }

    fn can_resume(&self) -> bool {
        true
    }

    fn stop(&self) -> Result<(), PlayerError> {
        self.player.close();
        Ok(())
    }

    fn seek(&self, time: f64) -> Result<(), PlayerError> {
        self.player.seek(time);
        Ok(())
    }

    fn seekable(&self) -> Vec<Range<f64>> {
        self.player.seekable().into_iter().collect()
    }

    fn set_mute(&self, is_muted: bool) -> Result<(), PlayerError> {
        self.player.set_muted(is_muted);
        Ok(())
    }

    fn muted(&self) -> bool {
        self.player.is_muted()
    }

    fn set_volume(&self, volume: f64) -> Result<(), PlayerError> {
        self.player.set_volume(volume);
        Ok(())
    }

    fn volume(&self) -> f64 {
        self.player.volume()
    }

    fn set_input_size(&self, size: u64) -> Result<(), PlayerError> {
        self.player.feed().set_size(size);
        Ok(())
    }

    fn set_seekable(&self, is_seekable: bool) -> Result<(), PlayerError> {
        self.player.feed().set_can_restart(is_seekable);
        Ok(())
    }

    fn set_download_buffering_enabled(&self, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }

    fn set_playback_rate(&self, rate: f64) -> Result<(), PlayerError> {
        self.player.set_rate(rate);
        Ok(())
    }

    fn playback_rate(&self) -> f64 {
        self.player.rate()
    }

    fn push_data(&self, data: Vec<u8>) -> Result<(), PlayerError> {
        self.player
            .feed()
            .push(&data)
            .map_err(|Full| PlayerError::EnoughData)
    }

    fn end_of_stream(&self) -> Result<(), PlayerError> {
        self.player.feed().end();
        Ok(())
    }

    fn buffered(&self) -> Vec<Range<f64>> {
        self.player.buffered()
    }

    fn set_stream(&self, _: &MediaStreamId, _: bool) -> Result<(), PlayerError> {
        Err(PlayerError::SetStreamFailed)
    }

    fn render_use_gl(&self) -> bool {
        false
    }

    // Ogni file ha una sola traccia per tipo.
    fn set_audio_track(&self, _: i32, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }

    fn set_video_track(&self, _: i32, _: bool) -> Result<(), PlayerError> {
        Ok(())
    }
}

fn tell(sender: &GenericCallback<PlayerEvent>, event: PlayerEvent) {
    // La pagina può essere già chiusa.
    let _ = sender.send(event);
}

/// Chiede alla pagina di riprendere il file da un altro punto.
struct Link(GenericCallback<PlayerEvent>);

impl Fetch for Link {
    fn restart(&self, from: u64) -> bool {
        let Some((lock_channel, answer)) = generic_channel::channel() else {
            return false;
        };
        tell(
            &self.0,
            PlayerEvent::SeekData(from, SeekLock { lock_channel }),
        );
        // Se la pagina non c'è più, il messaggio si perde e con lui la risposta.
        let Ok((is_done, done)) = answer.recv() else {
            return false;
        };
        // La pagina attende questo. Dopo, non arriva più nulla di quello di prima.
        let _ = done.send(());
        if is_done {
            tell(&self.0, PlayerEvent::NeedData);
        }
        is_done
    }
}

/// Dove si vedono le immagini.
struct Show {
    sender: GenericCallback<PlayerEvent>,
    renderer: Option<Arc<Mutex<dyn VideoFrameRenderer>>>,
}

struct Pixels(Arc<Vec<u8>>);

impl MallocSizeOf for Pixels {
    fn size_of(&self, _: &mut MallocSizeOfOps) -> usize {
        self.0.len()
    }
}

impl Buffer for Pixels {
    fn to_vec(&self) -> Option<VideoFrameData> {
        Some(VideoFrameData::Raw(self.0.clone()))
    }
}

impl Screen for Show {
    fn show(&self, picture: Picture) {
        let Some(renderer) = &self.renderer else {
            return;
        };
        pace::picture();
        let pixels = Arc::new(Pixels(Arc::new(picture.pixels)));
        // I lati hanno un limite.
        let (width, height) = (picture.width as i32, picture.height as i32);
        if let Some(frame) = VideoFrame::new(width, height, pixels) {
            lock(renderer).render(frame);
            tell(&self.sender, PlayerEvent::VideoFrameUpdated);
        }
    }

    fn tell(&self, news: News) {
        let event = match news {
            News::Known(info) => {
                let (width, height) = info.size.unwrap_or_default();
                PlayerEvent::MetadataUpdated(Metadata {
                    duration: info.duration,
                    width,
                    height,
                    format: String::new(),
                    is_seekable: info.is_seekable,
                    video_tracks: info.size.iter().map(|_| "VP9".into()).collect(),
                    audio_tracks: info.has_sound.then(|| "audio".into()).into_iter().collect(),
                    is_live: false,
                    title: info.title,
                })
            }
            News::Duration(duration) => PlayerEvent::DurationChanged(duration),
            News::Position(time) => PlayerEvent::PositionChanged(time),
            News::Seeked(time) => PlayerEvent::SeekDone(time),
            News::Playing => PlayerEvent::StateChanged(PlaybackState::Playing),
            News::Paused => PlayerEvent::StateChanged(PlaybackState::Paused),
            News::Waiting => PlayerEvent::StateChanged(PlaybackState::Buffering),
            News::Ended => PlayerEvent::EndOfStream,
            News::Failed(reason) => PlayerEvent::Error(reason),
        };
        tell(&self.sender, event);
    }
}

/// Il suono di un lettore, verso il browser.
struct Voice {
    output: Output,
    state: Mutex<Saying>,
}

#[derive(Default)]
struct Saying {
    /// Il suono in corso. Uno nuovo comincia dopo ogni pausa: ciò che il browser dice del vecchio non si confonde.
    sound: Option<(u32, Arc<AtomicU64>)>,
    /// Istanti usciti dei suoni precedenti.
    before: u64,
}

impl Voice {
    fn new(output: Output) -> Self {
        Self {
            output,
            state: Mutex::default(),
        }
    }
}

impl Speaker for Voice {
    fn play(&self, frames: &[Frame]) {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let mut state = lock(&self.state);
        let (number, _) = state.sound.get_or_insert_with(|| {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let heard = Arc::<AtomicU64>::default();
            lock(&HEARD).insert(number, heard.clone());
            (number, heard)
        });
        for part in frames.chunks(MAX_PART / SOUND_FRAME) {
            let bytes = part
                .iter()
                .flatten()
                .flat_map(|sample| ((sample * 32768.0) as i16).to_le_bytes());
            self.output.send(&Event::Sound(*number, bytes.collect()));
        }
    }

    fn hush(&self) {
        let mut state = lock(&self.state);
        if let Some((number, heard)) = state.sound.take() {
            lock(&HEARD).remove(&number);
            state.before += heard.load(Ordering::Acquire);
            self.output.send(&Event::Hush(number));
        }
    }

    fn heard(&self) -> u64 {
        let state = lock(&self.state);
        let current = state.sound.as_ref();
        state.before + current.map_or(0, |(_, heard)| heard.load(Ordering::Acquire))
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.hush();
    }
}
