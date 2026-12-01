//! PC-owned browser guest room (#189): opens this PC's physical display directly to `/guest/`
//! browsers without a local browser-tab receiver or owner UDP media socket.
//!
//! Encoded video frames and stereo Opus packets are fanned out directly through [`Followers`] to
//! joined guest transports. The PC's monitor mode, layout, speakers, and running apps stay
//! untouched, and starting a normal Moonlight or WebRTC stream ends the room automatically.

use super::{Owner, OwnerGuard};
use crate::{
    input,
    media::{AudioPacket, Followers, FrameData, Submit, VideoFrame},
    sdp::{AudioMode, OfferSpec, VideoCodec, VideoMode},
    server,
    session::{micros, monotonic},
};
use anyhow::{Result, ensure};
use butterpollo_media_policy::{
    audio::OpusLayout,
    performance::{Claims, Timing},
    rtsp::{Negotiated, webrtc_audio_kbps},
};
use butterpollo_session::webrtc::{
    capabilities::{Codec, HostCapabilities, ModeSpec},
    protocol::{AudioSettings, ErrorCode, VideoSettings},
};
use butterpollo_stream::{
    nvhttp::{self, WebRtcLaunch, WebRtcLaunchError},
    state::{Session, Shared},
    stream::cap_stream_resolution,
    webrtc_bridge::{
        GuestRoomError, GuestRoomInfo, GuestRoomRequest, WebRtcAudioSink, WebRtcMediaLink,
        WebRtcVideoSink,
    },
};
use butterpollo_win_graphics::encoder::{Encoded, Unit};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

/// How often the guest room watcher checks whether its session stopped from outside (e.g.
/// Sessions page stop, host quit, or a normal stream superseding it).
const WATCH: Duration = Duration::from_millis(100);
/// Maximum wait for startup codec probing when opening a guest room.
const CODEC_PROBE_WAIT: Duration = Duration::from_secs(5);
/// Permission bit required to start streams (matches WebRTC `session::LAUNCH`).
const LAUNCH: u32 = 1 << 26;

/// Audio sink that copies stereo Opus packets directly to joined guest [`Followers`] with no
/// owner UDP transport.
struct FanoutAudioSink {
    layout: OpusLayout,
    followers: Arc<Followers>,
}

impl WebRtcAudioSink for FanoutAudioSink {
    fn layout(&self) -> &OpusLayout {
        &self.layout
    }

    fn submit(&self, packet: AudioPacket) -> Submit {
        let Some(feeds) = self.followers.snapshot() else {
            return Submit::Queued;
        };
        let AudioPacket {
            data,
            capture,
            position,
        } = packet;
        for (_, feed) in feeds.iter() {
            feed.submit_audio(AudioPacket {
                data: data.clone(),
                capture,
                position,
            });
        }
        Submit::Queued
    }
}

/// Video sink that fans encoded access units out to joined guest [`Followers`] with no owner UDP
/// transport. When no guests are attached, sharing/OBU conversion is skipped while session stats
/// continue updating cleanly.
struct FanoutVideoSink {
    codec: VideoCodec,
    followers: Arc<Followers>,
    last: Cell<Option<Instant>>,
}

impl WebRtcVideoSink for FanoutVideoSink {
    fn peer(&self) -> Option<SocketAddr> {
        None
    }

    fn simulated_losses(&self) -> Option<u64> {
        None
    }

    fn submit(
        &self,
        session: &Session,
        frames: Vec<Encoded>,
        call_latency: Duration,
        processing_started: Instant,
        claims: &mut Claims,
    ) -> Result<()> {
        if frames.is_empty() {
            return Ok(());
        }
        let feeds = self.followers.snapshot();
        if let Some(feeds) = &feeds {
            let kbps = session.bitrate.load(Ordering::Acquire);
            for (_, feed) in feeds.iter() {
                feed.set_bitrate_kbps(kbps);
            }
        }
        let polled = Instant::now();
        for mut frame in frames {
            ensure!(
                matches!(frame.unit, Unit::Whole),
                "WebRTC takes whole access units, not slices"
            );
            let latency = frame.latency.unwrap_or(call_latency);
            let claimed = polled.checked_sub(latency).unwrap_or(polled);
            let claim = claims.take(frame.presentation);
            let capture = monotonic(&self.last, frame.presentation.unwrap_or(claimed));
            let bytes = frame.bytes.len() as u64;
            if let Some(feeds) = &feeds {
                match FrameData::Owned(std::mem::take(&mut frame.bytes)).share(self.codec) {
                    Ok(shared) => {
                        for (_, feed) in feeds.iter() {
                            feed.submit_video(VideoFrame {
                                data: FrameData::Shared(shared.clone()),
                                capture,
                                keyframe: frame.idr,
                            });
                        }
                    }
                    Err(e) => {
                        tracing::error!("webrtc guest room: {e:#}");
                        for (_, feed) in feeds.iter() {
                            feed.missed_frame();
                        }
                    }
                }
            }
            let sent_at = Instant::now();
            let stats = &session.stats;
            stats.latency_us.store(micros(latency), Ordering::Relaxed);
            stats.frames.fetch_add(1, Ordering::Relaxed);
            stats.bytes.fetch_add(bytes, Ordering::Relaxed);
            let age = claim.as_ref().map_or(0, |claim| {
                micros(claim.claimed.saturating_duration_since(claim.presented))
            });
            stats.performance.lock().unwrap().record_timing(
                sent_at,
                Timing {
                    period: session.stream_mode().period(),
                    encode: micros(latency),
                    host: micros(polled.saturating_duration_since(processing_started)),
                    age,
                    sent: micros(sent_at.saturating_duration_since(claimed)),
                },
                bytes,
            );
        }
        Ok(())
    }
}

/// [`WebRtcMediaLink`] for a PC-owned guest room: zero owner UDP socket, fan-out only.
pub struct FanoutLink {
    codec: VideoCodec,
    followers: Arc<Followers>,
    audio_layout: OpusLayout,
}

impl FanoutLink {
    pub fn new(codec: VideoCodec, followers: Arc<Followers>, audio_layout: OpusLayout) -> Self {
        Self {
            codec,
            followers,
            audio_layout,
        }
    }
}

impl WebRtcMediaLink for FanoutLink {
    fn audio_sender(&self) -> Option<Box<dyn WebRtcAudioSink>> {
        Some(Box::new(FanoutAudioSink {
            layout: self.audio_layout.clone(),
            followers: self.followers.clone(),
        }))
    }

    fn into_video_sink(self: Box<Self>) -> Box<dyn WebRtcVideoSink> {
        Box::new(FanoutVideoSink {
            codec: self.codec,
            followers: self.followers,
            last: Cell::new(None),
        })
    }
}

/// Live PC-owned guest room held on [`crate::WebRtcRuntime`]. Dropping it drops [`OwnerGuard`]
/// (disconnecting guests) and aborts the session watcher.
pub(crate) struct GuestRoom {
    launch_id: String,
    session: Arc<Session>,
    _owner: OwnerGuard,
    info: GuestRoomInfo,
    watcher: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for GuestRoom {
    fn drop(&mut self) {
        if let Some(watcher) = self.watcher.take() {
            watcher.abort();
        }
    }
}

/// Shared registry holding at most one live PC-owned guest room.
#[derive(Default)]
pub(crate) struct RoomSlot {
    live: Mutex<Option<GuestRoom>>,
}

impl RoomSlot {
    /// Current guest room info if a room is open and its session is still running.
    pub(crate) fn info(&self) -> Option<GuestRoomInfo> {
        let mut slot = self.live.lock().unwrap();
        if slot.as_ref().is_some_and(|room| room.session.stopping()) {
            let ended = slot.take();
            drop(slot);
            drop(ended);
            return None;
        }
        slot.as_ref().map(|room| room.info.clone())
    }

    /// Stops the open guest room, disconnecting guests and ending capture without touching any
    /// running app. Returns `true` if a room was open.
    pub(crate) fn stop(&self) -> bool {
        let room = self.live.lock().unwrap().take();
        let Some(room) = room else {
            return false;
        };
        tracing::info!(
            codec = %room.info.codec,
            width = room.info.width,
            height = room.info.height,
            fps = room.info.fps,
            "closing PC-owned browser guest room"
        );
        room.session.stop();
        drop(room);
        true
    }

    fn clear_if_matches(&self, launch_id: &str) {
        let ended = {
            let mut slot = self.live.lock().unwrap();
            if slot
                .as_ref()
                .is_some_and(|room| room.launch_id == launch_id)
            {
                slot.take()
            } else {
                None
            }
        };
        drop(ended);
    }
}

/// Capabilities JSON for the guest room picker (`GET /api/guests`).
pub(crate) fn capabilities_json(h: &Shared) -> Value {
    let enabled = h.config.read().unwrap().webrtc_server();
    if !enabled {
        return json!({ "enabled": false, "capabilities": Value::Null });
    }
    h.request_codec_probe();
    let probe = server::host_probe(h);
    let offer = server::frame_rate_offer(&h.config.read().unwrap());
    let caps = HostCapabilities::new(probe, offer).capabilities();
    json!({
        "enabled": true,
        "capabilities": caps,
    })
}

/// Open this PC directly to browser guests with no local browser-tab receiver. Blocking: calls
/// `launch_webrtc` and waits for display/codec readiness.
pub(crate) fn start(
    rt: &crate::WebRtcRuntime,
    h: &Shared,
    username: &str,
    request: GuestRoomRequest,
) -> std::result::Result<GuestRoomInfo, GuestRoomError> {
    if !h.config.read().unwrap().webrtc_server() {
        return Err(GuestRoomError::Conflict(
            "Turn on the WebRTC server in Settings to open this PC to guests.".into(),
        ));
    }
    let Some(media) = rt.media.lock().unwrap().clone() else {
        return Err(GuestRoomError::Unavailable(
            "WebRTC streaming is unavailable.".into(),
        ));
    };
    if rt.room.info().is_some() {
        return Err(GuestRoomError::Conflict(
            "This PC is already open to guests.".into(),
        ));
    }
    let client = rt.clients.console_device(h, username).map_err(|code| {
        if code == ErrorCode::NotAuthenticated {
            GuestRoomError::Conflict(
                "Your console device is disabled on Devices; enable it to open this PC to guests."
                    .into(),
            )
        } else {
            GuestRoomError::Failed("Could not resolve the console device.".into())
        }
    })?;
    if !client.allows(LAUNCH) {
        return Err(GuestRoomError::Conflict(
            "Your console device is not allowed to start streams on Devices.".into(),
        ));
    }
    h.request_codec_probe();
    h.wait_for_startup_codecs_blocking(CODEC_PROBE_WAIT);

    let default_bitrate = ModeSpec::find(request.width, request.height)
        .map_or(20_000, |mode| mode.default_bitrate_kbps);
    let video = VideoSettings {
        codec: request.codec.trim().to_ascii_lowercase(),
        width: i64::from(request.width),
        height: i64::from(request.height),
        fps: i64::from(request.fps),
        bitrate_kbps: i64::from(request.bitrate_kbps.unwrap_or(default_bitrate)),
        hdr: false,
    };
    let audio = AudioSettings {
        channels: 2,
        sample_rate: None,
    };
    let offer = server::frame_rate_offer(&h.config.read().unwrap());
    let capabilities = HostCapabilities::new(server::host_probe(h), offer);
    let settings = capabilities
        .validate(&video, &audio)
        .map_err(|invalid| GuestRoomError::BadRequest(invalid.message))?;

    let codecs = h.codecs.load(Ordering::Acquire);
    let codec_check = butterpollo_media_policy::codec_support::Codec {
        id: match settings.codec {
            Codec::H264 => 0,
            Codec::Hevc => 1,
            Codec::Av1 => 2,
        },
        hdr: false,
        yuv444: false,
    };
    if codecs & codec_check.bit() == 0 {
        let detail = butterpollo_media_policy::codec_support::refusal_for(
            &h.codec_missing.lock().unwrap(),
            codec_check.id,
            false,
            false,
        );
        return Err(GuestRoomError::BadRequest(detail));
    }

    let output = request
        .output
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let launch = nvhttp::launch_webrtc(
        h,
        WebRtcLaunch {
            client,
            peer: IpAddr::V4(Ipv4Addr::LOCALHOST),
            this_pc: true,
            app_id: 0,
            width: settings.width,
            height: settings.height,
            fps: settings.fps,
            hdr: false,
            guest_room: true,
            output: output.clone(),
        },
    )
    .map_err(|error| match error {
        WebRtcLaunchError::SessionActive(msg) => GuestRoomError::Conflict(msg),
        WebRtcLaunchError::HostBusy => {
            GuestRoomError::Conflict("This PC is busy starting or stopping another stream.".into())
        }
        WebRtcLaunchError::InvalidApplication => {
            GuestRoomError::Failed("No launch target available.".into())
        }
        WebRtcLaunchError::Failed(msg) => GuestRoomError::Failed(msg),
    })?;

    let cancel = |h: &Shared, launch: &butterpollo_stream::state::Launch| {
        h.webrtc_links.discard(&launch.id);
        let canceled = h.sessions.lock().unwrap().request_stop(Some(&launch.id));
        drop(canceled);
    };

    let video_codec = match settings.codec {
        Codec::H264 => VideoCodec::H264,
        Codec::Hevc => VideoCodec::Hevc,
        Codec::Av1 => VideoCodec::Av1,
    };
    let spec = OfferSpec {
        video: VideoMode {
            codec: video_codec,
            width: settings.width,
            height: settings.height,
            fps: settings.fps,
            hdr: false,
            bitrate_kbps: settings.bitrate_kbps,
        },
        audio: AudioMode::request(2).map_err(|error| {
            cancel(h, &launch);
            GuestRoomError::Failed(format!("{error:#}"))
        })?,
        rtx: h.config.read().unwrap().webrtc_rtx(),
    };
    let mut audio_layout = OpusLayout::select(2, false, None).map_err(|error| {
        cancel(h, &launch);
        GuestRoomError::Failed(format!("{error:#}"))
    })?;
    audio_layout.bitrate = webrtc_audio_kbps(2) as i32 * 1000;

    let input = input::spawn(h.clone()).map_err(|error| {
        cancel(h, &launch);
        GuestRoomError::Failed(format!("starting guest input failed: {error:#}"))
    })?;
    let followers = Arc::new(Followers::default());
    h.webrtc_links.put(
        launch.id.clone(),
        Box::new(FanoutLink::new(
            video_codec,
            followers.clone(),
            audio_layout,
        )),
    );

    let mut negotiated = Negotiated::webrtc(
        settings.width,
        settings.height,
        settings.fps,
        settings.codec.into(),
        false,
        settings.bitrate_kbps,
        2,
    );
    cap_stream_resolution(&mut negotiated, &h.config.read().unwrap(), &launch.warnings);

    let session = match h.sessions.lock().unwrap().start(launch.clone(), negotiated) {
        Ok(session) => session,
        Err(error) => {
            cancel(h, &launch);
            return Err(GuestRoomError::Failed(format!(
                "starting the guest room stream failed: {error:#}"
            )));
        }
    };
    input.bind(session.clone());
    media.start(h.clone(), session.clone());

    let owner = OwnerGuard::new(
        h,
        Owner {
            spec,
            audio_layout: None,
            followers,
            input,
            session: Arc::downgrade(&session),
            bind: media.bind(),
        },
    );

    let info = GuestRoomInfo {
        codec: settings.codec.name().to_owned(),
        width: settings.width,
        height: settings.height,
        fps: settings.fps,
        bitrate_kbps: settings.bitrate_kbps,
        output,
    };

    let launch_id = launch.id.clone();
    let watcher = tokio::runtime::Handle::try_current().ok().map(|handle| {
        let room_slot = rt.room.clone();
        let watched = session.clone();
        let watched_id = launch_id.clone();
        handle.spawn(async move {
            let mut tick = tokio::time::interval(WATCH);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                if watched.stopping() {
                    room_slot.clear_if_matches(&watched_id);
                    break;
                }
            }
        })
    });

    tracing::info!(
        codec = %info.codec,
        width = info.width,
        height = info.height,
        fps = info.fps,
        bitrate_kbps = info.bitrate_kbps,
        output = ?info.output,
        "opened PC-owned browser guest room"
    );

    let replaced = rt.room.live.lock().unwrap().replace(GuestRoom {
        launch_id,
        session,
        _owner: owner,
        info: info.clone(),
        watcher,
    });
    drop(replaced);
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use butterpollo_media_policy::rtsp::Negotiated;
    use butterpollo_session::{
        session::{GUEST_ROOM_OPTION, Launch, Role, Session, Sessions, Transport},
        state::Client,
    };
    use std::net::Ipv4Addr;

    fn test_launch(uuid: &str, transport: Transport, guest_room: bool) -> Launch<(), ()> {
        let mut options = std::collections::BTreeMap::new();
        if guest_room {
            options.insert(GUEST_ROOM_OPTION.into(), "1".into());
        }
        Launch {
            warnings: Default::default(),
            id: format!("launch-{uuid}"),
            client: Client {
                name: uuid.into(),
                uuid: uuid.into(),
                cert: String::new(),
                perm: u32::MAX,
                enabled: true,
                extra: Default::default(),
            },
            peer: IpAddr::V4(Ipv4Addr::LOCALHOST),
            app_id: 0,
            background: Some(false),
            key: [0; 16],
            key_id: 0,
            ping: String::new(),
            connect_data: 0,
            role: Role::Stream,
            created: Instant::now(),
            rtsp_encrypted: false,
            rtsp_counter: Default::default(),
            rtsp_received: Default::default(),
            preparation: Default::default(),
            vrr_requested: false,
            host_audio: guest_room,
            requested_rate: 60_000,
            options,
            audio_preparation: Default::default(),
            preparing: Default::default(),
            transport,
            roaming_offered: Default::default(),
            claimed_until: None,
            nucleus: None,
            held: None,
        }
    }

    #[test]
    fn guest_room_does_not_block_normal_streams_and_is_superseded() {
        let mut sessions: Sessions<(), ()> = Sessions::default();
        let room = test_launch("console-admin", Transport::WebRtc, true);
        assert!(room.is_guest_room());
        sessions.queue(room.clone()).unwrap();
        let started: Arc<Session<(), ()>> = sessions.start(room, Negotiated::default()).unwrap();

        assert!(sessions.has_stream_session());
        assert!(!sessions.held_by_other(Role::Stream, Transport::WebRtc, "tv-client"));
        assert!(!sessions.plain_webrtc_held_by_other("moonlight-client"));
        assert!(sessions.plain_streams().is_empty());

        let canceled = sessions.supersede_guest_rooms();
        drop(canceled);
        assert!(started.stopping());
        assert!(!sessions.has_stream_session());
    }

    #[test]
    fn fanout_link_accepts_media_with_no_followers_and_no_owner_socket() {
        let followers = Arc::new(Followers::default());
        let mut layout = OpusLayout::select(2, false, None).unwrap();
        layout.bitrate = 128_000;
        let link = Box::new(FanoutLink::new(VideoCodec::H264, followers, layout));
        let audio = link.audio_sender().expect("fanout provides audio sink");
        assert_eq!(audio.layout().channels, 2);
        assert_eq!(
            audio.submit(AudioPacket {
                data: vec![0xAA, 0xBB],
                capture: Instant::now(),
                position: 0,
            }),
            Submit::Queued
        );
        let video = link.into_video_sink();
        assert!(video.peer().is_none());
        assert!(video.simulated_losses().is_none());
    }
}
