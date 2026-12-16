use crate::{models::LauncherConfig, project_env};
use navigator_server::{Config, Service};
use serde::Serialize;
use std::{
    cell::RefCell,
    env, fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Once, OnceLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc;

pub const START_CANCELLED: &str = "启动已取消";
const POLL_INTERVAL: Duration = Duration::from_millis(40);
const SERVICE_START_TIMEOUT: Duration = Duration::from_secs(90);

pub fn prepare_environment() {
    // Called once on the main thread before Tauri creates its worker threads.
    let config = crate::config::load_config();
    project_env::initialize(&config);
    let settings = project_env::read_project_env(&config);
    let support = crate::config::application_support_dir();
    if let Ok(paths) = env::join_paths(bundled_tool_paths()) {
        env::set_var("COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS", paths);
    }
    env::set_var("COURSE_NAVIGATOR_EXTRACTOR_DIR", extractor_dir());
    // Never export the settings file wholesale to helper processes.
    for key in [
        "COURSE_NAVIGATOR_JS_RUNTIME",
        "COURSE_NAVIGATOR_WHISPER_BINARY",
        "COURSE_NAVIGATOR_WHISPER_MODEL_URL",
        "COURSE_NAVIGATOR_LLM_RETRY_ATTEMPTS",
        "COURSE_NAVIGATOR_LEARNING_BLOCK_WORKERS",
    ] {
        if env::var_os(key).is_none() {
            if let Some(v) = settings.get(key).filter(|s| !s.contains('\0')) {
                env::set_var(key, v);
            }
        }
    }
    let key = "COURSE_NAVIGATOR_MODEL_DIR";
    let dir = env::var(key)
        .ok()
        .or_else(|| settings.get(key).cloned())
        .filter(|s| !s.trim().is_empty() && !s.contains('\0'))
        .map(|p| {
            if p.starts_with("~/") || p.starts_with("~\\") {
                PathBuf::from(p)
            } else {
                Path::new(&config.project_root).join(p)
            }
        })
        .unwrap_or_else(|| support.join("models"));
    env::set_var(key, dir);
}

fn resource_dir() -> PathBuf {
    if cfg!(dev) {
        return Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
    }
    let exe = env::current_exe().expect("launcher path");
    let dir = exe.parent().expect("launcher directory");
    if cfg!(target_os = "macos") {
        dir.parent().expect("Contents").join("Resources")
    } else {
        dir.into()
    }
}

fn bundled_tool_paths() -> Vec<PathBuf> {
    let platform = platform_tool_dir();
    [
        resource_dir().join("runtime-tools").join(platform),
        crate::config::application_support_dir()
            .join("runtime-tools")
            .join(platform),
    ]
    .into_iter()
    .flat_map(|root| ["extractor", "quickjs", "ffmpeg", "asr"].map(|name| root.join(name)))
    .filter(|dir| dir.is_dir())
    .collect()
}

pub async fn change_extractor(rollback: bool) -> Result<String, String> {
    let config = crate::config::load_config();
    let text = crate::project_env::read_text(&config)?;
    let environment = navigator_core::settings::Environment::from_text(&text);
    navigator_server::extractor::change_version(&extractor_dir(), rollback, &environment)
        .await
        .map_err(|e| e.1.as_str().unwrap_or("视频提取器更新失败").into())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyStatus {
    pub name: String,
    pub available: bool,
    pub purpose: String,
}

pub fn check_dependencies() -> Vec<DependencyStatus> {
    let yt = navigator_server::extractor::Pin::new().is_ok_and(|pin| {
        let mut cmd = Command::new(&pin.path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.args(["--ignore-config", "--version"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    vec![
        DependencyStatus {
            name: "yt-dlp".into(),
            available: yt,
            purpose: "提取在线视频信息和字幕".into(),
        },
        DependencyStatus {
            name: "ffmpeg / ffprobe".into(),
            available: ["ffmpeg", "ffprobe"]
                .iter()
                .all(|n| navigator_server::tool(n).is_some()),
            purpose: "读取视频信息、抽取音频和处理媒体".into(),
        },
    ]
}

#[derive(Clone, Copy, PartialEq)]
enum Stop {
    Requested,
    Panic,
}

// Tokio catches task panics internally. Notify the owner even for a panic in
// a request or spawn_blocking, without ever formatting its payload.
thread_local! {
    static PANIC_SIGNAL: RefCell<Option<mpsc::UnboundedSender<Stop>>> = const { RefCell::new(None) };
}
fn monitor_panics(tx: mpsc::UnboundedSender<Stop>) {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let handled = PANIC_SIGNAL
                .try_with(|slot| {
                    if let Some(tx) = slot.borrow().as_ref() {
                        let _ = tx.send(Stop::Panic);
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
            if !handled {
                previous(info);
            }
        }));
    });
    PANIC_SIGNAL.with(|slot| slot.replace(Some(tx)));
}

type Failure = Arc<dyn Fn() + Send + Sync>;
struct Running {
    thread: JoinHandle<Result<(), String>>,
    signal: mpsc::UnboundedSender<Stop>,
    service: Arc<OnceLock<Service>>,
    failed: Arc<AtomicBool>,
}

pub struct ServiceState {
    service: Mutex<Option<Running>>,
    operation: Mutex<Option<Operation>>,
    cancel_start: AtomicBool,
    failure: OnceLock<Failure>,
}
/// A start or stop that is still running on a background thread.
#[derive(Clone, Debug)]
pub struct Operation {
    pub state: &'static str,
    pub message: String,
}

pub struct OperationGuard<'a> {
    state: &'a ServiceState,
}

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut operation) = self.state.operation.lock() {
            *operation = None;
        }
    }
}
impl ServiceState {
    pub fn new() -> Self {
        Self {
            service: Mutex::new(None),
            failure: OnceLock::new(),
            operation: Mutex::new(None),
            cancel_start: AtomicBool::new(false),
        }
    }

    /// Claims the single start/stop slot; None while another one runs.
    pub fn begin_operation(
        &self,
        state: &'static str,
        message: &str,
    ) -> Option<OperationGuard<'_>> {
        let mut operation = self.operation.lock().ok()?;
        if operation.is_some() {
            return None;
        }
        *operation = Some(Operation {
            state,
            message: message.to_string(),
        });
        if state == "starting" {
            self.cancel_start.store(false, Ordering::SeqCst);
        }
        Some(OperationGuard { state: self })
    }

    pub fn current_operation(&self) -> Option<Operation> {
        self.operation.lock().ok()?.clone()
    }

    pub fn set_operation_message(&self, message: &str) {
        if let Ok(mut operation) = self.operation.lock() {
            if let Some(operation) = operation.as_mut() {
                operation.message = message.to_string();
            }
        }
    }

    /// Asks a running start to abort; returns whether a start was running.
    pub fn request_start_cancel(&self) -> bool {
        let starting = self
            .current_operation()
            .is_some_and(|operation| operation.state == "starting");
        if starting {
            self.cancel_start.store(true, Ordering::SeqCst);
            self.set_operation_message("正在取消启动...");
        }
        starting
    }

    pub fn wait_for_idle(&self, timeout: Duration) -> bool {
        let started = Instant::now();
        while self.current_operation().is_some() {
            if started.elapsed() >= timeout {
                return false;
            }
            thread::sleep(POLL_INTERVAL);
        }
        true
    }

    fn start_cancelled(&self) -> bool {
        self.cancel_start.load(Ordering::SeqCst)
    }

    pub fn on_failure(&self, handler: impl Fn() + Send + Sync + 'static) {
        let _ = self.failure.set(Arc::new(handler));
    }
    pub fn has_live_service(&self) -> bool {
        self.service
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|s| !s.thread.is_finished())
    }
    pub fn service(&self) -> Option<Service> {
        let guard = self.service.lock().ok()?;
        let running = guard.as_ref()?;
        if running.failed.load(Ordering::Acquire) || running.thread.is_finished() {
            return None;
        }
        running.service.get().cloned()
    }
    pub fn ready(&self, config: &LauncherConfig) -> bool {
        self.service().is_some() && configured_services_listening(config)
    }
}

pub fn edit_settings<T>(
    state: Option<&ServiceState>,
    config: &LauncherConfig,
    section: navigator_core::settings::NativeSettingsEdit,
    edit: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _guard = match state {
        Some(s) => Some(
            s.begin_operation("saving", "正在保存设置...")
                .ok_or("服务正在启动或停止，请稍后重试。")?,
        ),
        None => None,
    };
    if let Some(service) = state.and_then(ServiceState::service) {
        service.edit_settings(section, edit)
    } else if service_may_be_running(state, config) {
        Err("服务没有响应，未能同步，请先停止服务。".into())
    } else {
        edit()
    }
}

fn run_service(
    listener: TcpListener,
    config: Config,
    published: Arc<OnceLock<Service>>,
    tx: mpsc::UnboundedSender<Stop>,
    mut rx: mpsc::UnboundedReceiver<Stop>,
) -> Result<(), String> {
    monitor_panics(tx.clone());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("course-service")
        .on_thread_start(move || monitor_panics(tx.clone()))
        .build()
        .map_err(|_| "无法创建服务运行时")?;
    let service = Service::open(config).map_err(|_| "无法打开课程库或读取设置")?;
    let _ = published.set(service.clone());
    runtime.block_on(async move {
        let socket = tokio::net::TcpListener::from_std(listener).map_err(|_| "无法监听网页端口")?;
        let (end, stopped) = tokio::sync::oneshot::channel();
        let server = service.serve(socket, async move {
            let _ = stopped.await;
        });
        tokio::pin!(server);
        let reason = tokio::select! {
            reason=rx.recv()=>reason,
            _=&mut server=>return Err("本地服务异常结束".into())
        };
        let _ = end.send(());
        // A slow client may hold a video response open indefinitely. Give
        // jobs their cancellation window, then drop this private runtime.
        if tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .is_err()
        {
            launcher_log("服务停止超时，关闭剩余连接");
        }
        if reason == Some(Stop::Panic) {
            Err("本地服务发生 panic，已隔离，请重新启动服务。".into())
        } else {
            Ok(())
        }
    })
}

pub fn start_project_services(
    state: &ServiceState,
    config: &LauncherConfig,
    listener: Option<TcpListener>,
    progress: &dyn Fn(&str),
) -> Result<(), String> {
    let dist = if cfg!(dev) {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/dist")
    } else {
        resource_dir().join("web")
    };
    let values = project_env::read_project_env(config);
    let options = Config {
        workspace: config.workspace_dir.clone().into(),
        data: project_env::data_dir(config, &values),
        env: Some(project_env::path(config)),
        dist: Some(dist),
        web_host: config.web_host.clone(),
        web_port: config.web_port,
        probe: Some(navigator_server::probe_duration),
    };
    start(state, config, options, listener, progress)
}

fn start(
    state: &ServiceState,
    config: &LauncherConfig,
    options: Config,
    listener: Option<TcpListener>,
    progress: &dyn Fn(&str),
) -> Result<(), String> {
    if state.ready(config) {
        return Ok(());
    }
    if state.has_live_service() {
        return Err("服务还在运行但没有响应；请先停止服务再启动。".into());
    }
    if !options
        .dist
        .as_ref()
        .is_some_and(|d| d.join("index.html").is_file())
    {
        return Err(
            "缺少网页文件。请重新安装 Course Navigator；从源码运行时先执行 npm run build。".into(),
        );
    }
    if state.start_cancelled() {
        return Err(START_CANCELLED.into());
    }
    let listener = match listener {
        Some(socket) => socket,
        None => TcpListener::bind((config.web_host.as_str(), config.web_port))
            .map_err(|e| format!("网页端口监听失败: {e}"))?,
    };
    listener
        .set_nonblocking(true)
        .map_err(|_| "无法初始化网页端口")?;
    progress("正在启动本地服务...");
    let (signal, rx) = mpsc::unbounded_channel();
    let tx = signal.clone();
    let service = Arc::new(OnceLock::new());
    let publish = service.clone();
    let failure = state.failure.get().cloned();
    let failed = Arc::new(AtomicBool::new(false));
    let failure_flag = failed.clone();
    let thread = thread::Builder::new()
        .name("course-owner".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_service(listener, options, publish, tx, rx)
            }))
            .unwrap_or_else(|_| Err("本地服务发生 panic，已隔离，请重新启动服务。".into()));
            if let Err(msg) = &result {
                failure_flag.store(true, Ordering::Release);
                launcher_log(msg);
                if let Some(handler) = failure {
                    handler();
                }
            }
            result
        })
        .map_err(|_| "无法启动服务线程")?;
    *state.service.lock().unwrap() = Some(Running {
        service,
        thread,
        signal,
        failed,
    });
    let started = Instant::now();
    let mut last_report = 0;
    loop {
        if state.start_cancelled() || started.elapsed() >= SERVICE_START_TIMEOUT {
            stop_configured_services(state, config)?;
            return Err(if state.start_cancelled() {
                START_CANCELLED
            } else {
                "服务启动超时"
            }
            .into());
        }
        if !state.has_live_service() {
            let stopped = state.service.lock().unwrap().take();
            if let Some(stopped) = stopped {
                stopped.thread.join().map_err(|_| "服务线程异常结束")??;
            }
            return Err("本地服务异常结束".into());
        }
        if state.ready(config) {
            return Ok(());
        }
        let seconds = started.elapsed().as_secs();
        if seconds >= last_report + 5 {
            progress(&format!("正在等待服务就绪（已等待 {seconds} 秒）..."));
            last_report = seconds;
        }
        thread::sleep(POLL_INTERVAL);
    }
}

pub fn stop_configured_services(
    state: &ServiceState,
    _config: &LauncherConfig,
) -> Result<bool, String> {
    let running = state.service.lock().map_err(|_| "服务状态锁失效")?.take();
    let Some(running) = running else {
        return Ok(false);
    };
    let _ = running.signal.send(Stop::Requested);
    running.thread.join().map_err(|_| "服务线程异常结束")??;
    Ok(true)
}
/// For destructive work (moving the Workspace, deleting cache files): a
/// service that is up but slow to answer its health check still counts.
pub fn service_may_be_running(state: Option<&ServiceState>, config: &LauncherConfig) -> bool {
    state.is_some_and(ServiceState::has_live_service) || any_configured_service_listening(config)
}

/// One local service on the web port serves both the pages and `/api`.
pub fn web_url(config: &LauncherConfig) -> String {
    format!("http://{}:{}", config.web_host, config.web_port)
}

pub fn api_url(config: &LauncherConfig) -> String {
    format!("{}/api", web_url(config))
}

pub fn configured_services_listening(config: &LauncherConfig) -> bool {
    course_api_ready(config) && course_web_ready(config)
}

pub fn any_configured_service_listening(config: &LauncherConfig) -> bool {
    endpoint_listening(&config.web_host, config.web_port)
}

pub fn resolve_available_ports(
    config: &LauncherConfig,
) -> Result<(LauncherConfig, Vec<String>, TcpListener), String> {
    let preferred = config.web_port;
    let addr = (config.web_host.as_str(), preferred)
        .to_socket_addrs()
        .map_err(|_| "网页地址无效")?
        .next()
        .ok_or("网页地址无效")?;
    let mut next = config.clone();
    let mut messages = Vec::new();
    // Keep the selected listener until it is handed to Axum.
    for port in std::iter::once(preferred)
        .chain(preferred.saturating_add(1).max(1024)..=u16::MAX)
        .chain(1024..preferred)
    {
        match TcpListener::bind((addr.ip(), port)) {
            Ok(listener) => {
                next.web_port = listener
                    .local_addr()
                    .map_err(|_| "无法读取网页端口")?
                    .port();
                if next.web_port != preferred {
                    messages.push(format!(
                        "网页端口 {preferred} 被占用，已改用 {}",
                        next.web_port
                    ));
                }
                return Ok((next, messages, listener));
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                continue
            }
            Err(e) => return Err(format!("网页端口监听失败: {e}")),
        }
    }
    Err("没有可用的网页端口".into())
}

fn extractor_dir() -> PathBuf {
    crate::config::application_support_dir()
        .join("extractors")
        .join(platform_tool_dir())
}

pub fn logs_dir() -> PathBuf {
    #[cfg(test)]
    return env::temp_dir().join("course-launcher-test-logs");
    #[cfg(not(test))]
    crate::config::application_support_dir().join("logs")
}

fn log_path(name: &str) -> PathBuf {
    logs_dir().join(format!("{name}.log"))
}

const LAUNCHER_LOG: &str = "launcher";
const LAUNCHER_LOG_MAX_BYTES: u64 = 1024 * 1024;

/// Appends one timestamped line to `launcher.log`, so a start that hangs or
/// fails on a user's machine shows which step it reached and when. Logging
/// never stops the launcher.
pub fn launcher_log(message: &str) {
    static LOG_LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOG_LOCK.lock();
    let dir = logs_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = log_path(LAUNCHER_LOG);
    if fs::metadata(&path).is_ok_and(|metadata| metadata.len() > LAUNCHER_LOG_MAX_BYTES) {
        let _ = fs::rename(&path, dir.join(format!("{LAUNCHER_LOG}.previous.log")));
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(
            file,
            "{} {}",
            utc_timestamp(SystemTime::now()),
            message.trim_end().replace('\n', " | ")
        );
    }
}

/// UTC time as `2026-11-20 03:04:05Z`; the launcher carries no time-zone data.
fn utc_timestamp(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    let rest = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}
fn platform_tool_dir() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "darwin-arm64"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "darwin-x64"
    } else {
        "unix"
    }
}

pub fn endpoint_listening(host: &str, port: u16) -> bool {
    // Connecting to a wildcard address fails on Windows; a service bound there
    // also answers on loopback.
    let Ok(addresses) = (service_connect_host(host), port).to_socket_addrs() else {
        return false;
    };
    addresses
        .into_iter()
        .any(|address| TcpStream::connect_timeout(&address, Duration::from_millis(180)).is_ok())
}

fn course_api_ready(config: &LauncherConfig) -> bool {
    http_get(&config.web_host, config.web_port, "/api/health").is_some_and(|response| {
        http_response_ok(&response)
            && (response.contains("\"name\":\"Course Navigator\"")
                || response.contains("\"name\": \"Course Navigator\""))
    })
}

fn course_web_ready(config: &LauncherConfig) -> bool {
    http_get(&config.web_host, config.web_port, "/").is_some_and(|response| {
        http_response_ok(&response) && response.contains("<title>Course Navigator</title>")
    })
}

fn http_response_ok(response: &str) -> bool {
    response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200")
}

/// A wildcard bind address accepts connections but cannot be connected to.
fn service_connect_host(host: &str) -> &str {
    match host.trim() {
        "" | "0.0.0.0" | "::" | "[::]" => "127.0.0.1",
        host => host,
    }
}
fn http_get(host: &str, port: u16, path: &str) -> Option<String> {
    let host = service_connect_host(host);
    let address = (host, port).to_socket_addrs().ok()?.next()?;
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(220)).ok()?;
    // A closed port fails at connect; a live dev server can take over half a
    // second to answer its first requests, which must not read as "down".
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(600)));
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;
    Some(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LauncherConfig;
    use std::net::TcpListener;

    fn config() -> LauncherConfig {
        LauncherConfig {
            project_root: "/repo".into(),
            api_host: "127.0.0.1".into(),
            api_port: 8100,
            web_host: "127.0.0.1".into(),
            web_port: 5188,
            workspace_dir: "/repo/course-navigator-workspace".into(),
            open_browser_on_start: true,
        }
    }

    fn unused_local_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind unused local port");
        listener
            .local_addr()
            .expect("read unused local port")
            .port()
    }

    #[test]
    fn an_unresponsive_service_still_counts_as_running_for_destructive_work() {
        // Accepts connections but never answers, like a busy or stuck service.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind web port");
        let mut config = config();
        config.web_port = listener.local_addr().expect("web addr").port();

        assert!(!configured_services_listening(&config));
        assert!(service_may_be_running(None, &config));
        assert!(crate::asr_cache::cleanup(None, &config).is_err());

        drop(listener);
        assert!(!service_may_be_running(Some(&ServiceState::new()), &config));
    }

    #[test]
    fn a_silent_service_on_a_wildcard_address_blocks_cleanup_and_model_save() {
        let listener = TcpListener::bind("0.0.0.0:0").expect("bind wildcard web port");
        let (root, audio) = project_with_cached_audio("wildcard");

        let mut config = config();
        config.project_root = root.to_string_lossy().to_string();
        config.web_host = "0.0.0.0".into();
        config.web_port = listener.local_addr().expect("web addr").port();

        assert!(endpoint_listening(&config.web_host, config.web_port));
        assert!(!configured_services_listening(&config));
        assert!(service_may_be_running(None, &config));
        let error = crate::asr_cache::cleanup(None, &config).expect_err("cleanup refused");
        assert!(error.contains("服务没有响应"), "{error}");
        assert_eq!(std::fs::read(&audio).expect("cached audio kept"), b"audio");
        let error = crate::model_config::set_online_asr_provider(None, &config, "openai")
            .expect_err("save reports the unsynced service");
        assert!(error.contains("服务没有响应"), "{error}");

        drop(listener);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pages_and_api_share_the_web_origin() {
        assert_eq!(web_url(&config()), "http://127.0.0.1:5188");
        assert_eq!(api_url(&config()), "http://127.0.0.1:5188/api");
    }

    #[test]
    fn only_one_operation_owns_the_slot_and_only_start_can_be_cancelled() {
        let operations = ["starting", "stopping", "migrating"];
        for first in operations {
            for next in operations {
                let state = ServiceState::new();
                let guard = state
                    .begin_operation(first, first)
                    .expect("first operation");
                assert!(state.begin_operation(next, next).is_none());
                assert_eq!(state.current_operation().map(|op| op.state), Some(first));
                assert_eq!(state.request_start_cancel(), first == "starting");
                assert_eq!(state.start_cancelled(), first == "starting");
                drop(guard);
                assert!(state.current_operation().is_none());
                let _guard = state.begin_operation(next, next).expect("slot released");
                if next == "starting" {
                    assert!(!state.start_cancelled());
                }
            }
        }
    }

    #[test]
    fn stop_request_cancels_only_a_running_start() {
        let state = ServiceState::new();
        assert!(!state.request_start_cancel());
        assert!(!state.start_cancelled());

        let guard = state.begin_operation("starting", "正在启动");
        assert!(state.request_start_cancel());
        assert!(state.start_cancelled());
        assert_eq!(
            state.current_operation().map(|op| op.message),
            Some("正在取消启动...".to_string())
        );
        drop(guard);

        // A new start clears the previous cancellation.
        let _guard = state.begin_operation("starting", "正在启动");
        assert!(!state.start_cancelled());
    }
    #[test]
    fn waiting_for_idle_reports_a_stuck_operation() {
        let state = ServiceState::new();
        assert!(state.wait_for_idle(Duration::from_millis(10)));
        let _guard = state.begin_operation("starting", "正在启动");
        assert!(!state.wait_for_idle(Duration::from_millis(10)));
    }

    #[test]
    fn launcher_log_times_are_utc_calendar_dates() {
        let at = |seconds: u64| utc_timestamp(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), "1970-01-01 00:00:00Z");
        assert_eq!(at(951_868_799), "2000-02-29 23:59:59Z");
        assert_eq!(at(1_795_143_845), "2026-11-20 03:04:05Z");
    }
    #[test]
    fn endpoint_listening_detects_open_local_port() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test listener");
        let port = listener.local_addr().expect("read listener address").port();

        assert!(endpoint_listening("127.0.0.1", port));
    }

    #[test]
    fn resolve_available_ports_keeps_free_config_unchanged() {
        let mut config = config();
        config.api_port = unused_local_port();
        config.web_port = unused_local_port();

        let (resolved, messages, _socket) = resolve_available_ports(&config).unwrap();

        assert_eq!(resolved, config);
        assert!(messages.is_empty());
    }

    #[test]
    fn resolve_available_ports_moves_away_from_unrelated_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test listener");
        let occupied_port = listener.local_addr().expect("read listener address").port();
        let mut config = config();
        config.web_port = occupied_port;

        let (resolved, messages, _socket) = resolve_available_ports(&config).unwrap();

        assert_ne!(resolved.web_port, occupied_port);
        assert_eq!(_socket.local_addr().unwrap().port(), resolved.web_port);
        assert!(TcpListener::bind(("127.0.0.1", resolved.web_port)).is_err());
        assert!(endpoint_listening("127.0.0.1", occupied_port));
        assert_eq!(resolved.api_port, config.api_port);
        assert!(messages
            .iter()
            .any(|message| message.contains(&format!("网页端口 {occupied_port} 被占用"))));
    }

    #[test]
    fn resolve_available_ports_ignores_the_unused_api_port() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test listener");
        let mut config = config();
        config.api_port = listener.local_addr().expect("read listener address").port();
        config.web_port = unused_local_port();

        let (resolved, messages, _socket) = resolve_available_ports(&config).unwrap();

        assert_eq!(resolved, config);
        assert!(messages.is_empty());
    }

    #[test]
    fn dependency_labels_describe_tool_purpose_without_install_copy() {
        let dependencies = check_dependencies();
        let media = dependencies
            .iter()
            .find(|dependency| dependency.name == "ffmpeg / ffprobe")
            .expect("media dependency row");
        let ytdlp = dependencies
            .iter()
            .find(|dependency| dependency.name == "yt-dlp")
            .expect("yt-dlp dependency row");

        assert!(!media.purpose.contains("稍后安装"));
        assert!(!media.purpose.contains("版本"));
        assert!(!media.purpose.contains("内置"));
        assert!(media.purpose.contains("读取视频信息"));
        assert!(ytdlp.purpose.contains("提取在线视频"));
        assert!(dependencies
            .iter()
            .all(|dependency| !dependency.purpose.contains("启动")));
        assert!(dependencies
            .iter()
            .all(|dependency| !dependency.purpose.contains("准备")));
        assert!(dependencies
            .iter()
            .all(|dependency| dependency.name != "node" && dependency.name != "npm"));
    }
    #[test]
    fn embedded_service_reuses_restarts_and_contains_panics() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("index.html"), "<title>Course Navigator</title>").unwrap();
        let mut c = config();
        c.web_port = unused_local_port();
        c.project_root = root.display().to_string();
        let state = ServiceState::new();
        let options = || Config {
            workspace: root.join("library"),
            data: root.join("data"),
            env: Some(root.join(".env")),
            dist: Some(root.into()),
            web_host: c.web_host.clone(),
            web_port: c.web_port,
            probe: None,
        };
        let begin = || start(&state, &c, options(), None, &|_| {});
        begin().unwrap();
        let other = ServiceState::new();
        assert!(start(&other, &c, options(), None, &|_| {}).is_err());
        assert!(!stop_configured_services(&other, &c).unwrap());
        begin().unwrap();
        assert!(state.ready(&c));
        crate::asr_cache::set_auto_cleanup(Some(&state), &c, false).unwrap();
        assert!(http_get(&c.web_host, c.web_port, "/api/settings/asr-cache")
            .unwrap()
            .contains("\"auto_cleanup_enabled\":false"));
        assert!(stop_configured_services(&state, &c).unwrap());
        assert!(!any_configured_service_listening(&c));
        // A panic in the owner's initialization must not poison launcher state.
        let mut bad = options();
        let mut record = serde_json::json!({"id":"bad","title":"Test","created_at":"2025-01-01T00:00:00Z","local_video_path":"downloads/bad.mp4","video_source_type":"workspace"});
        record["source_url"] = serde_json::json!("local-video://bad");
        let item = root.join("library/items/bad.json");
        fs::write(&item, record.to_string()).unwrap();
        fs::create_dir_all(root.join("library/downloads")).unwrap();
        fs::write(root.join("library/downloads/bad.mp4"), b"video").unwrap();
        bad.probe = Some(|_, _| panic!("fixture"));
        let err = start(&state, &c, bad, None, &|_| {}).unwrap_err();
        assert!(err.contains("panic"));
        assert!(!state.has_live_service());
        begin().unwrap();
        assert!(state.ready(&c));
        stop_configured_services(&state, &c).unwrap();
    }

    #[test]
    fn embedded_model_save_keeps_live_search_and_cache_settings() {
        use navigator_core::settings::NativeSettingsEdit;

        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("index.html"),
            "<title>Course Navigator</title>",
        )
        .unwrap();
        let env = dir.path().join("fixture.env");
        let mut c = config();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        c.web_port = listener.local_addr().unwrap().port();
        c.project_root = dir.path().display().to_string();
        std::fs::write(
            &env,
            "COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT=3\nCOURSE_NAVIGATOR_LLM_MODEL=before\n",
        )
        .unwrap();
        let state = ServiceState::new();
        start(
            &state,
            &c,
            Config {
                workspace: dir.path().join("library"),
                data: dir.path().join("data"),
                env: Some(env.clone()),
                dist: Some(dir.path().into()),
                web_host: c.web_host.clone(),
                web_port: c.web_port,
                probe: None,
            },
            Some(listener),
            &|_| {},
        )
        .unwrap();
        let read = |path: &str| -> serde_json::Value {
            let response = http_get(&c.web_host, c.web_port, path).unwrap();
            let (headers, body) = response.split_once("\r\n\r\n").unwrap();
            assert!(headers.starts_with("HTTP/1.1 200"));
            serde_json::from_str(body).unwrap()
        };
        let search = read("/api/settings/asr-search");
        let before = read("/api/settings/asr-cache");

        edit_settings(Some(&state), &c, NativeSettingsEdit::ModelAndOnlineAsr, || {
            std::fs::write(
                &env,
                "COURSE_NAVIGATOR_LLM_MODEL=after\nCOURSE_NAVIGATOR_LLM_BASE_URL=https://fixture.invalid\n\
                 COURSE_NAVIGATOR_ONLINE_ASR_PROVIDER=groq\nCOURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT=9\n",
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();

        assert_eq!(read("/api/settings/model")["profiles"][0]["model"], "after");
        assert_eq!(read("/api/settings/online-asr")["provider"], "groq");
        assert_eq!(read("/api/settings/asr-search"), search);
        assert_eq!(read("/api/settings/asr-cache"), before);
        stop_configured_services(&state, &c).unwrap();
    }

    /// A project with one model profile and one cached audio file.
    fn project_with_cached_audio(label: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let root = temp_project_dir(label);
        std::fs::write(
            root.join(".env"),
            r#"COURSE_NAVIGATOR_MODEL_PROFILES="[{\"id\":\"default\",\"name\":\"Test\",\"provider_type\":\"openai\",\"base_url\":\"https://api.example.com/v1\",\"model\":\"test\",\"api_key\":\"sk-test\"}]"
"#,
        )
        .expect("write project env");
        let audio = root.join(".course-navigator/subtitles/item/audio.mp3");
        std::fs::create_dir_all(audio.parent().expect("audio dir")).expect("create cache dir");
        std::fs::write(&audio, b"audio").expect("write cached audio");
        (root, audio)
    }

    fn temp_project_dir(label: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "course-navigator-runtime-{label}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).expect("temp project");
        root
    }
}
