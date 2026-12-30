//! Entire sessions: several studios, one machine, generated tone and picture.

use spacetime_session::{
    CameraChoice, Choice, Edit, Entry, FileState, FileView, ME, Options, PLAYER, Snapshot, Studio,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The helper, if a build of it is around. Without it these tests cover audio
/// only; `SPACETIME_ENCODER` points at one built elsewhere.
fn encoder() -> Option<PathBuf> {
    std::env::var_os("SPACETIME_ENCODER").map(PathBuf::from)
}

async fn studio(dir: &Path) -> Studio {
    let studio = Studio::new(Options {
        out_dir: dir.to_path_buf(),
        encoder: encoder().unwrap_or_default(),
        cameras: None,
        local: true,
        synthetic: true,
    });
    let camera = match encoder() {
        Some(_) => CameraChoice::Auto,
        None => CameraChoice::Off,
    };
    let choice = Choice {
        camera,
        ..Default::default()
    };
    studio.choose(choice).await.unwrap();
    let snapshot = studio.snapshot().await;
    assert!(snapshot.device_problems.is_empty(), "{snapshot:?}");
    studio
}

async fn until(studio: &Studio, what: &str, mut ok: impl FnMut(&Snapshot) -> bool) -> Snapshot {
    for _ in 0..300 {
        let snapshot = studio.snapshot().await;
        if ok(&snapshot) {
            return snapshot;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never saw: {what}\n{:#?}", studio.snapshot().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn guests_wait_at_the_door() {
    let dirs: [_; 2] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let host = studio(dirs[0].path()).await;
    let guest = studio(dirs[1].path()).await;
    let code = host.host("Hana".into()).await.unwrap();
    host.start_recording().await.unwrap();
    let entry = |s: &Snapshot| s.session.as_ref().unwrap().entry.clone();
    assert_eq!(entry(&host.snapshot().await), Entry::Inside);

    guest.join("Gus".into(), &code).await.unwrap();
    let hana = Entry::Waiting {
        host: "Hana".into(),
    };
    until(&guest, "waiting", |s| entry(s) == hana).await;
    answer(&host, "Gus", false).await;
    let seen = until(&guest, "denied", |s| entry(s) == Entry::Denied).await;
    assert!(!seen.recording && seen.session.unwrap().people.is_empty());
    guest.leave().await.unwrap();

    // They can ask again, and are told of nothing until they're in.
    guest.join("Gus".into(), &code).await.unwrap();
    until(&guest, "waiting", |s| entry(s) == hana).await;
    assert!(!guest.snapshot().await.recording);
    answer(&host, "Gus", true).await;
    until(&guest, "inside", |s| {
        entry(s) == Entry::Inside && s.recording
    })
    .await;
    host.stop_recording().await.unwrap();
    until(&host, "their file", |s| all_here(s, 1)).await;
    guest.leave().await.unwrap();
    host.leave().await.unwrap();
}

/// Wait for someone to knock, and answer.
async fn answer(host: &Studio, name: &str, admit: bool) {
    let knocked = |s: &Snapshot| {
        let knocks = &s.session.as_ref().unwrap().knocks;
        knocks.iter().any(|k| k.name == name)
    };
    let seen = until(host, name, knocked).await;
    let knocks = seen.session.unwrap().knocks;
    let knock = knocks.iter().find(|k| k.name == name).unwrap();
    host.answer(&knock.id, admit).await.unwrap();
}

/// Everything guests recorded has reached this host.
fn all_here(s: &Snapshot, guests: usize) -> bool {
    let theirs: Vec<_> = s.files.iter().filter(|f| !f.mine).collect();
    let people: std::collections::BTreeSet<_> = theirs.iter().map(|f| &f.person).collect();
    people.len() == guests && theirs.iter().all(|f| f.state == FileState::Done)
}

fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        if entry.path().is_dir() {
            found.extend(files(&entry.path(), ext));
        } else if entry.path().extension().is_some_and(|e| e == ext) {
            found.push(entry.path());
        }
    }
    found.sort();
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_from_hello_to_everyones_files() {
    let dirs: [_; 3] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let host = studio(dirs[0].path()).await;
    let ana = studio(dirs[1].path()).await;
    let ben = studio(dirs[2].path()).await;

    let code = host.host("Hana".into()).await.unwrap();
    ana.join("Ana".into(), &code).await.unwrap();
    answer(&host, "Ana", true).await;
    // Everyone hears and sees everyone.
    let talking = |n: usize| {
        move |s: &Snapshot| {
            let people = &s.session.as_ref().unwrap().people;
            people.len() == n && people.iter().all(|p| p.connected && p.level > 0.01)
        }
    };
    until(&host, "Ana talking", talking(1)).await;
    until(&ana, "Hana talking", talking(1)).await;
    if encoder().is_some() {
        let second = Duration::from_secs(5);
        assert!(ana.pictures().next(ME, second).await.is_some());
        let id = ana.snapshot().await.session.unwrap().people[0].id.clone();
        for _ in 0..10 {
            let jpeg = ana.pictures().next(&id, second).await.expect("video");
            assert!(jpeg.starts_with(&[0xff, 0xd8]));
        }
    }

    let tracks = if encoder().is_some() { 2 } else { 1 };
    // One button records everyone, even someone who turns up late.
    host.start_recording().await.unwrap();
    until(&ana, "Ana recording", |s| s.recording).await;
    ben.join("Ben".into(), &code).await.unwrap();
    answer(&host, "Ben", true).await;
    until(&ben, "Ben recording and talking to both", |s| {
        s.recording && talking(2)(s)
    })
    .await;
    until(&host, "both guests recording", |s| {
        let people = &s.session.as_ref().unwrap().people;
        people.len() == 2 && people.iter().all(|p| p.recording)
    })
    .await;

    // So does a new name.
    assert!(ana.rename("  ").await.is_err());
    ana.rename("Anna").await.unwrap();
    until(&host, "Ana renamed", |s| {
        let people = &s.session.as_ref().unwrap().people;
        people.iter().any(|p| p.name == "Anna") && people.iter().all(|p| p.name != "Ana")
    })
    .await;
    ana.rename("Ana").await.unwrap();

    // Muting reaches the others and silences the call, not the recording.
    ana.mute(true).await;
    until(&host, "Ana muted", |s| {
        let people = &s.session.as_ref().unwrap().people;
        people
            .iter()
            .any(|p| p.name == "Ana" && p.muted && p.level < 0.001)
    })
    .await;
    assert!(ana.snapshot().await.recording);
    tokio::time::sleep(Duration::from_millis(1500)).await;

    // The host watches everyone's files grow and arrive; guests only theirs.
    let growing = until(&host, "progress from everyone", |s| {
        let theirs: Vec<_> = s.files.iter().filter(|f| !f.mine).collect();
        let moving = |f: &&FileView| {
            f.state == FileState::Recording && f.bytes > 0 && f.total >= Some(f.bytes)
        };
        theirs.len() == 2 * tracks && theirs.iter().all(moving)
    })
    .await;
    assert_eq!(growing.files.len(), 3 * tracks);
    assert!(growing.files.iter().all(|f| f.take == 1 && !f.playable));
    let own = ana.snapshot().await.files;
    // Both can look at what they list, even now, and at nothing else.
    for (studio, list) in [(&host, &growing.files), (&ana, &own)] {
        for f in list {
            if f.file.ends_with(".wav") {
                let bars = studio.waveform(&f.file).await.unwrap();
                assert!(bars.iter().any(|b| *b > 200), "{bars:?}");
            } else {
                let strip = studio.filmstrip(&f.file).await.unwrap();
                assert!(strip.is_empty() || strip.starts_with(&[0xff, 0xd8]));
            }
        }
    }
    let hosts = growing
        .files
        .iter()
        .find(|f| f.mine && f.file.ends_with(".wav"));
    assert!(ana.waveform(&hosts.unwrap().file).await.is_err());
    assert!(host.waveform("../secret.wav").await.is_err());
    assert!(own.len() == tracks && own.iter().all(|f| f.mine && f.person == "Ana"));
    assert!(host.play(&growing.files[0].file, 0.0).await.is_err());

    host.stop_recording().await.unwrap();
    until(&ana, "Ana stopped", |s| !s.recording && s.saved.is_some()).await;
    until(&ben, "Ben stopped", |s| !s.recording && s.saved.is_some()).await;
    let end = until(&host, "both uploads complete", |s| all_here(s, 2)).await;
    assert!(end.saved.unwrap().problems.is_empty());
    assert!(
        end.files
            .iter()
            .all(|f| f.playable && f.total == Some(f.bytes))
    );

    for f in end.files.iter().filter(|f| f.file.ends_with(".mp4")) {
        let strip = host.filmstrip(&f.file).await.unwrap();
        assert!(strip.starts_with(&[0xff, 0xd8]));
    }

    // Only the host can play them, and only what is in the list.
    let bens = end.files.iter().find(|f| f.person == "Ben").unwrap();
    assert!(ben.play(&bens.file, 0.0).await.is_err());
    assert!(host.play("../secret.wav", 0.0).await.is_err());
    host.play(&bens.file, 0.0).await.unwrap();
    let playing = until(&host, "time passing", |s| {
        s.playback.as_ref().is_some_and(|p| p.at > 0.3)
    })
    .await;
    let playing = playing.playback.unwrap();
    assert!(playing.playing && playing.seconds > 1.0 && playing.problem.is_none());
    assert!(playing.has_sound && playing.has_video == encoder().is_some());
    if encoder().is_some() {
        let jpeg = host.pictures().next(PLAYER, Duration::from_secs(5)).await;
        assert!(jpeg.expect("a picture").starts_with(&[0xff, 0xd8]));
    }
    host.set_playing(false).await;
    host.seek(0.5).await;
    let paused = host.snapshot().await.playback.unwrap();
    assert!(!paused.playing && (paused.at - 0.5).abs() < 0.001);
    // However long a slow computer took to record it, only play the end.
    host.seek(playing.seconds - 0.5).await;
    host.set_playing(true).await;
    until(&host, "the end", |s| {
        s.playback
            .as_ref()
            .is_some_and(|p| !p.playing && p.at == p.seconds)
    })
    .await;
    host.close_player().await;

    host.leave().await.unwrap();
    // They can still be played once everyone has gone.
    let over = host.snapshot().await;
    assert!(over.session.is_none() && over.files.len() == 3 * tracks);
    assert!(
        over.files
            .iter()
            .all(|f| f.playable && f.state == FileState::Done)
    );
    host.play(&over.files[0].file, 0.5).await.unwrap();
    host.close_player().await;
    let after = until(&ana, "session over", |s| s.session.as_ref().unwrap().over).await;
    // Hana is gone, and Ben is still there to talk to.
    let left: Vec<_> = after
        .session
        .unwrap()
        .people
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(left, ["Ben"]);
    ana.leave().await.unwrap();
    ben.leave().await.unwrap();

    // The host has an exact copy of every guest's files, beside its own.
    let video = if encoder().is_some() { 1 } else { 0 };
    assert_eq!(files(dirs[0].path(), "wav").len(), 3);
    assert_eq!(files(dirs[0].path(), "mp4").len(), 3 * video);
    for dir in &dirs[1..] {
        for ext in ["wav", "mp4"] {
            for local in files(dir.path(), ext) {
                let received = files(dirs[0].path(), ext)
                    .into_iter()
                    .find(|p| p.file_name() == local.file_name())
                    .expect("on the host too");
                let bytes = std::fs::read(&local).unwrap();
                assert!(bytes.len() > 10_000);
                let magic: &[u8] = if ext == "wav" { b"RIFF" } else { b"ftyp" };
                assert!(bytes[..8].windows(4).any(|w| w == magic));
                assert!(bytes == std::fs::read(received).unwrap(), "{local:?}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn editing_what_was_recorded() {
    let mut dirs: [_; 3] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    if std::env::var_os("SPACETIME_KEEP").is_some() {
        dirs.iter_mut().for_each(|d| d.disable_cleanup(true));
    }
    let host = studio(dirs[0].path()).await;
    let ana = studio(dirs[1].path()).await;
    let ben = studio(dirs[2].path()).await;
    let code = host.host("Hana".into()).await.unwrap();
    ana.join("Ana".into(), &code).await.unwrap();
    answer(&host, "Ana", true).await;
    until(&host, "Ana", |s| {
        s.session.as_ref().unwrap().people.len() == 1
    })
    .await;
    host.start_recording().await.unwrap();
    assert!(host.open_edit(1).await.is_err());
    until(&ana, "Ana recording", |s| s.recording).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let late = std::time::Instant::now();
    ben.join("Ben".into(), &code).await.unwrap();
    answer(&host, "Ben", true).await;
    until(&ben, "Ben recording", |s| s.recording).await;
    let took = late.elapsed().as_secs_f64();
    // Long enough for clocks to be compared again.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    host.stop_recording().await.unwrap();
    // On a busy computer, guests may hear of it late, and go on until they do.
    let stopped = std::time::Instant::now();
    until(&ana, "Ana stopping", |s| !s.recording).await;
    until(&ben, "Ben stopping", |s| !s.recording).await;
    let lag = stopped.elapsed().as_secs_f64();
    until(&host, "everything", |s| all_here(s, 2)).await;

    // Everyone is where they were, and only the host can edit.
    assert!(ana.open_edit(1).await.is_err());
    assert!(host.open_edit(2).await.is_err());
    let editor = host.open_edit(1).await.unwrap();
    let names: Vec<_> = editor.lanes.iter().map(|l| l.person.as_str()).collect();
    assert_eq!(names, ["Hana", "Ana", "Ben"]);
    let [hana, anas, bens] = &editor.lanes[..] else {
        unreachable!()
    };
    assert!(hana.starts < 0.5 && anas.starts < 0.5, "{editor:#?}");
    assert!(
        (1.5..1.6 + took + 0.5).contains(&bens.starts),
        "{took}: {editor:#?}"
    );
    // They all stopped together.
    for lane in &editor.lanes {
        let after = lane.ends - hana.ends;
        assert!((-1.0..1.0 + lag).contains(&after), "{lag}: {editor:#?}");
        assert_eq!(lane.video.is_some(), encoder().is_some(), "{editor:#?}");
    }

    // Hana alone, then only the end of Ben, moved to follow her.
    let clip = |n: usize, at: f64, from: f64, to: f64| {
        let mut clip = editor.edit.clips[n].clone();
        clip.span = spacetime_session::Span { at, from, to };
        clip
    };
    // A busy computer can't be relied on to end both at once.
    let ends = [&bens.sound, &bens.video].into_iter().flatten();
    let end = ends.map(|t| t.starts + t.seconds).fold(f64::MAX, f64::min) - 0.2;
    let edit = Edit {
        clips: vec![clip(0, 0.0, 0.6, 1.6), clip(2, 1.5, end - 0.5, end)],
        muted: Vec::new(),
    };
    host.save_edit(1, edit.clone()).await.unwrap();
    assert_eq!(host.open_edit(1).await.unwrap().edit, edit);

    host.play_edit(1, edit.clone(), 0.2, false).await.unwrap();
    let ready = host.snapshot().await.playback.unwrap();
    assert!(!ready.playing && ready.at == 0.2 && ready.edit == Some(1));
    assert!((ready.seconds - 2.0).abs() < 1e-9);
    let second = Duration::from_secs(5);
    if encoder().is_some() {
        let jpeg = host.pictures().next(&hana.picture, second).await;
        assert!(jpeg.expect("Hana").starts_with(&[0xff, 0xd8]));
        host.seek(1.7).await;
        let jpeg = host.pictures().next(&bens.picture, second).await;
        let Some(jpeg) = jpeg else {
            let playback = host.snapshot().await.playback;
            if let Some(keep) = std::env::var_os("SPACETIME_KEEP") {
                for file in files(dirs[0].path(), "mp4") {
                    let name = format!("{}", file.strip_prefix(dirs[0].path()).unwrap().display());
                    let to = Path::new(&keep).join(name.replace(['/', '\\'], "_"));
                    std::fs::copy(&file, to).unwrap();
                }
            }
            panic!("no picture of Ben: {playback:#?} {edit:#?} {editor:#?}");
        };
        assert!(jpeg.starts_with(&[0xff, 0xd8]));
    }
    host.set_playing(true).await;
    until(&host, "the end", |s| {
        let p = s.playback.as_ref().unwrap();
        !p.playing && p.at == p.seconds && p.problem.is_none()
    })
    .await;
    host.close_player().await;

    // The recordings are as they were, and exports pile up beside them.
    let recorded = |dir: &Path| {
        let mut all = files(dir, "wav");
        all.retain(|p| !p.to_string_lossy().contains(" edit"));
        let read = |p: PathBuf| std::fs::read(p).unwrap();
        all.into_iter().map(read).collect::<Vec<_>>()
    };
    let before = recorded(dirs[0].path());
    let first = host.export_edit(1, edit.clone()).await.unwrap();
    let again = host.export_edit(1, edit.clone()).await.unwrap();
    assert!(first.ends_with("Recording 1 edit.wav") && again.ends_with("Recording 1 edit 2.wav"));
    assert_eq!(recorded(dirs[0].path()), before);
    // Two seconds of 32-bit stereo, silent in the gap and nowhere else.
    let wav = std::fs::read(first).unwrap();
    assert_eq!(wav.len(), 80 + 2 * 48_000 * 8);
    let loudest = |from: f64, to: f64| {
        let at = |t: f64| 80 + (t * 48_000.0) as usize * 8;
        (wav[at(from)..at(to)].chunks_exact(4))
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()).abs())
            .fold(0.0, f32::max)
    };
    let heard = [loudest(0.1, 0.9), loudest(1.6, 1.9)];
    assert!(heard.iter().all(|l| *l > 0.05), "{heard:?} {editor:#?}");
    assert_eq!(loudest(1.01, 1.49), 0.0);

    let nothing = Edit::default();
    let e = host.export_edit(1, nothing).await.unwrap_err();
    assert!(e.to_string().contains("no sound"), "{e}");
    let id = host.past().await.unwrap()[0].id.clone();
    assert!(host.reopen(&id).await.is_err());
    for studio in [&ben, &ana, &host] {
        studio.leave().await.unwrap();
    }

    // All of it is there again the next day.
    let shelf = |s: Snapshot| {
        assert!(s.hosted && s.session.is_none());
        let files = s.files.into_iter();
        let seen = files.map(|f| (f.file, f.person, f.mine, f.take, f.state, f.bytes));
        seen.collect::<Vec<_>>()
    };
    let before = shelf(host.snapshot().await);
    let next = studio(dirs[0].path()).await;
    let past = next.past().await.unwrap();
    assert_eq!(past.len(), 1);
    assert_eq!(past[0].people, ["Hana", "Ana", "Ben"]);
    assert_eq!(past[0].recordings, 1);
    assert!((past[0].seconds - hana.ends).abs() < 0.5, "{past:?}");
    for wrong in ["", "..", "session-", "session-/..", "nope"] {
        assert!(next.reopen(wrong).await.is_err(), "{wrong}");
    }
    next.reopen(&past[0].id).await.unwrap();
    assert_eq!(shelf(next.snapshot().await), before);
    let again = next.open_edit(1).await.unwrap();
    assert_eq!(again.edit, edit);
    for (now, then) in again.lanes.iter().zip(&editor.lanes) {
        assert_eq!((&now.id, now.mine), (&then.id, then.mine));
        assert!((now.starts - then.starts).abs() < 1e-6);
    }
    next.play_edit(1, edit, 0.2, false).await.unwrap();
    next.close_player().await;
    // Guests' own copies aren't sessions they hosted.
    assert!(ana.past().await.unwrap().is_empty());

    // From before it was written down, whoever began first was hosting.
    let folder = dirs[0].path().join(&past[0].id);
    for path in files(&folder, "json") {
        let text = std::fs::read_to_string(&path).unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
        json.as_object_mut().unwrap().remove("arrived");
        std::fs::write(&path, json.to_string()).unwrap();
    }
    next.reopen(&past[0].id).await.unwrap();
    assert_eq!(shelf(next.snapshot().await), before);
    // It makes way for a new one.
    next.host("Hana".into()).await.unwrap();
    assert!(next.snapshot().await.files.is_empty());
    next.leave().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_keeps_recording_when_the_host_vanishes() {
    let dirs: [_; 2] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    // The host lives on a runtime of its own, to be killed without goodbyes.
    let doomed = tokio::runtime::Runtime::new().unwrap();
    let host_dir = dirs[0].path().to_path_buf();
    let (host, code) = doomed
        .spawn(async move {
            let host = studio(&host_dir).await;
            let code = host.host("Hana".into()).await.unwrap();
            host.start_recording().await.unwrap();
            (host, code)
        })
        .await
        .unwrap();
    let guest = studio(dirs[1].path()).await;
    // Muted beforehand, nobody hears a thing, not even at first.
    guest.mute(true).await;
    assert!(guest.snapshot().await.muted);
    guest.join("Gus".into(), &code).await.unwrap();
    answer(&host, "Gus", true).await;
    until(&guest, "recording", |s| s.recording).await;
    doomed
        .spawn({
            let host = host.clone();
            async move {
                until(&host, "Gus there, muted", |s| {
                    let people = &s.session.as_ref().unwrap().people;
                    assert!(people.iter().all(|p| p.level < 0.001));
                    people.iter().any(|p| p.muted)
                })
                .await
            }
        })
        .await
        .unwrap();

    std::mem::forget(host);
    doomed.shutdown_background();
    until(&guest, "host missing", |s| {
        let people = &s.session.as_ref().unwrap().people;
        people.iter().all(|p| !p.connected)
    })
    .await;
    let snapshot = guest.snapshot().await;
    assert!(snapshot.recording && !snapshot.session.as_ref().unwrap().over);
    // And it goes on, on our own disk, with nobody there.
    let bytes = |s: &Snapshot| s.files.iter().filter_map(|f| f.total).sum::<u64>();
    let before = bytes(&snapshot);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let after = guest.snapshot().await;
    assert!(after.recording && bytes(&after) > before + 100_000);
    guest.stop_recording().await.unwrap();
    let saved = guest.snapshot().await.saved.unwrap();
    assert!(
        saved.problems.is_empty() && saved.bytes > 100_000,
        "{saved:?}"
    );
    guest.leave().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn mistakes_are_explained() {
    let dir = tempfile::tempdir().unwrap();
    let studio = studio(dir.path()).await;
    assert!(studio.start_recording().await.is_err());
    assert!(studio.host("  ".into()).await.is_err());
    assert!(studio.join("Gus".into(), "nope").await.is_err());
    studio.host("Hana".into()).await.unwrap();
    assert!(studio.host("Hana".into()).await.is_err());
    studio.start_recording().await.unwrap();
    let change = Choice {
        microphone: Some("another".into()),
        ..Default::default()
    };
    let e = studio.choose(change).await.unwrap_err();
    assert!(e.to_string().contains("Stop recording"), "{e}");
    studio.leave().await.unwrap();
    assert_eq!(files(dir.path(), "wav").len(), 1);

    // A session where nothing was recorded leaves nothing behind.
    let empty = tempfile::tempdir().unwrap();
    let quiet = self::studio(empty.path()).await;
    quiet.host("Hana".into()).await.unwrap();
    quiet.leave().await.unwrap();
    assert_eq!(std::fs::read_dir(empty.path()).unwrap().count(), 0);
}

/// Uses the public relays and discovery, so it only runs when asked for:
/// `cargo test -p spacetime-session -- --ignored`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet"]
async fn a_bare_code_is_enough_over_the_real_network() {
    let dirs: [_; 2] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let [host, guest] = std::array::from_fn(|i| {
        Studio::new(Options {
            out_dir: dirs[i].path().to_path_buf(),
            encoder: PathBuf::new(),
            cameras: None,
            local: false,
            synthetic: true,
        })
    });
    for studio in [&host, &guest] {
        let camera = CameraChoice::Off;
        let choice = Choice {
            camera,
            ..Default::default()
        };
        studio.choose(choice).await.unwrap();
    }
    let started = std::time::Instant::now();
    let code = host.host("Hana".into()).await.unwrap();
    assert!(!code.contains('@'));
    println!("hosting after {:?}", started.elapsed());
    let started = std::time::Instant::now();
    guest.join("Gus".into(), &code).await.unwrap();
    answer(&host, "Gus", true).await;
    let heard = until(&guest, "Hana talking", |s| {
        let people = &s.session.as_ref().unwrap().people;
        people.iter().any(|p| p.level > 0.01)
    })
    .await;
    let hana = &heard.session.unwrap().people[0];
    println!(
        "heard after {:?}; {} ms, relayed: {}",
        started.elapsed(),
        hana.rtt_ms,
        hana.relayed
    );
    host.start_recording().await.unwrap();
    until(&guest, "recording", |s| s.recording).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    host.stop_recording().await.unwrap();
    until(&host, "upload complete", |s| all_here(s, 1)).await;
    guest.leave().await.unwrap();
    host.leave().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn chatting_and_reacting() {
    let dirs: [_; 3] = std::array::from_fn(|_| tempfile::tempdir().unwrap());
    let host = studio(dirs[0].path()).await;
    let ana = studio(dirs[1].path()).await;
    let ben = studio(dirs[2].path()).await;
    assert!(ana.say("anyone?").await.is_err());

    let code = host.host("Hana".into()).await.unwrap();
    // Said before anyone could hear it.
    host.say("welcome").await.unwrap();
    ana.join("Ana".into(), &code).await.unwrap();
    answer(&host, "Ana", true).await;
    let said = |n: usize| {
        async move |studio: &Studio| {
            for _ in 0..200 {
                let chat = studio.chat().await;
                if chat.len() == n {
                    return chat;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("never saw {n} messages: {:#?}", studio.chat().await);
        }
    };
    let chat = said(1)(&ana).await;
    assert_eq!((chat[0].name.as_str(), chat[0].mine), ("Hana", false));
    ana.react(&chat[0].id, "👍", true).await.unwrap();
    ana.say("hi!").await.unwrap();
    let before = said(2)(&host).await;
    assert_eq!(before[0].reactions[0].people, ["Ana"]);

    // Someone late catches up, from each of the others.
    ben.join("Ben".into(), &code).await.unwrap();
    answer(&host, "Ben", true).await;
    let chat = said(2)(&ben).await;
    let texts: Vec<_> = chat.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["welcome", "hi!"]);
    ben.react(&chat[0].id, "👍", true).await.unwrap();
    ana.react(&chat[0].id, "👍", false).await.unwrap();
    for _ in 0..200 {
        let reactions = host.chat().await[0].reactions.clone();
        if reactions.len() == 1 && reactions[0].people == ["Ben"] {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(host.chat().await[0].reactions[0].people, ["Ben"]);
    assert!(host.snapshot().await.session.unwrap().chat_revision > 0);

    for studio in [&ben, &ana, &host] {
        studio.leave().await.unwrap();
    }
    assert!(host.chat().await.is_empty());
}
