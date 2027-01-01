//! The desktop app: a window onto a [`Studio`].
//!
//! Commands are the buttons. Everything shown comes back as one `studio` event
//! carrying a whole [`Snapshot`], so the UI never has to piece together what
//! happened from fragments. Live pictures are fetched from the `live:` scheme.

use servers::ServerChoice;
use spacetime_identity::{Account, AccountView, RecoveryWords, qr};
#[cfg(desktop)]
use spacetime_session::locate_helper;
use spacetime_session::{
    Available, Choice, Edit, EditorView, MessageView, Options, PastSession, Snapshot, Studio,
};
use std::path::PathBuf;
use std::time::Duration;
use tauri::http::{Response, StatusCode, header};
use tauri::{Emitter, Manager, RunEvent, State};
use tokio::sync::broadcast::error::RecvError;
use updates::Updates;

mod pages;
mod servers;
mod updates;
mod web;

#[cfg(desktop)]
mod clipboard;
#[cfg(target_os = "linux")]
mod omarchy;
#[cfg(target_os = "android")]
#[path = "android.rs"]
mod phone;
#[cfg(target_os = "ios")]
#[path = "ios.rs"]
mod phone;

const REFRESH: Duration = Duration::from_millis(100);
/// How often to look for a change of theme.
#[cfg(target_os = "linux")]
const LOOK_REFRESH: Duration = Duration::from_secs(1);
/// Long enough to finalize files and say goodbye; not so long as to seem hung.
const EXIT_TIMEOUT: Duration = Duration::from_secs(8);

/// How long to hold a request for a picture. Android's webview has few threads
/// to wait on, shared by everyone on screen.
const PICTURE_WAIT: Duration = Duration::from_millis(if cfg!(target_os = "android") {
    100
} else {
    1000
});

/// Where the identity is kept, within the app's own files.
const IDENTITY: &str = "identity";
const RING_TIMEOUT: Duration = Duration::from_secs(10);

type Reply<T = ()> = Result<T, String>;

fn reply<T>(result: impl Into<Result<T, anyhow::Error>>) -> Reply<T> {
    result.into().map_err(|e| format!("{e:#}"))
}

/// The UI can ask for its initial state rather than depending on an event
/// emitted before the webview has subscribed.
/// How to look like the rest of the desktop, if it's one we know.
#[cfg(target_os = "linux")]
#[tauri::command]
async fn desktop_look() -> Option<omarchy::Look> {
    omarchy::look()
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
async fn desktop_look() -> Option<()> {
    None
}

/// Follow the desktop as its theme changes.
#[cfg(target_os = "linux")]
fn follow_desktop(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last = None;
        let mut tick = tokio::time::interval(LOOK_REFRESH);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            // While themes change, there may be none for a moment.
            let Some(look) = omarchy::look() else {
                continue;
            };
            if last.as_ref() == Some(&look) {
                continue;
            }
            app.emit("look", &look).ok();
            last = Some(look);
        }
    });
}

#[tauri::command]
async fn studio_snapshot(studio: State<'_, Studio>) -> Reply<Snapshot> {
    Ok(studio.snapshot().await)
}

#[tauri::command]
async fn host(
    name: String,
    studio: State<'_, Studio>,
    account: State<'_, Account>,
) -> Reply<String> {
    account.set_name(&name);
    let code = reply(studio.host(name).await)?;
    #[cfg(mobile)]
    phone::in_session(true);
    Ok(code)
}

#[tauri::command]
async fn join(
    name: String,
    code: String,
    studio: State<'_, Studio>,
    account: State<'_, Account>,
) -> Reply {
    account.set_name(&name);
    reply(studio.join(name, &code).await)?;
    #[cfg(mobile)]
    phone::in_session(true);
    Ok(())
}

#[tauri::command]
async fn leave(studio: State<'_, Studio>, account: State<'_, Account>) -> Reply {
    account.hang_up();
    let left = reply(studio.leave().await);
    #[cfg(mobile)]
    phone::in_session(false);
    left
}

#[tauri::command]
async fn rename(name: String, studio: State<'_, Studio>) -> Reply {
    reply(studio.rename(&name).await)
}

#[tauri::command]
async fn chat(studio: State<'_, Studio>) -> Reply<Vec<MessageView>> {
    Ok(studio.chat().await)
}

#[tauri::command]
async fn say(text: String, studio: State<'_, Studio>) -> Reply {
    reply(studio.say(&text).await)
}

#[tauri::command]
async fn react(message: String, emoji: String, on: bool, studio: State<'_, Studio>) -> Reply {
    reply(studio.react(&message, &emoji, on).await)
}

/// The page isn't always allowed to do this itself.
#[tauri::command]
async fn copy(text: String) -> Reply {
    #[cfg(mobile)]
    return reply(phone::copy(&text));
    #[cfg(desktop)]
    reply(clipboard::copy(text))
}

#[tauri::command]
async fn mute(muted: bool, studio: State<'_, Studio>) -> Reply {
    studio.mute(muted).await;
    Ok(())
}

#[tauri::command]
async fn record(on: bool, studio: State<'_, Studio>) -> Reply {
    reply(if on {
        studio.start_recording().await
    } else {
        studio.stop_recording().await
    })
}

#[tauri::command]
async fn choose_devices(choice: Choice, studio: State<'_, Studio>) -> Reply {
    #[cfg(mobile)]
    phone::permissions().await;
    reply(studio.choose(choice).await)
}

#[tauri::command]
async fn available_devices(studio: State<'_, Studio>) -> Reply<Available> {
    #[cfg(mobile)]
    phone::permissions().await;
    Ok(studio.available().await)
}

#[tauri::command]
async fn play(file: String, from: f64, studio: State<'_, Studio>) -> Reply {
    reply(studio.play(&file, from).await)
}

#[tauri::command]
async fn waveform(file: String, studio: State<'_, Studio>) -> Reply<Vec<u8>> {
    reply(studio.waveform(&file).await)
}

/// A JPEG, as raw bytes.
#[tauri::command]
async fn filmstrip(file: String, studio: State<'_, Studio>) -> Reply<tauri::ipc::Response> {
    reply(studio.filmstrip(&file).await).map(tauri::ipc::Response::new)
}

/// Raw bytes, as an hour of it is a lot of numbers.
#[tauri::command]
async fn loudness(file: String, studio: State<'_, Studio>) -> Reply<tauri::ipc::Response> {
    reply(studio.loudness(&file).await).map(tauri::ipc::Response::new)
}

#[tauri::command]
async fn answer(id: String, admit: bool, studio: State<'_, Studio>) -> Reply {
    reply(studio.answer(&id, admit).await)
}

#[tauri::command]
async fn past(studio: State<'_, Studio>) -> Reply<Vec<PastSession>> {
    reply(studio.past().await)
}

#[tauri::command]
async fn reopen(id: String, studio: State<'_, Studio>) -> Reply {
    reply(studio.reopen(&id).await)
}

#[tauri::command]
async fn open_edit(take: usize, studio: State<'_, Studio>) -> Reply<EditorView> {
    reply(studio.open_edit(take).await)
}

#[tauri::command]
async fn save_edit(take: usize, edit: Edit, studio: State<'_, Studio>) -> Reply {
    reply(studio.save_edit(take, edit).await)
}

#[tauri::command]
async fn play_edit(
    take: usize,
    edit: Edit,
    at: f64,
    playing: bool,
    studio: State<'_, Studio>,
) -> Reply {
    reply(studio.play_edit(take, edit, at, playing).await)
}

#[tauri::command]
async fn export_edit(take: usize, edit: Edit, studio: State<'_, Studio>) -> Reply<PathBuf> {
    reply(studio.export_edit(take, edit).await)
}

#[tauri::command]
async fn set_playing(playing: bool, studio: State<'_, Studio>) -> Reply {
    studio.set_playing(playing).await;
    Ok(())
}

#[tauri::command]
async fn seek(seconds: f64, studio: State<'_, Studio>) -> Reply {
    studio.seek(seconds).await;
    Ok(())
}

#[tauri::command]
async fn close_player(studio: State<'_, Studio>) -> Reply {
    studio.close_player().await;
    Ok(())
}

#[tauri::command]
async fn account(account: State<'_, Account>) -> Reply<AccountView> {
    Ok(account.view())
}

/// Twelve words for someone new, who isn't anyone until `become_person`.
#[tauri::command]
async fn new_words() -> Reply<Vec<&'static str>> {
    reply(RecoveryWords::generate()).map(|w| w.words().collect())
}

#[tauri::command]
async fn become_person(
    words: String,
    device: String,
    new: bool,
    account: State<'_, Account>,
) -> Reply {
    reply(account.become_person(&words, &device, new).await)
}

#[tauri::command]
async fn remove_device(id: String, account: State<'_, Account>) -> Reply {
    reply(account.remove(&id).await)
}

#[tauri::command]
async fn show_link_code(device: String, account: State<'_, Account>) -> Reply {
    reply(account.show_code(&device).await)
}

#[tauri::command]
async fn link_device(code: String, account: State<'_, Account>) -> Reply {
    reply(account.link(&code).await)
}

#[tauri::command]
async fn answer_link(matches: bool, account: State<'_, Account>) -> Reply {
    account.answer(matches);
    Ok(())
}

#[tauri::command]
async fn stop_linking(account: State<'_, Account>) -> Reply {
    account.stop();
    Ok(())
}

/// Look for a link code in what our own camera sees, for a moment.
#[tauri::command]
async fn scan_link_code(viewer: u32, studio: State<'_, Studio>) -> Reply<Option<String>> {
    let pictures = studio.pictures();
    let Some(jpeg) = pictures.next_for(viewer, ME, PICTURE_WAIT).await else {
        return Ok(None);
    };
    let found = tauri::async_runtime::spawn_blocking(move || qr::read(&jpeg)).await;
    Ok(found.map_err(|e| e.to_string())?.map(|c| c.to_string()))
}

/// Show a code, for someone to become a friend with.
#[tauri::command]
async fn show_friend_code(name: String, account: State<'_, Account>) -> Reply {
    reply(account.offer_friendship(&name).await)
}

#[tauri::command]
async fn add_friend(code: String, name: String, account: State<'_, Account>) -> Reply {
    reply(account.ask_friendship(&code, &name).await)
}

#[tauri::command]
async fn claim_handle(handle: String, name: String, account: State<'_, Account>) -> Reply {
    reply(account.claim_handle(&handle, &name).await)
}

#[tauri::command]
async fn release_handle(account: State<'_, Account>) -> Reply {
    reply(account.release_handle().await)
}

/// Ask whoever has a handle to be friends, as `name`.
#[tauri::command]
async fn ask_handle(handle: String, name: String, account: State<'_, Account>) -> Reply {
    reply(account.ask_handle(&handle, &name).await)
}

#[tauri::command]
async fn forget_asking(handle: String, account: State<'_, Account>) -> Reply {
    reply(account.forget_asking(&handle))
}

#[tauri::command]
async fn answer_ask(
    id: String,
    how: spacetime_identity::Reply,
    name: String,
    account: State<'_, Account>,
) -> Reply {
    reply(account.answer_ask(&id, how, &name))
}

/// Someone may be waiting for an answer, or us for theirs.
#[tauri::command]
async fn look_for_asks(account: State<'_, Account>) -> Reply {
    account.look_soon();
    Ok(())
}

#[tauri::command]
async fn remove_friend(person: String, account: State<'_, Account>) -> Reply {
    reply(account.unfriend(&person))?;
    #[cfg(target_os = "android")]
    phone::find_address(true);
    Ok(())
}

/// Call a friend to the session we're hosting, or to a new one.
#[tauri::command]
async fn call_friend(
    person: String,
    name: String,
    studio: State<'_, Studio>,
    account: State<'_, Account>,
) -> Reply {
    reply(account.ensure_reachable(&person))?;
    let code = match studio.snapshot().await.session {
        Some(s) if s.hosting => s.code,
        Some(_) => return Err("Only the host can call people.".into()),
        None => host(name, studio, account.clone()).await?,
    };
    reply(account.call(&person, &code))
}

#[tauri::command]
async fn stop_calling(account: State<'_, Account>) -> Reply {
    account.hang_up();
    Ok(())
}

#[tauri::command]
async fn answer_call(
    call: String,
    accept: bool,
    name: String,
    studio: State<'_, Studio>,
    account: State<'_, Account>,
) -> Reply {
    take_call(&studio, &account, &call, accept.then_some(name)).await
}

/// Join the session a friend is calling us to, as `name`, or decline.
async fn take_call(studio: &Studio, account: &Account, call: &str, name: Option<String>) -> Reply {
    let mut guest = None;
    if let Some(name) = name {
        let code = reply(account.code_of(call))?;
        // Not every system opens a speaker twice.
        studio.ring(false).await;
        account.set_name(&name);
        reply(studio.join(name, &code).await)?;
        #[cfg(mobile)]
        phone::in_session(true);
        guest = studio.id().await;
    }
    account.answer_call(call, guest);
    Ok(())
}

/// Have phones rung that Spacetime isn't open on.
fn pass_on_rings(app: tauri::AppHandle, account: &Account) {
    let mut pushes = account.pushes();
    tauri::async_runtime::spawn(async move {
        let client = web::client(RING_TIMEOUT);
        let client = match client {
            Ok(client) => client,
            Err(e) => return log::error!("ringing phones: {e:#}"),
        };
        loop {
            match pushes.recv().await {
                Ok(push) => {
                    let asked = client
                        .post(app.state::<ServerChoice>().ring())
                        .json(&push)
                        .send();
                    tauri::async_runtime::spawn(async move {
                        let done = asked.await.and_then(|r| r.error_for_status());
                        // Without the address, which it may otherwise name.
                        if let Err(e) = done {
                            log::warn!("ringing a phone: {}", e.without_url());
                        }
                    });
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
}

/// Let friends in who answered a call, without a knock.
fn let_friends_in(studio: Studio, account: &Account) {
    let mut coming = account.coming();
    tauri::async_runtime::spawn(async move {
        loop {
            match coming.recv().await {
                Ok(guest) => {
                    if let Err(e) = studio.answer(&guest, true).await {
                        log::warn!("letting a friend in: {e:#}");
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
}

/// Tell the UI whenever the account changes.
fn follow_account(app: tauri::AppHandle, studio: Studio, account: &Account) {
    let mut views = account.watch();
    tauri::async_runtime::spawn(async move {
        #[cfg(desktop)]
        let mut ringing = 0;
        while views.changed().await.is_ok() {
            let view = views.borrow_and_update().clone();
            // The window may be behind others, or minimized.
            #[cfg(desktop)]
            {
                let attention = tauri::UserAttentionType::Critical;
                if view.ringing.len() > ringing
                    && let Some(window) = app.webview_windows().values().next()
                {
                    window.request_user_attention(Some(attention)).ok();
                }
                ringing = view.ringing.len();
            }
            // One session at a time, and nobody wants a ringtone in a recording.
            let aloud = !view.ringing.is_empty() && studio.id().await.is_none();
            // Off screen, its notification rings instead.
            #[cfg(target_os = "android")]
            let aloud = aloud && phone::on_screen();
            app.emit("account", view).ok();
            studio.ring(aloud).await;
        }
    });
}

fn is_set(variable: &str) -> bool {
    std::env::var_os(variable).is_some_and(|v| !v.is_empty() && v != "0")
}

fn options(app: &tauri::App, account: &Account) -> tauri::Result<Options> {
    Ok(Options {
        out_dir: match std::env::var_os("SPACETIME_DIR") {
            Some(dir) => PathBuf::from(dir),
            // Readable by the user's file manager.
            #[cfg(mobile)]
            None => app.path().document_dir()?,
            #[cfg(desktop)]
            None => app.path().home_dir()?.join("Spacetime"),
        },
        encoder: match std::env::var_os("SPACETIME_ENCODER") {
            Some(path) => PathBuf::from(path),
            #[cfg(mobile)]
            None => PathBuf::new(),
            #[cfg(desktop)]
            None => locate_helper(app.path().resource_dir().ok().as_deref()),
        },
        #[cfg(mobile)]
        cameras: Some(std::sync::Arc::new(phone::PhoneCameras)),
        #[cfg(desktop)]
        cameras: None,
        local: is_set("SPACETIME_LOCAL"),
        synthetic: is_set("SPACETIME_SYNTHETIC"),
        friends: Some(std::sync::Arc::new(account.clone())),
    })
}

/// Our own picture's id.
const ME: &str = "me";

/// `live://localhost/<person>?<viewer>-<anything>`: that person's next picture
/// as a JPEG, or 204 when there isn't one soon.
async fn picture(studio: Studio, path: String, query: String) -> Response<Vec<u8>> {
    let who = path.trim_start_matches('/');
    let viewer = query.split('-').next().and_then(|v| v.parse().ok());
    let pictures = studio.pictures();
    let next = pictures
        .next_for(viewer.unwrap_or(0), who, PICTURE_WAIT)
        .await;
    let mut response = Response::builder().header(header::CACHE_CONTROL, "no-store");
    let body = match next {
        Some(jpeg) => {
            response = response.header(header::CONTENT_TYPE, "image/jpeg");
            jpeg.to_vec()
        }
        None => {
            response = response.status(StatusCode::NO_CONTENT);
            Vec::new()
        }
    };
    response.body(body).unwrap_or_default()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    env_logger::init();
    #[cfg(target_os = "ios")]
    env_logger::Builder::new()
        .filter_level(log::LevelFilter::Info)
        .init();
    let app = tauri::Builder::default();
    #[cfg(desktop)]
    let app = app.plugin(tauri_plugin_updater::Builder::new().build());
    app.invoke_handler(tauri::generate_handler![
        studio_snapshot,
        desktop_look,
        host,
        join,
        leave,
        answer,
        mute,
        copy,
        rename,
        chat,
        say,
        react,
        record,
        choose_devices,
        available_devices,
        play,
        waveform,
        filmstrip,
        loudness,
        past,
        reopen,
        open_edit,
        save_edit,
        play_edit,
        export_edit,
        set_playing,
        seek,
        close_player,
        account,
        new_words,
        become_person,
        claim_handle,
        release_handle,
        ask_handle,
        forget_asking,
        answer_ask,
        look_for_asks,
        remove_device,
        show_link_code,
        link_device,
        answer_link,
        stop_linking,
        scan_link_code,
        show_friend_code,
        add_friend,
        remove_friend,
        pages::page,
        pages::save_page,
        pages::refresh_page,
        pages::friends_page,
        pages::set_listed,
        pages::show_page_files,
        pages::open_link,
        call_friend,
        stop_calling,
        answer_call,
        updates::update_view,
        updates::install_update,
        updates::check_for_updates,
        servers::servers,
        servers::choose_servers,
    ])
    .register_asynchronous_uri_scheme_protocol("live", |ctx, request, responder| {
        let studio = ctx.app_handle().state::<Studio>().inner().clone();
        let path = request.uri().path().to_string();
        let query = request.uri().query().unwrap_or_default().to_string();
        tauri::async_runtime::spawn(async move {
            responder.respond(picture(studio, path, query).await);
        });
    })
    .setup(|app| {
        #[cfg(target_os = "ios")]
        phone::start();
        app.manage(ServerChoice::open(&app.path().app_config_dir()?));
        let identity = app.path().app_data_dir()?.join(IDENTITY);
        #[cfg(target_os = "ios")]
        if let Err(e) = phone::keep_from_backup(&identity) {
            log::error!("keeping the identity from backups: {e:#}");
        }
        let account = Account::open(identity, is_set("SPACETIME_LOCAL"));
        let options = options(app, &account)?;
        let studio = tauri::async_runtime::block_on(async { Studio::new(options) });
        app.manage(studio.clone());
        follow_account(app.handle().clone(), studio.clone(), &account);
        let_friends_in(studio.clone(), &account);
        pass_on_rings(app.handle().clone(), &account);
        account.use_directory(servers::directory(app.handle().clone()));
        tauri::async_runtime::spawn({
            let account = account.clone();
            async move { account.keep_looking().await }
        });
        #[cfg(target_os = "android")]
        tauri::async_runtime::spawn(phone::follow_calls(studio.clone(), account.clone()));
        tauri::async_runtime::spawn({
            let account = account.clone();
            async move { account.keep_in_step().await }
        });
        app.manage(Updates::start(
            app.handle().clone(),
            studio.clone(),
            account.clone(),
            app.path().app_config_dir()?,
        ));
        app.manage(account);
        #[cfg(target_os = "linux")]
        follow_desktop(app.handle().clone());
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            let mut tick = tokio::time::interval(REFRESH);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                handle.emit("studio", studio.snapshot().await).ok();
            }
        });
        Ok(())
    })
    .build(tauri::generate_context!())
    .expect("error while building the app")
    .run(|app, event| {
        // The first request is the window closing; the second is ours.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
            let (app, studio) = (app.clone(), app.state::<Studio>().inner().clone());
            let account = app.state::<Account>().inner().clone();
            tauri::async_runtime::spawn(async move {
                let leaving = async { tokio::join!(studio.leave(), account.close()).0 };
                match tokio::time::timeout(EXIT_TIMEOUT, leaving).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => log::error!("leaving: {e:#}"),
                    Err(_) => log::error!("leaving took too long"),
                }
                app.exit(0);
            });
        }
    });
}
