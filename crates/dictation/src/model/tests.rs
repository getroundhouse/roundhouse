use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fetching::FolderLock;
use fetching::serving::{Reply, serve};
use models::{ModelFile, ModelFiles};
use telemetry::testing::Logs;

use super::finding::THREAD;
use super::loading::retrying_once;
use super::{Failure, Load, Model, Readiness, RunsHere, Setup};
use crate::fake::FakeEngine;
use crate::{AudioIn, DoesntRunHere, Engine, EngineError, Hints, Language};

/// Long enough for a thread to load a stand-in engine, or a download from a server on this computer to fail.
const LIMIT: Duration = Duration::from_secs(10);

const VOCAB: ModelFile = ModelFile { path: "coreml/vocab.json", size_bytes: 5, sha256: WORDS_SHA256 };
const WORDS: &[u8] = b"words";
const WORDS_SHA256: [u8; 32] = [
    0xdb, 0xa3, 0x6b, 0xff, 0xa5, 0xca, 0xb0, 0xf9, 0x22, 0xd0, 0x87, 0xa3, 0xae, 0xb1, 0x79, 0xf9, 0xd4, 0xe7, 0x45,
    0xdf, 0x40, 0xb3, 0x23, 0xe1, 0xb1, 0x47, 0x14, 0x02, 0x84, 0x8c, 0x8a, 0x3e,
];

fn model(dir: &Path, files: &'static [ModelFile], from: &str, load: Load) -> Model {
    let files = ModelFiles { repository: "test", revision: "one", files };
    let runs_here = RunsHere::Known(Ok(()));
    Model::new(Setup { files, dir: dir.to_path_buf(), from: from.to_string(), load, runs_here })
}

/// A model with no files, which finds whether it runs here as `found` says once the gate it gives opens, as one that
/// loads a library takes a while.
fn finding(dir: &Path, load: Load, found: Result<(), DoesntRunHere>) -> (Model, flume::Sender<()>) {
    let (open, gate) = flume::bounded::<()>(1);
    let find = Arc::new(move || {
        assert_eq!(std::thread::current().name(), Some(THREAD), "it's found off the thread that made the model");
        let _ = gate.recv_timeout(LIMIT);
        found.clone()
    });
    let files = ModelFiles { repository: "test", revision: "one", files: &[] };
    let runs_here = RunsHere::FoundOnAThread(find);
    (Model::new(Setup { files, dir: dir.to_path_buf(), from: String::new(), load, runs_here }), open)
}

fn fake() -> Load {
    Arc::new(|_| Ok(Box::new(FakeEngine::new(&[])) as Box<dyn Engine>))
}

/// A stand-in engine that can't load the first `failures` times, and how many times it has been loaded.
fn counted(failures: usize) -> (Load, Arc<AtomicUsize>) {
    let loads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&loads);
    let load: Load = Arc::new(move |_| {
        if counted.fetch_add(1, Ordering::SeqCst) < failures {
            return Err(EngineError("its files are damaged".to_string()));
        }
        Ok(Box::new(FakeEngine::new(&[])) as Box<dyn Engine>)
    });
    (load, loads)
}

fn until(model: &Model, what: &str, stands: impl Fn(&Readiness) -> bool) {
    waiting::thread::until(LIMIT, format!("{what}, but it's {:?}", model.readiness()), || stands(&model.readiness()));
}

#[test]
fn a_model_thats_here_is_prepared_once_its_on_then_heard_with_until_its_off() {
    let dir = tempfile::tempdir().unwrap();
    let model = model(dir.path(), &[], "", fake());
    assert!(model.record(AudioIn::Fed, Hints::default(), Language::Auto).is_none(), "nothing's heard while it's off");

    model.turn_on();

    until(&model, "it to be ready", |stands| matches!(stands, Readiness::Ready));
    assert!(model.changed().try_recv().is_ok(), "it said it changed");
    assert!(model.record(AudioIn::Fed, Hints::default(), Language::Auto).is_some());
    model.turn_off();
    assert!(matches!(model.readiness(), Readiness::Off));
    assert!(model.record(AudioIn::Fed, Hints::default(), Language::Auto).is_none());
}

/// A stand-in engine whose each load waits for a word from `gate`, and how many times it has been loaded.
fn gated() -> (Load, flume::Sender<()>, Arc<AtomicUsize>) {
    let (open, gate) = flume::unbounded::<()>();
    let loads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&loads);
    let load: Load = Arc::new(move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
        gate.recv_timeout(LIMIT).map_err(|_| EngineError("nothing opened the gate".to_string()))?;
        Ok(Box::new(FakeEngine::new(&[])) as Box<dyn Engine>)
    });
    (load, open, loads)
}

#[test]
fn turned_off_and_on_while_it_loads_it_takes_that_load_rather_than_loading_a_second_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (load, open, loads) = gated();
    let model = model(dir.path(), &[], "", load);
    model.turn_on();
    waiting::thread::until(LIMIT, "it to start loading", || loads.load(Ordering::SeqCst) == 1);

    model.turn_off();
    assert!(matches!(model.readiness(), Readiness::Off));
    model.turn_on();
    assert!(matches!(model.readiness(), Readiness::Preparing));
    open.send(()).unwrap();

    until(&model, "it to be ready", |stands| matches!(stands, Readiness::Ready));
    assert_eq!(loads.load(Ordering::SeqCst), 1, "one copy was loaded");
    assert!(model.record(AudioIn::Fed, Hints::default(), Language::Auto).is_some());
}

#[test]
fn a_load_that_ends_while_its_off_is_let_go_of_and_turning_it_on_after_loads_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let (load, open, loads) = gated();
    let model = model(dir.path(), &[], "", load);
    model.turn_on();
    waiting::thread::until(LIMIT, "it to start loading", || loads.load(Ordering::SeqCst) == 1);
    model.turn_off();
    open.send(()).unwrap();
    waiting::thread::until(LIMIT, "the load to end and be let go of", || {
        model.shared.state.lock().letting_go.is_none()
    });
    assert!(matches!(model.readiness(), Readiness::Off), "it stayed off");

    model.turn_on();
    open.send(()).unwrap();

    until(&model, "it to be ready", |stands| matches!(stands, Readiness::Ready));
    assert_eq!(loads.load(Ordering::SeqCst), 2, "it loaded again");
}

#[test]
fn a_model_that_cant_load_once_is_loaded_again_before_it_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (damaged_once, loads) = counted(1);
    let model = model(dir.path(), &[], "", damaged_once);

    model.turn_on();

    // A failure that showed would stay until it's tried again.
    until(&model, "it to be ready without being tried again", |stands| matches!(stands, Readiness::Ready));
    assert_eq!(loads.load(Ordering::SeqCst), 2);
}

#[test]
fn a_model_that_cant_load_twice_says_why_and_loads_again_when_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let (damaged_twice, loads) = counted(2);
    let model = model(dir.path(), &[], "", damaged_twice);

    model.turn_on();

    until(&model, "it to fail", |stands| matches!(stands, Readiness::Failed(_)));
    let Readiness::Failed(failure) = model.readiness() else { unreachable!() };
    assert!(matches!(*failure, Failure::Prepare(_)));
    assert_eq!((failure.step(), failure.why("this Mac").as_str()), ("prepare", "its files are damaged."));
    assert_eq!(loads.load(Ordering::SeqCst), 2);
    model.retry();
    until(&model, "it to be ready once it loaded again", |stands| matches!(stands, Readiness::Ready));
    assert_eq!(loads.load(Ordering::SeqCst), 3);
}

#[test]
fn files_that_arent_here_are_downloaded_then_the_model_is_loaded_from_them() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(vec![(VOCAB.path.to_string(), vec![Reply::file(WORDS)])]).unwrap();
    let (load, loads) = counted(0);
    let model = model(dir.path(), &[VOCAB], &server.base, load);

    model.turn_on();

    assert!(matches!(model.readiness(), Readiness::Downloading));
    until(&model, "it to be ready", |stands| matches!(stands, Readiness::Ready));
    assert_eq!((model.bytes_on_disk(), loads.load(Ordering::SeqCst)), (VOCAB.size_bytes, 1));
}

#[test]
fn turning_it_off_stops_a_download_before_its_file_is_whole_and_loads_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (held, release) = Reply::file(WORDS).held_after(2);
    let server = serve(vec![(VOCAB.path.to_string(), vec![held])]).unwrap();
    let (load, loads) = counted(0);
    let model = model(dir.path(), &[VOCAB], &server.base, load);
    model.turn_on();
    waiting::thread::until(LIMIT, "the file to be asked for", || !server.asked().is_empty());

    model.turn_off();
    release.now();

    assert!(matches!(model.readiness(), Readiness::Off));
    // Taken once the download has let go of it.
    let _stopped = FolderLock::take(dir.path()).unwrap();
    let file = dir.path().join("one").join(VOCAB.path);
    assert!(!file.exists(), "the download stopped before the file was whole");
    assert!(std::path::PathBuf::from(format!("{}.part", file.display())).exists(), "and kept what came");
    assert_eq!(loads.load(Ordering::SeqCst), 0);
}

#[test]
fn files_that_cant_be_downloaded_say_why_and_a_device_that_cant_run_it_says_so() {
    const FILES: &[ModelFile] = &[ModelFile { path: "coreml/vocab.json", size_bytes: 3, sha256: [0; 32] }];
    let dir = tempfile::tempdir().unwrap();
    let server = serve(Vec::new()).unwrap();
    let model = model(dir.path(), FILES, &server.base, fake());

    model.turn_on();

    until(&model, "the download to fail", |stands| matches!(stands, Readiness::Failed(_)));
    let Readiness::Failed(failure) = model.readiness() else { unreachable!() };
    assert!(matches!(*failure, Failure::Download(_)), "{failure:?}");
    let files = ModelFiles { repository: "test", revision: "one", files: FILES };
    let runs_here = RunsHere::Known(Err(DoesntRunHere::NoRuntime("it's missing".to_string())));
    let setup = Setup { files, dir: dir.path().to_path_buf(), from: server.base.clone(), load: fake(), runs_here };
    let elsewhere = Model::new(setup);
    elsewhere.turn_on();
    assert!(matches!(elsewhere.readiness(), Readiness::DoesntRunHere(DoesntRunHere::NoRuntime(_))));
}

#[test]
fn turned_on_before_its_found_whether_it_runs_here_it_loads_nothing_until_it_is_then_is_made_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (load, loads) = counted(0);
    let (model, open) = finding(dir.path(), load, Ok(()));

    model.turn_on();

    assert_eq!(model.runs_here(), None);
    assert!(matches!(model.readiness(), Readiness::Off), "{:?}", model.readiness());
    assert_eq!(loads.load(Ordering::SeqCst), 0, "nothing loaded");
    open.send(()).unwrap();
    until(&model, "it to be ready", |stands| matches!(stands, Readiness::Ready));
    assert_eq!(model.runs_here(), Some(Ok(())));
    assert!(model.changed().try_recv().is_ok(), "it said it changed");
}

#[test]
fn found_not_to_run_here_it_says_so_once_its_on_but_stays_off_if_it_was_turned_off_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let why = DoesntRunHere::RuntimeDidntLoad("it's damaged".to_string());
    let (model, open) = finding(dir.path(), fake(), Err(why.clone()));
    model.turn_on();
    model.turn_off();

    open.send(()).unwrap();

    waiting::thread::until(LIMIT, "it to be found", || model.runs_here().is_some());
    assert!(matches!(model.readiness(), Readiness::Off), "{:?}", model.readiness());
    model.turn_on();
    assert!(matches!(model.readiness(), Readiness::DoesntRunHere(found) if found == why), "{:?}", model.readiness());
}

#[test]
fn deleting_the_model_lets_go_of_it_and_has_it_ready_again_once_its_gone_if_its_on() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("older")).unwrap();
    std::fs::write(dir.path().join("older/vocab.json"), b"words").unwrap();
    let (load, loads) = counted(0);
    let model = model(dir.path(), &[], "", load);
    assert_eq!(model.bytes_on_disk(), 5);
    model.turn_on();
    until(&model, "it to be ready", |stands| matches!(stands, Readiness::Ready));
    // Held, so the deletion waits for it, as it would for a download that's stopping.
    let held = FolderLock::take(dir.path()).unwrap();

    let deleted = model.delete().unwrap();

    assert!(matches!(model.readiness(), Readiness::Off), "it let go of the model");
    assert!(model.record(AudioIn::Fed, Hints::default(), Language::Auto).is_none());
    assert!(model.delete().is_none(), "one deletion at a time");
    drop(held);
    deleted.recv_timeout(LIMIT).unwrap().unwrap();
    assert_eq!(model.bytes_on_disk(), 0);
    assert!(!model.is_deleting());
    until(&model, "it to be ready again", |stands| matches!(stands, Readiness::Ready));
    assert_eq!(loads.load(Ordering::SeqCst), 2, "it loaded the model again");
}

#[test]
fn a_model_that_loads_is_logged_with_how_long_it_took_and_one_that_fails_twice_is_left_to_what_asked() {
    let logs = Logs::capture();

    assert!(retrying_once(&counted(1).0, Path::new("")).is_ok());
    assert!(retrying_once(&counted(2).0, Path::new("")).is_err());

    let events = logs.events();
    let [retried, loaded, retried_again] = events.as_slice() else { panic!("{events:#?}") };
    assert_eq!(loaded["event"], "dictation.model_loaded");
    assert!(loaded["fields"]["took_ms"].is_u64(), "{loaded}");
    for retried in [retried, retried_again] {
        assert_eq!(retried["event"], "dictation.model_load_retried");
        assert_eq!(retried["fields"]["error"], "its files are damaged", "{retried}");
    }
}
