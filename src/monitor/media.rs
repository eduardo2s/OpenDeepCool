//! Cross-platform Now Playing reader:
//! - Linux: MPRIS D-Bus via GIO (bundled with GTK4).
//! - Windows: Global System Media Transport Controls (GSMTC) via WinRT.

use crate::monitor::MediaState;

#[cfg(not(target_os = "windows"))]
pub fn poll_mpris() -> MediaState {
    use gtk4::gio::{self, BusType, Cancellable, DBusCallFlags};
    use gtk4::glib::{Variant, VariantDict};

    fn get_property(conn: &gio::DBusConnection, bus_name: &str, prop: &str) -> Option<Variant> {
        let params = Variant::tuple_from_iter([
            Variant::from("org.mpris.MediaPlayer2.Player"),
            Variant::from(prop),
        ]);
        let reply = conn
            .call_sync(
                Some(bus_name),
                "/org/mpris/MediaPlayer2",
                "org.freedesktop.DBus.Properties",
                "Get",
                Some(&params),
                None,
                DBusCallFlags::NONE,
                400,
                Cancellable::NONE,
            )
            .ok()?;
        let boxed = reply.try_child_value(0)?;
        boxed.try_child_value(0)
    }

    let Ok(conn) = gio::bus_get_sync(BusType::Session, Cancellable::NONE) else {
        return MediaState::default();
    };

    let Ok(reply) = conn.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "ListNames",
        None,
        None,
        DBusCallFlags::NONE,
        500,
        Cancellable::NONE,
    ) else {
        return MediaState::default();
    };

    let Some(names_var) = reply.try_child_value(0) else {
        return MediaState::default();
    };
    let Some(names) = names_var.get::<Vec<String>>() else {
        return MediaState::default();
    };

    let mut fallback: Option<MediaState> = None;

    for bus_name in names
        .into_iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
    {
        let status = get_property(&conn, &bus_name, "PlaybackStatus")
            .and_then(|v| v.get::<String>())
            .unwrap_or_default();
        let is_playing = status == "Playing";

        let mut title = String::new();
        let mut artist = String::new();

        if let Some(meta_var) = get_property(&conn, &bus_name, "Metadata") {
            let dict = VariantDict::new(Some(&meta_var));
            if let Some(t) = dict.lookup::<String>("xesam:title").ok().flatten() {
                title = t;
            }
            if let Some(artists) = dict.lookup::<Vec<String>>("xesam:artist").ok().flatten() {
                artist = artists.join(", ");
            }
        }

        let short_player = bus_name
            .trim_start_matches("org.mpris.MediaPlayer2.")
            .split('.')
            .next()
            .unwrap_or("Player")
            .to_string();

        let state = MediaState {
            player: short_player,
            title,
            artist,
            is_playing,
        };

        if state.is_playing {
            return state;
        }
        if fallback.is_none() && !state.title.is_empty() {
            fallback = Some(state);
        }
    }

    fallback.unwrap_or_default()
}

#[cfg(target_os = "windows")]
pub fn poll_mpris() -> MediaState {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };

    let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
        return MediaState::default();
    };
    let Ok(manager) = op.get() else {
        return MediaState::default();
    };
    let Ok(session) = manager.GetCurrentSession() else {
        return MediaState::default();
    };

    let is_playing = session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let (title, artist) = session
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.get())
        .map(|props| {
            let t = props.Title().map(|s| s.to_string()).unwrap_or_default();
            let a = props.Artist().map(|s| s.to_string()).unwrap_or_default();
            (t, a)
        })
        .unwrap_or_default();

    let player = session
        .SourceAppUserModelId()
        .map(|s| {
            let raw = s.to_string();
            raw.rsplit(['\\', '!'])
                .next()
                .unwrap_or(&raw)
                .trim_end_matches(".exe")
                .to_string()
        })
        .unwrap_or_else(|_| "Media".to_string());

    MediaState {
        player,
        title,
        artist,
        is_playing,
    }
}
