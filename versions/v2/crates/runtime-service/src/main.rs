use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
};

mod adapter_authority;
#[cfg(feature = "roadmap-6-analysis")]
mod analysis_provider;
#[cfg(feature = "roadmap-6-analysis")]
mod book_analysis;
#[cfg(feature = "direction-measure")]
mod direction_log;
#[cfg(feature = "direction-measure")]
mod direction_owner;
#[cfg(feature = "direction-measure")]
mod entry_flow_host;
#[cfg(feature = "direction-measure")]
mod entry_flow_start;
mod evidence_loss;
mod evidence_pipeline;
mod evidence_pipeline_overflow;
mod evidence_pipeline_worker;
mod evidence_recorder;
mod evidence_resources;
mod market_adapter_control;
mod market_worker;
#[cfg(feature = "roadmap-5e")]
mod market_worker_observation;
mod market_worker_open_interest;
mod market_worker_retirement;
mod market_worker_sources;
#[cfg(feature = "roadmap-5e")]
mod observation_pipeline;
#[cfg(test)]
mod online_mode_spec;
mod online_settings;
#[cfg(feature = "direction-measure")]
mod operation_binding;
mod operator_commands;
mod operator_decode;
mod operator_sources;
mod polling_budget;
use operator_decode::decode_command;
mod operator_positioning;
mod operator_projection;
mod operator_snapshot;
mod operator_snapshot_support;
mod operator_top_account_policy;
mod operator_top_position_policy;
#[cfg(feature = "roadmap-5e")]
mod top_account_credential;
#[cfg(feature = "roadmap-5e")]
mod top_position_credential;
mod workers;
mod workers_market;
mod workers_observer;

#[cfg(all(test, feature = "roadmap-5e"))]
mod observation_pipeline_spec;
#[cfg(all(test, feature = "roadmap-5e"))]
mod rpi_depth_lifecycle_spec;
#[cfg(all(test, feature = "roadmap-5e"))]
mod rpi_depth_source_spec;

use evidence_pipeline::EvidencePipeline;
#[cfg(feature = "roadmap-5e")]
use observation_pipeline::{ObservationAppendixRead, ObservationPipeline};
use operator_commands::{commit_apply, execute, prepare_apply};
use operator_projection::OperatorProjection;
use operator_snapshot::{publish_operator_cache, snapshot};
use workers::{spawn_market_worker, spawn_operator_publisher, spawn_supervision_worker};

use adapter_authority::{MarketAdapterAuthority, market_adapter_authority};
use v2_market_data_binance::{AdapterStatus, OpenInterestStatus};
use v2_runtime_core::{
    FileSettingsRepository, OperatorCommand, OperatorSnapshot, SessionRuntime, SettingsCandidate,
    SettingsPort, encode_operator_snapshot,
};

pub(crate) struct RuntimeState {
    pub(crate) settings: SettingsPort,
    pub(crate) staged: SettingsCandidate,
    pub(crate) repository: FileSettingsRepository,
    pub(crate) runtime: SessionRuntime,
    pub(crate) status: String,
    pub(crate) market_status: Option<AdapterStatus>,
    pub(crate) futures_market_status: Option<AdapterStatus>,
    pub(crate) spot_status: Option<AdapterStatus>,
    pub(crate) open_interest_status: Option<OpenInterestStatus>,
    pub(crate) market_enabled: bool,
}

fn main() -> std::io::Result<()> {
    evidence_resources::initialize()?;
    let socket = std::env::var("V2_RUNTIME_SOCKET")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("versions/v2/.runtime/runtime.sock"));
    if let Some(parent) = socket.parent() {
        fs::create_dir_all(parent)?;
    }
    let _ = fs::remove_file(&socket);
    let repository = FileSettingsRepository::new(
        std::env::var("V2_SETTINGS_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("versions/v2/.runtime/settings.snapshot")),
    );
    let settings = SettingsPort::new();
    let staged = online_settings::bootstrap(&settings, &repository);
    let state = Arc::new(Mutex::new(RuntimeState {
        runtime: SessionRuntime::new(settings.clone(), 256),
        settings,
        staged,
        repository,
        status: "runtime alive; operator detached safely".to_owned(),
        market_status: None,
        futures_market_status: None,
        spot_status: None,
        open_interest_status: None,
        market_enabled: std::env::var("V2_MARKET_LIVE").as_deref() == Ok("1"),
    }));
    let projection = OperatorProjection::start();
    #[cfg(not(feature = "direction-measure"))]
    let evidence = EvidencePipeline::start(4_096);
    #[cfg(feature = "direction-measure")]
    let (evidence, direction_records, _entry_flow) = operation_binding::start_evidence(4_096)?;
    #[cfg(feature = "direction-measure")]
    let _direction_log = direction_records
        .map(|reader| {
            let path = std::env::var_os("V2_DIRECTION_LOG_PATH").map(std::path::PathBuf::from);
            direction_log::keep(reader, path.as_deref())
        })
        .transpose()?;
    #[cfg(feature = "roadmap-6-analysis")]
    let analysis = book_analysis::start(Arc::downgrade(&state), evidence.analysis_reader());
    #[cfg(feature = "roadmap-5e")]
    let credential = top_account_credential::load().map_err(std::io::Error::other)?;
    #[cfg(feature = "roadmap-5e")]
    let position_credential = top_position_credential::load().map_err(std::io::Error::other)?;
    #[cfg(feature = "roadmap-5e")]
    let observation = ObservationPipeline::linked_with_positioning_credentials(
        evidence.capture_link(),
        credential,
        position_credential,
    );
    let initial_snapshot = {
        let state = state.lock().expect("runtime state initializes unlocked");
        snapshot(&state, projection.snapshot(), projection.drops())
    };
    let published = Arc::new(RwLock::new(initial_snapshot));
    spawn_supervision_worker(Arc::clone(&state), projection.clone(), evidence.clone());
    spawn_market_worker(
        Arc::clone(&state),
        projection.clone(),
        evidence.clone(),
        #[cfg(feature = "roadmap-5e")]
        observation.clone(),
    );
    spawn_operator_publisher(
        Arc::clone(&state),
        projection.clone(),
        evidence.clone(),
        Arc::clone(&published),
        #[cfg(feature = "roadmap-5e")]
        observation.clone(),
    );

    let listener = UnixListener::bind(&socket)?;
    eprintln!("v2-runtime-service listening on {}", socket.display());
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => handle_client(
                stream,
                Arc::clone(&state),
                Arc::clone(&published),
                #[cfg(feature = "roadmap-6-analysis")]
                analysis.clone(),
                projection.clone(),
                evidence.clone(),
                #[cfg(feature = "roadmap-5e")]
                observation.clone(),
            ),
            Err(error) => eprintln!("operator connection failed: {error}"),
        }
    }
    Ok(())
}

fn handle_client(
    stream: UnixStream,
    state: Arc<Mutex<RuntimeState>>,
    published: Arc<RwLock<OperatorSnapshot>>,
    #[cfg(feature = "roadmap-6-analysis")] analysis: Arc<Mutex<book_analysis::lane::LaneCache>>,
    projection: OperatorProjection,
    evidence: EvidencePipeline,
    #[cfg(feature = "roadmap-5e")] observation: ObservationPipeline,
) {
    let reader = match stream.try_clone() {
        Ok(stream) => BufReader::new(stream),
        Err(_) => return,
    };
    let mut writer = stream;
    for line in reader.lines().map_while(Result::ok) {
        let response = if line == "ANALYSIS" || line.starts_with("ANALYSIS_EDIT|") {
            #[cfg(feature = "roadmap-6-analysis")]
            {
                book_analysis::respond(&line, &state, &analysis, &evidence.analysis_reader())
            }
            #[cfg(not(feature = "roadmap-6-analysis"))]
            {
                "ERROR|analysis requires roadmap-6-analysis build".to_owned()
            }
        } else if line == "SNAPSHOT" {
            published
                .read()
                .map(|snapshot| encode_operator_snapshot(&snapshot))
                .unwrap_or_else(|_| "ERROR|snapshot cache".to_owned())
        } else if line == "OBSERVATION_CONTROLS" {
            operator_sources::query(&state).unwrap_or_else(|e| format!("ERROR|{e}"))
        } else if line == "TOP_POSITION_POLICY" {
            operator_top_position_policy::query(&state).unwrap_or_else(|e| format!("ERROR|{e}"))
        } else if line == "TOP_ACCOUNT_POLICY" {
            operator_top_account_policy::query(&state).unwrap_or_else(|e| format!("ERROR|{e}"))
        } else if line == "GLOBAL_ACCOUNT_POLICY" {
            operator_positioning::query(&state).unwrap_or_else(|e| format!("ERROR|{e}"))
        } else if let Some(command) = decode_command(&line) {
            let result = execute_operator_command(
                &state,
                command,
                &projection,
                &evidence,
                #[cfg(feature = "roadmap-5e")]
                &observation,
            );
            match result {
                Ok(snapshot) => finalize_command_snapshot(
                    &published,
                    snapshot,
                    #[cfg(feature = "roadmap-5e")]
                    &observation,
                )
                .map(|snapshot| encode_operator_snapshot(&snapshot))
                .unwrap_or_else(|error| format!("ERROR|{error}")),
                Err(error) => format!("ERROR|{error}"),
            }
        } else {
            "ERROR|unknown command".to_owned()
        };
        let analytical = line == "ANALYSIS" || line.starts_with("ANALYSIS_EDIT|");
        if analytical {
            let _ = writer.set_write_timeout(Some(std::time::Duration::from_millis(100)));
        }
        if writeln!(writer, "{response}").is_err() {
            break;
        }
        if analytical {
            break;
        } // One bounded response; no idle analytical client owns accept.
    }
}

fn finalize_command_snapshot(
    published: &RwLock<OperatorSnapshot>,
    snapshot: OperatorSnapshot,
    #[cfg(feature = "roadmap-5e")] observation: &ObservationPipeline,
) -> Result<OperatorSnapshot, String> {
    #[cfg(feature = "roadmap-5e")]
    let mut snapshot = snapshot;
    #[cfg(feature = "roadmap-5e")]
    {
        snapshot.observation_appendix = match observation.try_operator_appendix_for_core(&snapshot)
        {
            ObservationAppendixRead::Ready(appendix) => appendix,
            ObservationAppendixRead::Delayed => {
                return published
                    .read()
                    .map(|snapshot| snapshot.clone())
                    .map_err(|_| "snapshot cache".to_owned());
            }
        };
    }
    publish_operator_cache(published, snapshot.clone());
    Ok(snapshot)
}

fn execute_operator_command(
    state: &Arc<Mutex<RuntimeState>>,
    command: OperatorCommand,
    projection: &OperatorProjection,
    evidence: &EvidencePipeline,
    #[cfg(feature = "roadmap-5e")] observation: &ObservationPipeline,
) -> Result<OperatorSnapshot, String> {
    if command == OperatorCommand::Apply {
        let plan = state
            .lock()
            .map_err(|_| "runtime lock".to_owned())
            .and_then(|state| prepare_apply(&state))?;
        let (accepted, previous_fingerprint) = plan.persist()?;
        let mut state = state.lock().map_err(|_| "runtime lock".to_owned())?;
        commit_apply(&mut state, accepted, previous_fingerprint, projection);
        return Ok(operator_snapshot::snapshot_with_evidence(
            &state,
            projection.snapshot(),
            projection.drops(),
            evidence.status(),
        ));
    }
    let mut state = state.lock().map_err(|_| "runtime lock".to_owned())?;
    execute(&mut state, command, projection)?;
    #[cfg(feature = "roadmap-5e")]
    if command == OperatorCommand::ToggleMarketData {
        observation.observe_capture(state.market_enabled);
    }
    Ok(operator_snapshot::snapshot_with_evidence(
        &state,
        projection.snapshot(),
        projection.drops(),
        evidence.status(),
    ))
}

pub(crate) fn now_us() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64
}

#[cfg(test)]
mod adversarial_integrity_spec;
#[cfg(test)]
mod extension_equivalence_spec;
#[cfg(test)]
mod live_schema3_spec;
#[cfg(test)]
#[path = "main_spec.rs"]
mod spec;
