use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::Context;
use clap::Parser;
use livec_api::{
    app::{self, App},
    http::{internal_router, public_router},
    modules::{
        account::{Role, check_password},
        cover::Taking,
        figure,
        notification::{self, Alertmanager},
        playback::Transcoding,
        recording::{Exporting, Recorder},
        room,
    },
    reconciler::Reconciler,
    servers::{livekit::LiveKit, srs::Srs},
    store::Store,
};
use livekit_api::access_token::TokenVerifier;
use sqlx::postgres::PgPoolOptions;
use tokio::{net::TcpListener, time::sleep};
use tracing_subscriber::EnvFilter;

/// Shorter than `stop_grace_period` in the Compose file.
const STOP_WITHIN: Duration = Duration::from_secs(15);
/// A broadcast takes about 1.8 GB per hour and is only copied, so 24 h (43 GB) fit at 24 MB/s.
const CONVERT_WITHIN: Duration = Duration::from_secs(30 * 60);
/// How long a lower quality goes on without viewers.
const KEEP_TRANSCODE: Duration = Duration::from_secs(15);
/// With one more request to the media server, this stays below the time limit of a request.
const START_TRANSCODE_WITHIN: Duration = Duration::from_secs(7);
/// Pictures of live broadcasts. Together with the time that taking one needs, this is about every 30 s.
const REFRESH_PICTURE: Duration = Duration::from_secs(25);
/// The oldest picture of a live broadcast that anybody gets.
const MAX_PICTURE_AGE: Duration = Duration::from_secs(60);
const TAKE_PICTURE_WITHIN: Duration = Duration::from_secs(5);
/// How long pictures are taken after somebody asked for the room.
const KEEP_TAKING: Duration = Duration::from_secs(60);
/// Spares the disk from copying the good parts of a long broadcast again and again.
const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);
/// Space that clips and MP4 files leave for running recordings.
const RESERVE: u64 = 2 << 30;

#[derive(Parser)]
#[command(version, about = "livec API server")]
struct Config {
    #[arg(long, env = "LIVEC_LISTEN", default_value = "0.0.0.0:8080")]
    listen: SocketAddr,
    /// Address for media callbacks; must not be public
    #[arg(long, env = "LIVEC_INTERNAL_LISTEN", default_value = "0.0.0.0:8081")]
    internal_listen: SocketAddr,
    #[arg(long, env = "LIVEC_SRS_URL")]
    srs_url: String,
    /// Where composites and transcodes publish, such as `rtmp://srs`
    #[arg(long, env = "LIVEC_SRS_RTMP_URL")]
    srs_rtmp_url: String,
    #[arg(long, env = "LIVEC_LIVEKIT_URL")]
    livekit_url: String,
    /// LiveKit address for browsers
    #[arg(long, env = "LIVEC_LIVEKIT_PUBLIC_URL")]
    livekit_public_url: String,
    #[arg(long, env = "LIVEC_LIVEKIT_KEY")]
    livekit_key: String,
    #[arg(long, env = "LIVEC_LIVEKIT_SECRET", hide_env_values = true, value_parser = secret)]
    livekit_secret: String,
    /// Compose profiles of this installation; co-hosting needs `cohost`
    #[arg(long, env = "LIVEC_PROFILES", default_value = "")]
    profiles: String,
    #[arg(long, env = "LIVEC_DATABASE_URL", hide_env_values = true)]
    database_url: String,
    /// The first admin, created when there are no users yet
    #[arg(long, env = "LIVEC_ADMIN_USERNAME", default_value = "admin")]
    admin_username: String,
    #[arg(long, env = "LIVEC_ADMIN_PASSWORD", hide_env_values = true)]
    admin_password: Option<String>,
    #[arg(long, env = "LIVEC_HOOK_SECRET", hide_env_values = true, value_parser = secret)]
    hook_secret: String,
    #[arg(long, env = "LIVEC_PLAYBACK_SECRET", hide_env_values = true, value_parser = secret)]
    playback_secret: String,
    /// Directory shared with SRS and the file server
    #[arg(long, env = "LIVEC_RECORDINGS_DIR")]
    recordings_dir: PathBuf,
    /// Directory shared with Alertmanager, for its configuration
    #[arg(long, env = "LIVEC_ALERTING_DIR")]
    alerting_dir: PathBuf,
    #[arg(long, env = "LIVEC_ALERTMANAGER_URL", default_value = "http://alertmanager:9093")]
    alertmanager_url: String,
    /// Internal address of this service for Alertmanager
    #[arg(long, env = "LIVEC_INTERNAL_URL", default_value = "http://api:8081")]
    internal_url: String,
    /// Days until recordings and chat messages are deleted
    #[arg(long, env = "LIVEC_RECORDING_DAYS", default_value_t = 30, value_parser = clap::value_parser!(u16).range(1..))]
    recording_days: u16,
    /// Broadcasts that have lower qualities at the same time; 0 turns them off
    #[arg(long, env = "LIVEC_TRANSCODES", default_value_t = 2)]
    transcodes: usize,
}

fn secret(value: &str) -> Result<String, String> {
    if value.len() < 32 { Err("must have at least 32 characters".into()) } else { Ok(value.into()) }
}

async fn stop_signal() {
    let interrupt = tokio::signal::ctrl_c();
    match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(mut terminate) => {
            tokio::select! { _ = interrupt => {}, _ = terminate.recv() => {} }
        }
        Err(_) => {
            let _ = interrupt.await;
        }
    }
}

/// Does nothing once there is a user. There is no default password, because the site may be public.
async fn create_first_admin(store: &Store, username: &str, password: Option<&str>) -> anyhow::Result<()> {
    if store.has_users().await? {
        return Ok(());
    }
    let password = password.filter(|p| !p.is_empty()).context("there are no users: set LIVEC_ADMIN_PASSWORD")?;
    check_password(password).context("LIVEC_ADMIN_PASSWORD")?;
    store.create_user(username, password, Role::Admin, None).await.context("create the first admin")?;
    tracing::info!(username, "first admin created");
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::parse();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().json().flatten_event(true).with_span_list(false).with_env_filter(filter).init();

    let pool = PgPoolOptions::new().connect(&config.database_url).await.context("connect to the database")?;
    sqlx::migrate!().run(&pool).await.context("migrate the database")?;
    let store = Store::open(pool).await.context("read the rooms")?;
    create_first_admin(&store, &config.admin_username, config.admin_password.as_deref()).await?;

    let stage = LiveKit::new(config.livekit_url, config.livekit_key.clone(), config.livekit_secret.clone());
    let settings = app::Config {
        playback_secret: config.playback_secret,
        alertmanager: Alertmanager {
            directory: config.alerting_dir,
            url: config.alertmanager_url,
            callback: format!("{}/hooks/alerts?secret={}", config.internal_url, config.hook_secret),
            writing: tokio::sync::Mutex::default(),
        },
        telegram_url: "https://api.telegram.org".into(),
        hook_secret: config.hook_secret,
        has_cohost: config.profiles.split(',').any(|profile| profile.trim() == "cohost"),
        stage_url: config.livekit_public_url,
        stage_verifier: TokenVerifier::with_api_key(&config.livekit_key, &config.livekit_secret),
        transcoding: Transcoding {
            ffmpeg: "ffmpeg".into(),
            rtmp_url: config.srs_rtmp_url.clone(),
            limit: config.transcodes,
            keep: KEEP_TRANSCODE,
            start_within: START_TRANSCODE_WITHIN,
        },
        taking: Taking {
            ffmpeg: "ffmpeg".into(),
            refresh: REFRESH_PICTURE,
            max_age: MAX_PICTURE_AGE,
            time_limit: TAKE_PICTURE_WITHIN,
            keep: KEEP_TAKING,
        },
        exporting: Exporting {
            directory: config.recordings_dir.clone(),
            ffmpeg: "ffmpeg".into(),
            time_limit: CONVERT_WITHIN,
            reserve: RESERVE,
        },
    };
    let app = Arc::new(App::new(store.clone(), stage.clone(), settings));
    let wake = app.wake.clone();
    app.alertmanager.update(&app.store).await;

    let public = TcpListener::bind(config.listen).await.context("bind the public address")?;
    let internal = TcpListener::bind(config.internal_listen).await.context("bind the internal address")?;
    tracing::info!(listen = %config.listen, internal = %config.internal_listen, "started");

    let recorder = Recorder {
        store: store.clone(),
        directory: config.recordings_dir,
        ffmpeg: "ffmpeg".into(),
        keep_days: config.recording_days,
        time_limit: CONVERT_WITHIN,
        retry_after: RETRY_AFTER,
        failures: Mutex::default(),
    };
    let media = Srs::new(config.srs_url)?;
    let composite_target = format!("{}/live", config.srs_rtmp_url);
    let reconciler = Reconciler::new(store.clone(), media.clone(), stage, composite_target);
    let stop = app.stop.clone();
    let serve =
        async |listener, router| axum::serve(listener, router).with_graceful_shutdown(stop.clone().cancelled_owned()).await;
    let work = async {
        tokio::try_join!(
            async { serve(public, public_router(app.clone())).await.context("public server") },
            async { serve(internal, internal_router(app.clone())).await.context("internal server") },
            async {
                tokio::join!(
                    reconciler.run(wake, stop.clone()),
                    recorder.run(stop.clone()),
                    app.exporter.run(&store, &stop),
                    notification::run(&app),
                    room::remind(&app),
                    figure::run(&app),
                    app.transcoder.run(&store, &media, &stop),
                    app.covers.run(&store, &media, &stop),
                );
                Ok(())
            },
        )?;
        // Changes may outlive their connections
        app.changes.close();
        app.changes.wait().await;
        anyhow::Ok(())
    };
    let deadline = async {
        stop_signal().await;
        tracing::info!("stopping");
        stop.cancel();
        sleep(STOP_WITHIN).await;
    };
    tokio::select! {
        result = work => {
            result?;
            tracing::info!("stopped");
        }
        () = deadline => tracing::warn!("stopped before everything was finished"),
    }
    Ok(())
}
