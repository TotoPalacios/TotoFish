use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context, Result};
use shakmaty::{CastlingMode, Color, Position};

use crate::chess_util::{parse_fen, pv_to_san, terminal_white_score, uci_to_san};
use crate::config::EngineSettings;
use crate::engine::installer::{apply_no_window, detect_stockfish};
use crate::models::{DeepDiveSnapshot, EngineLine, SparringMoveResult};

#[derive(Debug, Clone)]
pub struct BatchJob {
    pub key: String,
    pub fen: String,
    pub depth: u32,
    pub multipv: usize,
    pub node_limit: Option<u64>,
}

pub fn split_engine_cmd(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let chars = cmd.trim().chars().peekable();

    for ch in chars {
        match in_quote {
            Some(q) => {
                if ch == q {
                    in_quote = None;
                } else {
                    cur.push(ch);
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    in_quote = Some(ch);
                } else if ch.is_whitespace() {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                } else {
                    cur.push(ch);
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub struct UciProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    pub name: String,
    pub options: HashMap<String, ()>,
}

impl UciProcess {
    pub fn spawn(argv: &[String], threads: Option<usize>, hash_mb: Option<usize>, syzygy: Option<&str>) -> Result<Self> {
        if argv.is_empty() {
            return Err(anyhow!("Engine command is empty"));
        }
        let mut cmd = Command::new(&argv[0]);
        if argv.len() > 1 {
            cmd.args(&argv[1..]);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        apply_no_window(&mut cmd);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn UCI engine '{}'", argv[0]))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("Failed to open engine stdin"))?;
        let stdout = BufReader::new(
            child
                .stdout
                .take()
                .ok_or_else(|| anyhow!("Failed to open engine stdout"))?,
        );

        let mut proc = Self {
            child,
            stdin,
            stdout,
            name: argv[0].clone(),
            options: HashMap::new(),
        };
        proc.handshake()?;
        if let Some(t) = threads {
            if proc.options.contains_key("Threads") {
                proc.set_option("Threads", &t.max(1).to_string())?;
            }
        }
        if let Some(h) = hash_mb {
            if proc.options.contains_key("Hash") {
                proc.set_option("Hash", &h.max(16).to_string())?;
            }
        }
        if let Some(s) = syzygy.map(str::trim).filter(|s| !s.is_empty()) {
            if proc.options.contains_key("SyzygyPath") {
                proc.set_option("SyzygyPath", s)?;
            }
        }
        proc.wait_ready()?;
        Ok(proc)
    }

    fn send(&mut self, line: &str) -> Result<()> {
        self.stdin.write_all(line.as_bytes())?;
        self.stdin.write_all(b"\n")?;
        self.stdin.flush()?;
        Ok(())
    }

    fn read_line(&mut self, buf: &mut String) -> Result<usize> {
        buf.clear();
        Ok(self.stdout.read_line(buf)?)
    }

    fn handshake(&mut self) -> Result<()> {
        self.send("uci")?;
        let mut buf = String::new();
        loop {
            if self.read_line(&mut buf)? == 0 {
                return Err(anyhow!("UCI engine closed unexpectedly during handshake"));
            }
            let line = buf.trim();
            if let Some(rest) = line.strip_prefix("id name ") {
                self.name = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("option name ") {
                let opt_name = rest
                    .split(" type ")
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !opt_name.is_empty() {
                    self.options.insert(opt_name, ());
                }
            } else if line == "uciok" {
                return Ok(());
            }
        }
    }

    pub fn set_option(&mut self, name: &str, value: &str) -> Result<()> {
        self.send(&format!("setoption name {} value {}", name, value))
    }

    pub fn wait_ready(&mut self) -> Result<()> {
        self.send("isready")?;
        let mut buf = String::new();
        loop {
            if self.read_line(&mut buf)? == 0 {
                return Err(anyhow!("UCI engine closed while waiting for readyok"));
            }
            if buf.trim() == "readyok" {
                return Ok(());
            }
        }
    }

    pub fn analyze(
        &mut self,
        fen: &str,
        depth: Option<u32>,
        node_limit: Option<u64>,
        multipv: usize,
        stop: Option<&AtomicBool>,
        mut on_snapshot: Option<&mut dyn FnMut(DeepDiveSnapshot)>,
    ) -> Result<Vec<EngineLine>> {
        let pos = parse_fen(fen)?;
        if pos.is_game_over() {
            let (cp, mate) = terminal_white_score(&pos);
            return Ok(vec![EngineLine {
                multipv: 1,
                cp,
                mate,
                depth: 0,
                seldepth: 0,
                nodes: 0,
                nps: 0,
                pv: Vec::new(),
                san_pv: Vec::new(),
            }]);
        }

        let legal_count = pos.legal_moves().len();
        let eff_mpv = multipv.clamp(1, legal_count.max(1));
        if self.options.contains_key("MultiPV") {
            self.set_option("MultiPV", &eff_mpv.to_string())?;
        }
        self.send(&format!("position fen {}", fen))?;

        let go_cmd = match (depth, node_limit) {
            (Some(d), Some(n)) => format!("go depth {} nodes {}", d, n),
            (Some(d), None) => format!("go depth {}", d),
            (None, Some(n)) => format!("go nodes {}", n),
            (None, None) => "go infinite".to_string(),
        };
        self.send(&go_cmd)?;

        let is_white_turn = pos.turn() == Color::White;
        let started = Instant::now();
        let mut last_emit = Instant::now();
        let mut by_mpv: BTreeMap<u32, EngineLine> = BTreeMap::new();
        let mut sent_stop = false;
        let mut buf = String::new();

        loop {
            if !sent_stop && stop.map(|s| s.load(Ordering::Relaxed)).unwrap_or(false) {
                let _ = self.send("stop");
                sent_stop = true;
            }
            if self.read_line(&mut buf)? == 0 {
                break;
            }
            let line = buf.trim();
            if line.starts_with("bestmove ") {
                break;
            }
            if let Some(parsed) = parse_info_line(line, fen, is_white_turn) {
                by_mpv.insert(parsed.multipv, parsed);
                if let Some(cb) = on_snapshot.as_mut() {
                    if last_emit.elapsed().as_millis() >= 100 {
                        let ordered: Vec<EngineLine> = by_mpv.values().cloned().collect();
                        if !ordered.is_empty() && ordered[0].depth > 0 {
                            let snap = build_snapshot(fen, &self.name, ordered, started.elapsed().as_millis() as u64);
                            cb(snap);
                            last_emit = Instant::now();
                        }
                    }
                }
            }
        }

        let ordered: Vec<EngineLine> = by_mpv.values().cloned().collect();
        if let Some(cb) = on_snapshot {
            if !ordered.is_empty() {
                let snap = build_snapshot(fen, &self.name, ordered.clone(), started.elapsed().as_millis() as u64);
                cb(snap);
            }
        }
        Ok(ordered)
    }

    pub fn play_move(&mut self, fen: &str, movetime_ms: u64) -> Result<Option<String>> {
        self.send(&format!("position fen {}", fen))?;
        self.send(&format!("go movetime {}", movetime_ms.max(80)))?;
        let mut buf = String::new();
        loop {
            if self.read_line(&mut buf)? == 0 {
                return Err(anyhow!("Sparring engine exited unexpectedly"));
            }
            let line = buf.trim();
            if let Some(rest) = line.strip_prefix("bestmove ") {
                let token = rest.split_whitespace().next().unwrap_or("");
                if token.is_empty() || token == "(none)" || token == "0000" {
                    return Ok(None);
                }
                return Ok(Some(token.to_string()));
            }
        }
    }

    pub fn quit(mut self) {
        let _ = self.send("quit");
        let _ = self.child.wait();
    }
}

impl Drop for UciProcess {
    fn drop(&mut self) {
        let _ = self.stdin.write_all(b"quit\n");
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn build_snapshot(fen: &str, engine_name: &str, lines: Vec<EngineLine>, time_ms: u64) -> DeepDiveSnapshot {
    let depth = lines.iter().map(|l| l.depth).max().unwrap_or(0);
    let nodes = lines.iter().map(|l| l.nodes).max().unwrap_or(0);
    let nps = lines.iter().map(|l| l.nps).max().unwrap_or(0);
    DeepDiveSnapshot {
        fen: fen.to_string(),
        engine_name: engine_name.to_string(),
        depth,
        nodes,
        nps,
        time_ms,
        lines,
        cached: false,
    }
}

pub fn parse_info_line(line: &str, fen: &str, is_white_turn: bool) -> Option<EngineLine> {
    if !line.starts_with("info ") || !line.contains(" pv ") {
        return None;
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut i = 1;
    let mut depth = 0u32;
    let mut seldepth = 0u32;
    let mut multipv = 1u32;
    let mut nodes = 0u64;
    let mut nps = 0u64;
    let mut cp: Option<i32> = None;
    let mut mate: Option<i32> = None;
    let mut pv: Vec<String> = Vec::new();
    let mut is_bound = false;

    while i < tokens.len() {
        match tokens[i] {
            "depth" if i + 1 < tokens.len() => {
                depth = tokens[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            "seldepth" if i + 1 < tokens.len() => {
                seldepth = tokens[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            "multipv" if i + 1 < tokens.len() => {
                multipv = tokens[i + 1].parse().unwrap_or(1);
                i += 2;
            }
            "nodes" if i + 1 < tokens.len() => {
                nodes = tokens[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            "nps" if i + 1 < tokens.len() => {
                nps = tokens[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            "score" if i + 2 < tokens.len() => {
                let kind = tokens[i + 1];
                let val: i32 = tokens[i + 2].parse().unwrap_or(0);
                let white_val = if is_white_turn { val } else { -val };
                match kind {
                    "cp" => {
                        cp = Some(white_val);
                        mate = None;
                    }
                    "mate" => {
                        mate = Some(white_val);
                        cp = None;
                    }
                    _ => {}
                }
                i += 3;
                if i < tokens.len() && matches!(tokens[i], "lowerbound" | "upperbound") {
                    is_bound = true;
                    i += 1;
                }
            }
            "pv" => {
                pv = tokens[i + 1..]
                    .iter()
                    .take(10)
                    .map(|s| (*s).to_string())
                    .collect();
                break;
            }
            _ => {
                i += 1;
            }
        }
    }

    if is_bound || pv.is_empty() || (cp.is_none() && mate.is_none()) {
        return None;
    }
    let san_pv = pv_to_san(fen, &pv, 10);
    Some(EngineLine {
        multipv,
        cp,
        mate,
        depth,
        seldepth,
        nodes,
        nps,
        pv,
        san_pv,
    })
}

struct InnerState {
    settings: EngineSettings,
    binary_path: Option<PathBuf>,
    engine_name: String,
    pool: Vec<UciProcess>,
    deep_engine: Option<UciProcess>,
    review_engine: Option<UciProcess>,
    sparring_engine: Option<UciProcess>,
    sparring_cmd_key: String,
}

#[derive(Clone)]
pub struct StockfishService {
    bin_dir: PathBuf,
    state: Arc<Mutex<InnerState>>,
    pool_exec_lock: Arc<Mutex<()>>,
    deep_lock: Arc<Mutex<()>>,
    review_single_lock: Arc<Mutex<()>>,
    sparring_lock: Arc<Mutex<()>>,
    closed: Arc<AtomicBool>,
}

impl StockfishService {
    pub fn new(settings: EngineSettings, bin_dir: PathBuf) -> Self {
        let binary_path = detect_stockfish(settings.stockfish_path.as_deref(), Some(&bin_dir));
        let engine_name = binary_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        Self {
            bin_dir,
            state: Arc::new(Mutex::new(InnerState {
                settings,
                binary_path,
                engine_name,
                pool: Vec::new(),
                deep_engine: None,
                review_engine: None,
                sparring_engine: None,
                sparring_cmd_key: String::new(),
            })),
            pool_exec_lock: Arc::new(Mutex::new(())),
            deep_lock: Arc::new(Mutex::new(())),
            review_single_lock: Arc::new(Mutex::new(())),
            sparring_lock: Arc::new(Mutex::new(())),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn binary_path(&self) -> Option<PathBuf> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).binary_path.clone()
    }

    pub fn engine_name(&self) -> String {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !st.engine_name.is_empty() {
            st.engine_name.clone()
        } else {
            "Stockfish".to_string()
        }
    }

    pub fn review_workers(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .review_workers
            .max(1)
    }

    pub fn reconfigure(&self, settings: EngineSettings) {
        self.close();
        let binary_path = detect_stockfish(settings.stockfish_path.as_deref(), Some(&self.bin_dir));
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.settings = settings;
        st.binary_path = binary_path;
        self.closed.store(false, Ordering::SeqCst);
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for proc in st.pool.drain(..) {
            proc.quit();
        }
        if let Some(p) = st.deep_engine.take() {
            p.quit();
        }
        if let Some(p) = st.review_engine.take() {
            p.quit();
        }
        if let Some(p) = st.sparring_engine.take() {
            p.quit();
        }
        st.sparring_cmd_key.clear();
    }

    fn spawn_configured(&self, threads: Option<usize>, hash_mb: Option<usize>) -> Result<UciProcess> {
        let (binary, def_threads, def_hash, syzygy) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.binary_path.is_none() {
                st.binary_path = detect_stockfish(st.settings.stockfish_path.as_deref(), Some(&self.bin_dir));
            }
            (
                st.binary_path.clone(),
                st.settings.threads,
                st.settings.hash_mb,
                st.settings.syzygy_path.clone(),
            )
        };
        let bin = binary.ok_or_else(|| anyhow!("Stockfish binary not found. Install it in Settings."))?;
        let argv = vec![bin.to_string_lossy().to_string()];
        let proc = UciProcess::spawn(
            &argv,
            Some(threads.unwrap_or(def_threads)),
            Some(hash_mb.unwrap_or(def_hash)),
            syzygy.as_deref(),
        )?;
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.engine_name = proc.name.clone();
        Ok(proc)
    }

    pub fn warm_pool_async(&self) {
        if self.closed.load(Ordering::SeqCst) || self.binary_path().is_none() {
            return;
        }
        let svc = self.clone();
        std::thread::spawn(move || {
            let _ = svc.ensure_pool(svc.review_workers());
        });
    }

    pub fn ensure_pool(&self, target: usize) -> Result<usize> {
        let desired = target.clamp(1, self.review_workers());
        let missing = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.closed.load(Ordering::SeqCst) {
                return Err(anyhow!("StockfishService is closed"));
            }
            desired.saturating_sub(st.pool.len())
        };
        if missing == 0 {
            return Ok(desired);
        }

        // spawn missing workers in parallel so cold startup finishes quickly
        let mut handles = Vec::with_capacity(missing);
        for _ in 0..missing {
            let svc = self.clone();
            handles.push(std::thread::spawn(move || svc.spawn_configured(Some(1), Some(64))));
        }
        let mut created = Vec::new();
        for h in handles {
            if let Ok(Ok(p)) = h.join() {
                created.push(p);
            }
        }
        if created.is_empty() {
            return Err(anyhow!("Failed to start Stockfish review workers"));
        }

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.closed.load(Ordering::SeqCst) {
            for p in created {
                p.quit();
            }
            return Err(anyhow!("StockfishService is closed"));
        }
        st.pool.extend(created);
        Ok(st.pool.len().min(desired))
    }

    pub fn analyze_position(
        &self,
        fen: &str,
        depth: u32,
        multipv: usize,
        node_limit: Option<u64>,
    ) -> Result<Vec<EngineLine>> {
        let _guard = self.review_single_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut eng = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.review_engine.take()
        };
        if eng.is_none() {
            eng = Some(self.spawn_configured(None, None)?);
        }
        let mut proc = eng.unwrap();
        let res = proc.analyze(fen, Some(depth), node_limit, multipv, None, None);
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.review_engine = Some(proc);
        res
    }

    pub fn analyze_batch(
        &self,
        batches: Vec<Vec<BatchJob>>,
        cancel: Option<&AtomicBool>,
        on_item: Option<&(dyn Fn(&str, &[EngineLine]) + Sync)>,
    ) -> Result<HashMap<String, Vec<EngineLine>>> {
        let non_empty: Vec<Vec<BatchJob>> = batches.into_iter().filter(|b| !b.is_empty()).collect();
        if non_empty.is_empty() {
            return Ok(HashMap::new());
        }

        let _exec = self.pool_exec_lock.lock().unwrap_or_else(|e| e.into_inner());
        let active_count = self.ensure_pool(non_empty.len().min(self.review_workers()))?;

        // temporarily take workers out of the pool so each thread owns its engine exclusively
        let workers: Vec<UciProcess> = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let take_n = active_count.min(st.pool.len());
            st.pool.drain(..take_n).collect()
        };
        if workers.is_empty() {
            return Err(anyhow!("No Stockfish workers available"));
        }

        let queue = Arc::new(Mutex::new(VecDeque::from(non_empty)));
        let results: Arc<Mutex<HashMap<String, Vec<EngineLine>>>> = Arc::new(Mutex::new(HashMap::new()));
        let first_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let returned_workers: Arc<Mutex<Vec<UciProcess>>> = Arc::new(Mutex::new(Vec::with_capacity(workers.len())));

        std::thread::scope(|scope| {
            for mut worker in workers {
                let q = Arc::clone(&queue);
                let res_map = Arc::clone(&results);
                let err_slot = Arc::clone(&first_err);
                let ret_w = Arc::clone(&returned_workers);
                scope.spawn(move || {
                    loop {
                        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                            break;
                        }
                        let batch_opt = { q.lock().unwrap_or_else(|e| e.into_inner()).pop_front() };
                        let Some(batch) = batch_opt else {
                            break;
                        };
                        for job in batch {
                            if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                                break;
                            }
                            match worker.analyze(&job.fen, Some(job.depth), job.node_limit, job.multipv, cancel, None) {
                                Ok(lines) => {
                                    if let Some(cb) = on_item {
                                        cb(&job.key, &lines);
                                    }
                                    res_map
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .insert(job.key, lines);
                                }
                                Err(err) => {
                                    let mut slot = err_slot.lock().unwrap_or_else(|e| e.into_inner());
                                    if slot.is_none() {
                                        *slot = Some(err.to_string());
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    ret_w.lock().unwrap_or_else(|e| e.into_inner()).push(worker);
                });
            }
        });

        let back = std::mem::take(&mut *returned_workers.lock().unwrap_or_else(|e| e.into_inner()));
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.closed.load(Ordering::SeqCst) {
                for w in back {
                    w.quit();
                }
            } else {
                st.pool.extend(back);
            }
        }

        if let Some(msg) = first_err.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Err(anyhow!(msg));
        }

        let map = std::mem::take(&mut *results.lock().unwrap_or_else(|e| e.into_inner()));
        Ok(map)
    }

    pub fn stream_deep_dive(
        &self,
        fen: &str,
        depth: Option<u32>,
        multipv: usize,
        stop: &AtomicBool,
        mut on_update: impl FnMut(DeepDiveSnapshot),
    ) -> Result<DeepDiveSnapshot> {
        let _guard = self.deep_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut eng = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.deep_engine.take()
        };
        if eng.is_none() {
            eng = Some(self.spawn_configured(None, None)?);
        }
        let mut proc = eng.unwrap();
        let started = Instant::now();
        let lines_res = proc.analyze(fen, depth, None, multipv, Some(stop), Some(&mut on_update));
        let eng_name = proc.name.clone();
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.closed.load(Ordering::SeqCst) {
                proc.quit();
            } else {
                st.deep_engine = Some(proc);
            }
        }
        let lines = lines_res?;
        Ok(build_snapshot(
            fen,
            &eng_name,
            lines,
            started.elapsed().as_millis() as u64,
        ))
    }

    pub fn play_sparring_move(
        &self,
        fen: &str,
        elo: u32,
        full_strength: bool,
        movetime_ms: u64,
        custom_cmd: Option<&str>,
    ) -> Result<SparringMoveResult> {
        let mut board = parse_fen(fen)?;
        if board.is_game_over() {
            let (cp, mate) = terminal_white_score(&board);
            let winner = match board.outcome() {
                shakmaty::Outcome::Known(shakmaty::KnownOutcome::Decisive { winner }) => {
                    Some(if winner == Color::White { "white" } else { "black" }.to_string())
                }
                shakmaty::Outcome::Known(shakmaty::KnownOutcome::Draw) => Some("draw".to_string()),
                _ => None,
            };
            return Ok(SparringMoveResult {
                uci: None,
                san: None,
                fen_after: fen.to_string(),
                game_over: true,
                outcome: Some("game_over".to_string()),
                winner,
                eval_cp: cp,
                eval_mate: mate,
                engine_name: self.engine_name(),
            });
        }

        let cmd_key = custom_cmd.unwrap_or("").trim().to_string();
        let (uci_opt, engine_label) = {
            let _guard = self.sparring_lock.lock().unwrap_or_else(|e| e.into_inner());
            let mut eng_opt = {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if st.sparring_engine.is_some() && st.sparring_cmd_key != cmd_key {
                    if let Some(old) = st.sparring_engine.take() {
                        old.quit();
                    }
                    st.sparring_cmd_key.clear();
                }
                st.sparring_engine.take()
            };
            if eng_opt.is_none() {
                let p = if cmd_key.is_empty() {
                    self.spawn_configured(Some(1), Some(64))?
                } else {
                    let argv = split_engine_cmd(&cmd_key);
                    UciProcess::spawn(&argv, None, None, None)?
                };
                eng_opt = Some(p);
            }
            let mut proc = eng_opt.unwrap();
            let move_res = if cmd_key.is_empty() && !full_strength && elo < 1320 {
                if proc.options.contains_key("UCI_LimitStrength") {
                    let _ = proc.set_option("UCI_LimitStrength", "false");
                }
                let _ = proc.wait_ready();
                let depth = if elo <= 450 {
                    1
                } else if elo <= 750 {
                    2
                } else if elo <= 1050 {
                    3
                } else {
                    4
                };
                let legal_len = board.legal_moves().len().max(1);
                let mpv = 12.min(legal_len);
                let lines = proc.analyze(fen, Some(depth), None, mpv, None, None)?;
                Ok(choose_weakened_move(&board, fen, &lines, elo))
            } else {
                if cmd_key.is_empty() {
                    if proc.options.contains_key("MultiPV") {
                        let _ = proc.set_option("MultiPV", "1");
                    }
                    if proc.options.contains_key("UCI_LimitStrength") {
                        let _ = proc.set_option(
                            "UCI_LimitStrength",
                            if full_strength { "false" } else { "true" },
                        );
                    }
                    if !full_strength && proc.options.contains_key("UCI_Elo") {
                        let clamped = elo.clamp(1320, 3190);
                        let _ = proc.set_option("UCI_Elo", &clamped.to_string());
                    }
                    let _ = proc.wait_ready();
                }
                proc.play_move(fen, movetime_ms)
            };
            let label = proc.name.clone();
            {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if self.closed.load(Ordering::SeqCst) {
                    proc.quit();
                } else {
                    st.sparring_engine = Some(proc);
                    st.sparring_cmd_key = cmd_key;
                }
            }
            (move_res?, label)
        };

        let uci = uci_opt.ok_or_else(|| anyhow!("Sparring engine returned no legal move"))?;
        let san = uci_to_san(fen, &uci).unwrap_or_else(|| uci.clone());
        let mv = crate::chess_util::uci_to_move(&board, &uci)
            .ok_or_else(|| anyhow!("Illegal sparring move '{}'", uci))?;
        board.play_unchecked(mv);
        let fen_after = crate::chess_util::pos_to_fen(&board);

        let (eval_cp, eval_mate) = if board.is_game_over() {
            terminal_white_score(&board)
        } else {
            self.analyze_position(&fen_after, 10, 1, None)
                .ok()
                .and_then(|l| l.into_iter().next())
                .map(|l| (l.cp, l.mate))
                .unwrap_or((None, None))
        };

        let winner = if board.is_game_over() {
            match board.outcome() {
                shakmaty::Outcome::Known(shakmaty::KnownOutcome::Decisive { winner }) => {
                    Some(if winner == Color::White { "white" } else { "black" }.to_string())
                }
                shakmaty::Outcome::Known(shakmaty::KnownOutcome::Draw) => Some("draw".to_string()),
                _ => None,
            }
        } else {
            None
        };

        Ok(SparringMoveResult {
            uci: Some(uci),
            san: Some(san),
            fen_after,
            game_over: board.is_game_over(),
            outcome: if board.is_game_over() {
                Some("game_over".to_string())
            } else {
                None
            },
            winner,
            eval_cp,
            eval_mate,
            engine_name: engine_label,
        })
    }
}

fn splitmix64_next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn rand_unit(state: &mut u64) -> f64 {
    ((splitmix64_next(state) >> 11) as f64) / ((1u64 << 53) as f64)
}

fn choose_weakened_move(
    board: &shakmaty::Chess,
    fen: &str,
    lines: &[EngineLine],
    elo: u32,
) -> Option<String> {
    let legal = board.legal_moves();
    if legal.is_empty() {
        return None;
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0xCAFE_BABE_1234_5678);
    let mut seed = nanos ^ (elo as u64).wrapping_mul(0x517C_C1B7_2722_0A95);
    for b in fen.bytes() {
        seed = seed.rotate_left(5) ^ (b as u64);
    }

    let clamped = elo.clamp(200, 1320);
    let p_rand = if clamped < 700 {
        0.40 * (1.0 - ((clamped - 200) as f64 / 500.0))
    } else {
        0.0
    };
    if p_rand > 0.0 && rand_unit(&mut seed) < p_rand {
        let idx = (splitmix64_next(&mut seed) as usize) % legal.len();
        return Some(legal[idx].to_uci(CastlingMode::Standard).to_string());
    }

    let is_white = board.turn() == Color::White;
    let t = ((clamped - 200) as f64) / 1120.0;
    let temp = 550.0 * (1.0 - t) + 70.0 * t;

    let mut cands: Vec<(String, f64)> = Vec::with_capacity(lines.len());
    for line in lines {
        let Some(uci) = line.pv.first() else { continue };
        let white_cp = match line.mate {
            Some(m) if m > 0 => 800.0,
            Some(m) if m < 0 => -800.0,
            _ => (line.cp.unwrap_or(0) as f64).clamp(-800.0, 800.0),
        };
        let mover_cp = if is_white { white_cp } else { -white_cp };
        cands.push((uci.clone(), mover_cp));
    }

    if cands.is_empty() {
        return Some(legal[0].to_uci(CastlingMode::Standard).to_string());
    }

    let max_score = cands
        .iter()
        .map(|(_, s)| *s)
        .fold(f64::NEG_INFINITY, f64::max);
    let weights: Vec<f64> = cands
        .iter()
        .map(|(_, s)| ((s - max_score) / temp).exp())
        .collect();
    let total: f64 = weights.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return Some(cands[0].0.clone());
    }

    let mut target = rand_unit(&mut seed) * total;
    for ((uci, _), w) in cands.iter().zip(weights.iter()) {
        if target <= *w {
            return Some(uci.clone());
        }
        target -= *w;
    }
    Some(cands[cands.len() - 1].0.clone())
}
