//! Read-only access to the sessions shown in Windows' media controls.
//! All WinRT calls, including the async waits, stay on the player thread.

use super::{NowPlaying, select};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::core::Result;

#[derive(Default)]
pub(super) struct Sessions(Option<Manager>);

impl Sessions {
    pub(super) fn poll(&mut self, wanted: &str) -> Result<(Vec<String>, Option<NowPlaying>)> {
        // Reconnect on the next poll if the system media service restarts.
        let manager = match self.0.take() {
            Some(manager) => manager,
            None => Manager::RequestAsync()?.join()?,
        };
        let sessions = manager.GetSessions()?;
        let count = sessions.Size()?;
        self.0 = Some(manager);
        // A player can close between enumeration and the metadata request.
        let players: Vec<_> = (0..count)
            .filter_map(|i| sessions.GetAt(i).and_then(read).ok())
            .collect();
        Ok(select(&players, wanted))
    }
}

fn read(session: Session) -> Result<NowPlaying> {
    let app = session.SourceAppUserModelId()?.to_string_lossy();
    let meta = session.TryGetMediaPropertiesAsync()?.join()?;
    let info = session.GetPlaybackInfo()?;
    let playing = info.PlaybackStatus()? == Status::Playing;
    let mut song = NowPlaying {
        player: player_name(&app).to_owned(),
        title: meta.Title()?.to_string_lossy().trim().to_owned(),
        artist: meta.Artist()?.to_string_lossy().trim().to_owned(),
        album: meta.AlbumTitle()?.to_string_lossy().trim().to_owned(),
        playing,
        ..Default::default()
    };
    if let Ok(timeline) = session.GetTimelineProperties() {
        let start = timeline.StartTime()?.Duration;
        song.length_ms = millis(timeline.EndTime()?.Duration.saturating_sub(start));
        let position = millis(timeline.Position()?.Duration.saturating_sub(start));
        let rate = info.PlaybackRate().and_then(|value| value.Value()).unwrap_or(1.0);
        let updated = timeline.LastUpdatedTime()?.UniversalTime;
        song.position_ms = position_at(position, song.length_ms, updated, SystemTime::now(), playing, rate);
    }
    Ok(song)
}

fn player_name(app: &str) -> &str {
    // A packaged app reports e.g. SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify.
    let name = app.rsplit(['!', '\\', '/']).next().unwrap_or(app);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    if name.eq_ignore_ascii_case("spotify") || app.starts_with("SpotifyAB.SpotifyMusic_") {
        "spotify"
    } else {
        name
    }
}

fn millis(ticks: i64) -> u32 {
    (ticks / 10_000).clamp(0, u32::MAX as i64) as u32
}

// Windows reports a snapshot, often updated only on play, pause or seek.
// DateTime counts 100 ns intervals from 1601, unlike SystemTime's Unix epoch.
const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

fn position_at(position: u32, length: u32, updated: i64, now: SystemTime, playing: bool, rate: f64) -> u32 {
    let mut at = position;
    if playing && updated >= UNIX_EPOCH_TICKS && rate.is_finite() {
        let now_ms = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let update_ms = ((updated - UNIX_EPOCH_TICKS) / 10_000) as u128;
        let elapsed = now_ms.saturating_sub(update_ms);
        at = (position as f64 + elapsed as f64 * rate) as u32;
    }
    if length > 0 { at.min(length) } else { at }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn snapshots_advance_only_while_playing_and_stop_at_the_end() {
        let now = UNIX_EPOCH + Duration::from_secs(12);
        let timestamp = UNIX_EPOCH_TICKS + 100_000_000;
        assert_eq!(position_at(500, 5000, timestamp, now, true, 1.5), 3500);
        assert_eq!(position_at(500, 5000, timestamp, now, false, 1.0), 500);
        assert_eq!(position_at(4500, 5000, timestamp, now, true, 1.0), 5000);
        assert_eq!(position_at(500, 0, 0, now, true, 1.0), 500);
        assert_eq!(position_at(500, 0, timestamp + 30_000_000, now, true, 1.0), 500);
    }

    #[test]
    fn spotify_has_the_same_name_across_installations() {
        assert_eq!(player_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "spotify");
        assert_eq!(player_name("Spotify.exe"), "spotify");
        assert_eq!(player_name("firefox.exe"), "firefox");
    }
}
