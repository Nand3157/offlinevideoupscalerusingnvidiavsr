import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  Alert, AppBar, Box, Button, Chip, CircularProgress, Collapse, CssBaseline, Dialog,
  DialogActions, DialogContent, DialogTitle, Divider, FormControlLabel, IconButton,
  LinearProgress, Menu, MenuItem, Paper, Slider, Stack, Switch, TextField, ThemeProvider,
  Toolbar, Tooltip, Typography, createTheme,
} from "@mui/material";
import AddIcon from "@mui/icons-material/Add";
import FolderOpenIcon from "@mui/icons-material/FolderOpen";
import SettingsIcon from "@mui/icons-material/Settings";
import MovieIcon from "@mui/icons-material/Movie";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import CompareIcon from "@mui/icons-material/Compare";
import ContentCopyIcon from "@mui/icons-material/ContentCopy";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import TerminalIcon from "@mui/icons-material/Terminal";
import PauseIcon from "@mui/icons-material/Pause";
import StopIcon from "@mui/icons-material/Stop";
import DownloadIcon from "@mui/icons-material/Download";
import InfoOutlinedIcon from "@mui/icons-material/InfoOutlined";
import PaletteOutlinedIcon from "@mui/icons-material/PaletteOutlined";
import CheckIcon from "@mui/icons-material/Check";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";

type Tools = { nvencc: string; ffmpeg: string; ffprobe: string };
type Options = {
  width: number; height: number; algorithm: string; quality: number; strength: number;
  codec: string; cq: number; maxrate: number; audio: string; preserve: boolean;
  preview: boolean; start: number; length: number;
};
type Job = { id: string; source: string; output: string; status: string; meta?: string;
  result?: { path: string; start: number }; command?: string };
type Release = { tag: string; size: number };
type Finished = { success: boolean; cancelled: boolean; target: string; error: string };
type QueueItem = { id: string; target: string; options: Options };

const palettes = {
  studio: { label: "Studio dark", mode: "dark", accent: "#87ddce", secondary: "#efb77d", bg: "#10171e", paper: "#19242e", header: "#14212a", drop: "#172b31", selected: "#213a42", border: "#30414e", text: "#e7eef3", muted: "#a3b5c2" },
  daylight: { label: "Daylight", mode: "light", accent: "#006b60", secondary: "#995700", bg: "#eef3f5", paper: "#ffffff", header: "#e2ebee", drop: "#e0f2ef", selected: "#d3eae6", border: "#c4d4d8", text: "#172a33", muted: "#465d68" },
  graphite: { label: "Graphite", mode: "dark", accent: "#b7c6d8", secondary: "#e8bc88", bg: "#151719", paper: "#232629", header: "#1c1f22", drop: "#282e34", selected: "#343e49", border: "#41474e", text: "#edf0f4", muted: "#adb6c1" },
  violet: { label: "Violet", mode: "dark", accent: "#c4afff", secondary: "#80d5db", bg: "#171425", paper: "#251f38", header: "#211a31", drop: "#302443", selected: "#3c3157", border: "#473b60", text: "#f0eaff", muted: "#bcb0d2" },
} as const;
type ThemeName = keyof typeof palettes;
const themeNames = Object.keys(palettes) as ThemeName[];
function savedTheme(): ThemeName {
  try {
    const value = localStorage.getItem("vsr-theme");
    return themeNames.includes(value as ThemeName) ? value as ThemeName : "studio";
  } catch { return "studio"; }
}
function makeTheme(name: ThemeName) {
  const p = palettes[name];
  return createTheme({
  palette: { mode: p.mode, primary: { main: p.accent, contrastText: p.mode === "light" ? "#ffffff" : "#152126" },
    secondary: { main: p.secondary }, background: { default: p.bg, paper: p.paper },
    text: { primary: p.text, secondary: p.muted }, divider: p.border },
  shape: { borderRadius: 10 },
  typography: { fontFamily: '"Segoe UI", system-ui, sans-serif', button: { textTransform: "none", fontWeight: 650 } },
  components: {
    MuiPaper: { styleOverrides: { root: { backgroundImage: "none" } } },
    MuiButton: { defaultProps: { disableElevation: true } },
    MuiTextField: { defaultProps: { size: "small", fullWidth: true } },
  },
  });
}
const initial: Options = { width: 3840, height: 2160, algorithm: "ngx-vsr", quality: 4,
  strength: 1, codec: "hevc", cq: 23, maxrate: 0, audio: "copy", preserve: true,
  preview: false, start: 0, length: 20 };
const emptyTools: Tools = { nvencc: "", ffmpeg: "", ffprobe: "" };
const name = (p: string) => p.split(/[\\/]/).pop() || p;
const outputFor = (p: string) => p.replace(/\.[^.\\/]+$/, "") + "_upscaled.mkv";
const previewFor = (p: string) => p.replace(/\.[^.\\/]+$/, "") + "_preview" + (p.match(/\.[^.\\/]+$/)?.[0] || ".mkv");
const video = (p: string) => /\.(mp4|mkv|mov|webm)$/i.test(p);
const message = (e: unknown) => String(e);
const panel = { border: "1px solid", borderColor: "divider", borderRadius: 3, bgcolor: "background.paper" };

function App() {
  const [themeName, setThemeName] = useState<ThemeName>(savedTheme);
  const [themeAnchor, setThemeAnchor] = useState<HTMLElement | null>(null);
  const theme = useMemo(() => makeTheme(themeName), [themeName]);
  const colors = palettes[themeName];
  useEffect(() => { try { localStorage.setItem("vsr-theme", themeName); } catch { /* Storage may be unavailable. */ } }, [themeName]);
  const [tools, setTools] = useState<Tools>(emptyTools);
  const [draft, setDraft] = useState<Tools>(emptyTools);
  const [options, setOptions] = useState<Options>(initial);
  const [resolution, setResolution] = useState("4K");
  const [jobs, setJobs] = useState<Job[]>([]);
  const [selected, setSelected] = useState("");
  const [settings, setSettings] = useState(false);
  const [about, setAbout] = useState(false);
  const [report, setReport] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [paused, setPaused] = useState(false);
  const [progress, setProgress] = useState(0);
  const [telemetry, setTelemetry] = useState("Ready");
  const [logs, setLogs] = useState("");
  const [showLog, setShowLog] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [frames, setFrames] = useState<string[]>([]);
  const [edit, setEdit] = useState<Job | null>(null);
  const [editPath, setEditPath] = useState("");
  const [download, setDownload] = useState<number | null>(null);
  const [release, setRelease] = useState<Release | null>(null);
  const [checking, setChecking] = useState(false);
  const jobsRef = useRef(jobs);
  const queue = useRef<QueueItem[]>([]);
  const current = useRef<QueueItem | null>(null);
  const pausedRef = useRef(false);
  const toolsRef = useRef(tools);
  const logTail = useRef("");
  const updateJobs = useCallback((fn: (j: Job[]) => Job[]) => {
    setJobs(old => { const next = fn(old); jobsRef.current = next; return next; });
  }, []);
  const updateJob = useCallback((id: string, patch: Partial<Job>) =>
    updateJobs(list => list.map(j => j.id === id ? { ...j, ...patch } : j)), [updateJobs]);
  useEffect(() => { toolsRef.current = tools; }, [tools]);
  useEffect(() => {
    invoke<Tools>("load_tools").then(t => {
      setTools(t); toolsRef.current = t;
      void invoke<string>("check_tools", { tools: t }).then(setReport).catch(e => setReport(message(e)));
    }).catch(e => setNotice(message(e)));
  }, []);
  const change = <K extends keyof Options>(key: K, value: Options[K]) => setOptions(o => ({ ...o, [key]: value }));
  const add = useCallback(async (paths: string[]) => {
    const expanded: string[] = [];
    for (const p of paths) {
      if (video(p)) expanded.push(p);
      else {
        try { expanded.push(...await invoke<string[]>("scan_folder", { folder: p })); }
        catch { /* A dropped non-video file can be ignored. */ }
      }
    }
    const fresh = [...new Set(expanded)];
    updateJobs(old => {
      const known = new Set(old.map(j => j.source.toLowerCase()));
      const added = fresh.filter(p => !known.has(p.toLowerCase())).map(source => ({
        id: crypto.randomUUID(), source, output: outputFor(source), status: "Queued",
      }));
      if (added.length) setSelected(s => s || added[0].id);
      return [...old, ...added];
    });
    const probe = toolsRef.current.ffprobe;
    if (probe) for (const source of fresh) {
      invoke<any>("probe_video", { exe: probe, source }).then(data => {
        const v = data.streams?.find((s: any) => s.codec_type === "video");
        if (!v) return;
        const [n, d] = (v.avg_frame_rate || "0/1").split("/").map(Number);
        const audio = data.streams.filter((s: any) => s.codec_type === "audio").length;
        const color = [v.color_primaries, v.color_transfer, v.color_space].filter(Boolean).join("/");
        const meta = `${v.width} × ${v.height} · ${v.codec_name} · ${(n / (d || 1)).toFixed(2)} fps · ${Math.round(Number(data.format?.duration || 0))}s · ${audio} audio · ${color || "color unknown"}`;
        updateJobs(old => old.map(j => j.source === source ? { ...j, meta } : j));
      }).catch(e => setLogs(l => l + "\nProbe: " + message(e) + "\n"));
    }
  }, [updateJobs]);
  const next = useCallback(async () => {
    if (pausedRef.current) { setTelemetry("Queue paused between jobs"); return; }
    const item = queue.current.shift();
    if (!item) { current.current = null; setBusy(false); setPaused(false); setTelemetry("Queue finished"); return; }
    const job = jobsRef.current.find(j => j.id === item.id);
    if (!job) { void next(); return; }
    current.current = item;
    updateJob(item.id, { status: item.options.preview ? "Previewing" : "Encoding" });
    setProgress(0); setTelemetry(name(job.source)); logTail.current = "";
    try {
      const command = await invoke<string>("start_encode", { exe: toolsRef.current.nvencc,
        source: job.source, target: item.target, options: item.options });
      updateJob(item.id, { command });
    } catch (e) {
      updateJob(item.id, { status: "Failed" }); setLogs(l => l + "\n" + message(e) + "\n");
      current.current = null; queue.current = []; setBusy(false); setTelemetry("Export failed"); setNotice(message(e));
    }
  }, [updateJob]);
  useEffect(() => {
    let disposed = false;
    const cleanups: (() => void)[] = [];
    const register = async () => {
      const a = await listen<string>("encode-log", e => {
        setLogs(l => (l + e.payload).slice(-180000));
        logTail.current = (logTail.current + e.payload).slice(-600);
        const pct = [...logTail.current.matchAll(/(\d+(?:\.\d+)?)\s*%/g)].at(-1);
        if (pct) {
          setProgress(Math.min(100, Number(pct[1])));
          const fps = logTail.current.match(/(\d+(?:\.\d+)?)\s*fps/i)?.[0];
          const eta = logTail.current.match(/ETA\s*[:=]?\s*[\d:]+/i)?.[0];
          const rate = logTail.current.match(/(\d+(?:\.\d+)?)\s*(?:kbps|kbits\/s)/i)?.[0];
          const size = logTail.current.match(/(\d+(?:\.\d+)?)\s*(?:MiB|MB)\b/i)?.[0];
          setTelemetry([pct[0], fps, eta, rate, size].filter(Boolean).join(" · "));
        }
      });
      const b = await listen<Finished>("encode-finished", e => {
        const item = current.current;
        if (!item) return;
        if (e.payload.success) {
          updateJob(item.id, { status: item.options.preview ? "Preview ready" : "Done",
            result: { path: e.payload.target, start: item.options.preview ? item.options.start : 0 } });
          setProgress(100);
        } else {
          updateJob(item.id, { status: e.payload.cancelled ? "Cancelled" : "Failed" });
          queue.current = [];
          if (!e.payload.cancelled) { setNotice(e.payload.error + " For NGX errors, check the driver and try Lanczos."); setShowLog(true); }
        }
        current.current = null;
        if (e.payload.cancelled) { pausedRef.current = false; setPaused(false); }
        void next();
      });
      const c = await listen<number>("download-progress", e => setDownload(e.payload));
      const d = await getCurrentWebview().onDragDropEvent(e => {
        if (e.payload.type === "enter" || e.payload.type === "over") setDragging(true);
        else if (e.payload.type === "leave") setDragging(false);
        else if (e.payload.type === "drop") { setDragging(false); void add(e.payload.paths); }
      });
      if (disposed) [a, b, c, d].forEach(f => f()); else cleanups.push(a, b, c, d);
    };
    void register().catch(e => setNotice(message(e)));
    return () => { disposed = true; cleanups.forEach(f => f()); };
  }, [add, next, updateJob]);
  const selectedJob = jobs.find(j => j.id === selected);
  const active = jobs.find(j => j.id === current.current?.id);
  const chooseFiles = async (folder: boolean) => {
    try {
      const paths = await open(folder ? { directory: true, multiple: true } :
        { multiple: true, filters: [{ name: "Videos", extensions: ["mp4", "mkv", "mov", "webm"] }] });
      if (paths) await add(Array.isArray(paths) ? paths : [paths]);
    } catch (e) { setNotice(message(e)); }
  };
  const start = (preview: boolean) => {
    if (!tools.nvencc) { setDraft(tools); setSettings(true); setNotice("Configure or download NVEncC first."); return; }
    const list = preview ? (selectedJob ? [selectedJob] : []) : jobsRef.current.filter(j => j.status !== "Done");
    if (!list.length) return;
    queue.current = list.map(j => ({ id: j.id, target: preview ? previewFor(j.output) : j.output,
      options: { ...options, preview } }));
    pausedRef.current = false; setPaused(false); setBusy(true); setShowLog(true); void next();
  };
  const togglePause = () => {
    pausedRef.current = !pausedRef.current; setPaused(pausedRef.current);
    if (!pausedRef.current && !current.current) void next();
  };
  const cancel = async () => {
    queue.current = []; pausedRef.current = false; setPaused(false);
    if (current.current) await invoke("cancel_encode").catch(e => setNotice(message(e)));
    else { setBusy(false); setTelemetry("Cancelled"); }
  };
  const copy = async () => {
    if (!selectedJob) return;
    try {
      const cmd = selectedJob.command || await invoke<string>("build_command", { exe: tools.nvencc || "NVEncC64.exe",
        source: selectedJob.source, target: selectedJob.output, options });
      await navigator.clipboard.writeText(cmd); setNotice("Command copied.");
    } catch (e) { setNotice(message(e)); }
  };
  const compare = async () => {
    if (!selectedJob?.result || !tools.ffmpeg) { setNotice("Select a completed job and configure ffmpeg first."); return; }
    try {
      const images = await invoke<string[]>("compare_frames", { ffmpeg: tools.ffmpeg, source: selectedJob.source,
        outputFile: selectedJob.result.path, start: selectedJob.result.start });
      setFrames(images);
    } catch (e) { setNotice(message(e)); }
  };
  const browseTool = async (key: keyof Tools) => {
    const path = await open({ multiple: false, filters: [{ name: "Executable", extensions: ["exe"] }] });
    if (typeof path === "string") setDraft(d => ({ ...d, [key]: path }));
  };
  const check = async () => {
    setChecking(true);
    try { setReport(await invoke<string>("check_tools", { tools: draft })); }
    catch (e) { setReport(message(e)); } finally { setChecking(false); }
  };
  const saveTools = async () => {
    try { await invoke("save_tools", { tools: draft }); setTools(draft); toolsRef.current = draft; setSettings(false); }
    catch (e) { setNotice(message(e)); }
  };
  const findRelease = async () => {
    setChecking(true);
    try { setRelease(await invoke<Release>("latest_release")); }
    catch (e) { setReport(message(e)); } finally { setChecking(false); }
  };
  const doDownload = async () => {
    setRelease(null); setDownload(0);
    try {
      const path = await invoke<string>("download_nvencc");
      setDraft(d => ({ ...d, nvencc: path }));
      setReport("NVEncC installed at\n" + path);
    } catch (e) { setReport(message(e)); } finally { setDownload(null); }
  };
  const editOutput = async () => {
    if (!edit || !editPath.trim()) return;
    updateJob(edit.id, { output: editPath.trim(), status: "Queued", result: undefined, command: undefined });
    setEdit(null);
  };
  const setPreset = (p: string) => {
    setResolution(p);
    const dims: Record<string, number[]> = { "1080p": [1920,1080], "1440p": [2560,1440], "4K": [3840,2160] };
    if (dims[p]) setOptions(o => ({ ...o, width: dims[p][0], height: dims[p][1] }));
  };
  const numeric = (label: string, key: "width" | "height" | "cq" | "maxrate" | "start" | "length", min: number, max: number) =>
    <TextField label={label} type="number" value={options[key]} slotProps={{ htmlInput: { min, max } }}
      onChange={e => {
        if (key === "width" || key === "height") setResolution("Custom");
        change(key, Number(e.target.value));
      }} />;
  return <ThemeProvider theme={theme}><CssBaseline />
    <Box sx={{ minHeight: "100vh", display: "flex", flexDirection: "column" }}>
      <AppBar position="static" color="transparent" elevation={0} sx={{ borderBottom: "1px solid", borderColor: "divider", bgcolor: colors.header }}>
        <Toolbar sx={{ gap: 2, minHeight: "68px !important" }}>
          <Box sx={{ width: 40, height: 40, display: "grid", placeItems: "center", bgcolor: colors.drop, color: "primary.main", borderRadius: 2 }}><MovieIcon /></Box>
          <Box sx={{ flex: 1 }}><Typography variant="h6" fontWeight={750} lineHeight={1.2}>VSR Studio</Typography>
            <Typography variant="caption" color="text.secondary">Local video workspace</Typography></Box>
          <Chip size="small" variant="outlined" color={tools.nvencc ? "primary" : "warning"} label={tools.nvencc ? "NVEncC configured" : "Tool setup needed"} />
          <Tooltip title="Choose theme"><IconButton aria-label="Choose theme" onClick={e => setThemeAnchor(e.currentTarget)}><PaletteOutlinedIcon /></IconButton></Tooltip>
          <Menu anchorEl={themeAnchor} open={!!themeAnchor} onClose={() => setThemeAnchor(null)}>
            {themeNames.map(key => <MenuItem key={key} selected={key === themeName} onClick={() => { setThemeName(key); setThemeAnchor(null); }}>
              <Box sx={{ width: 18, height: 18, bgcolor: palettes[key].accent, borderRadius: "50%", mr: 1.5, border: "1px solid", borderColor: "divider" }} />
              <Box sx={{ flex: 1 }}>{palettes[key].label}</Box>{key === themeName && <CheckIcon fontSize="small" sx={{ ml: 2 }} />}
            </MenuItem>)}
          </Menu>
          <Tooltip title="About VSR Studio"><IconButton aria-label="About VSR Studio" onClick={() => setAbout(true)}><InfoOutlinedIcon /></IconButton></Tooltip>
          <Button startIcon={<SettingsIcon />} variant="outlined" onClick={() => { setDraft(tools); setSettings(true); }}>Tool settings</Button>
        </Toolbar>
      </AppBar>
      <Box sx={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr) 340px", gap: 2.5, p: 3, flex: 1, alignItems: "start" }}>
        <Stack spacing={2}>
          <Box><Typography variant="h4" fontWeight={750} letterSpacing="-0.04em">Batch queue</Typography>
            <Typography color="text.secondary" variant="body2">Prepare local videos and export with RTX Video Super Resolution.</Typography></Box>
          <Paper variant="outlined" sx={{ ...panel, p: 3, borderStyle: "dashed", borderWidth: 2,
            borderColor: dragging ? "primary.main" : "divider", bgcolor: dragging ? colors.selected : colors.drop, textAlign: "center" }}>
            <FolderOpenIcon sx={{ color: "primary.main", fontSize: 34 }} />
            <Typography fontWeight={700}>Drop videos or folders here</Typography>
            <Typography variant="body2" color="text.secondary">MP4, MKV, MOV and WebM</Typography>
            <Stack direction="row" spacing={1} justifyContent="center" mt={1.5}>
              <Button variant="contained" startIcon={<AddIcon />} onClick={() => void chooseFiles(false)}>Add videos</Button>
              <Button variant="outlined" startIcon={<FolderOpenIcon />} onClick={() => void chooseFiles(true)}>Add folder</Button>
            </Stack>
          </Paper>
          <Paper variant="outlined" sx={{ ...panel, overflow: "hidden" }}>
            <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ px: 2, py: 1.5 }}>
              <Typography fontWeight={700}>Queued videos</Typography><Chip size="small" label={jobs.length} />
            </Stack><Divider />
            {jobs.length === 0 && <Box sx={{ p: 3, color: "text.secondary" }}><Typography variant="body2">Your queue is empty. Add a video to begin.</Typography></Box>}
            {jobs.map(j => <Box key={j.id} onClick={() => setSelected(j.id)} sx={{ cursor: "pointer", px: 2, py: 1.5,
              borderBottom: "1px solid", borderColor: "divider", bgcolor: selected === j.id ? colors.selected : "transparent",
              borderLeft: "3px solid", borderLeftColor: selected === j.id ? "primary.main" : "transparent" }}>
              <Stack direction="row" alignItems="center" spacing={1}>
                <MovieIcon color="primary" fontSize="small" />
                <Box sx={{ flex: 1, minWidth: 0 }}><Typography noWrap fontWeight={650} title={j.source}>{name(j.source)}</Typography>
                  <Typography variant="caption" color="text.secondary" noWrap>{j.meta || "Metadata unavailable"}</Typography></Box>
                <Chip size="small" label={j.status} color={j.status === "Failed" ? "error" : j.status === "Done" ? "primary" : "default"} />
              </Stack>
              <Stack direction="row" alignItems="center" spacing={1} mt={0.5}>
                <Typography variant="caption" color="text.secondary" noWrap sx={{ flex: 1 }} title={j.output}>Output · {name(j.output)}</Typography>
                <Button size="small" disabled={busy} onClick={e => { e.stopPropagation(); setEdit(j); setEditPath(j.output); }}>Edit path</Button>
                <Tooltip title="Remove"><IconButton size="small" disabled={busy} onClick={e => { e.stopPropagation(); updateJobs(l => l.filter(x => x.id !== j.id)); if (selected === j.id) setSelected(""); }}><DeleteOutlineIcon fontSize="small" /></IconButton></Tooltip>
              </Stack>
            </Box>)}
          </Paper>
          <Stack direction="row" gap={1} flexWrap="wrap">
            <Button variant="outlined" startIcon={<PlayArrowIcon />} disabled={!selectedJob || busy} onClick={() => start(true)}>Preview clip</Button>
            <Button variant="outlined" startIcon={<CompareIcon />} disabled={!selectedJob?.result} onClick={() => void compare()}>Compare frames</Button>
            <Button startIcon={<ContentCopyIcon />} disabled={!selectedJob} onClick={() => void copy()}>Copy command</Button>
          </Stack>
          <Paper variant="outlined" sx={panel}>
            <Button fullWidth sx={{ justifyContent: "flex-start", p: 1.5 }} startIcon={<TerminalIcon />} onClick={() => setShowLog(v => !v)}>Process log</Button>
            <Collapse in={showLog}><Box component="pre" sx={{ m: 0, p: 2, bgcolor: "#0d151b", maxHeight: 250, overflow: "auto",
              whiteSpace: "pre-wrap", overflowWrap: "anywhere", fontSize: 12, color: "#b8d5d1" }}>{logs || "Process output will appear here."}</Box></Collapse>
          </Paper>
        </Stack>
        <Paper variant="outlined" sx={{ ...panel, p: 2.25 }}>
          <Stack spacing={2}>
            <Box><Typography variant="h6" fontWeight={750}>Export settings</Typography>
              <Typography variant="caption" color="text.secondary">Applied when a job starts</Typography></Box><Divider />
            <TextField select label="Resolution" value={resolution} onChange={e => setPreset(e.target.value)}>
              {["1080p","1440p","4K","Custom"].map(x => <MenuItem key={x} value={x}>{x}</MenuItem>)}</TextField>
            <Stack direction="row" spacing={1}>{numeric("Width","width",2,16384)}{numeric("Height","height",2,16384)}</Stack>
            <TextField select label="Resize filter" value={options.algorithm} onChange={e => change("algorithm",e.target.value)}>
              <MenuItem value="ngx-vsr">RTX VSR</MenuItem><MenuItem value="lanczos">Lanczos</MenuItem><MenuItem value="npp_linear">NPP linear</MenuItem>
            </TextField>
            {options.algorithm === "ngx-vsr" && <Box>
              <Typography variant="body2">VSR quality · {options.quality}</Typography>
              <Slider min={1} max={4} step={1} marks value={options.quality} onChange={(_, v) => change("quality",v as number)} />
              <Typography variant="body2">Strength · {options.strength.toFixed(1)}</Typography>
              <Slider min={0} max={1} step={0.1} value={options.strength} onChange={(_, v) => change("strength",v as number)} />
            </Box>}
            <Divider />
            <TextField select label="Codec" value={options.codec} onChange={e => change("codec",e.target.value)}>
              <MenuItem value="hevc">HEVC 10-bit</MenuItem><MenuItem value="av1">AV1 10-bit</MenuItem>
            </TextField>
            <Stack direction="row" spacing={1}>{numeric("VBR quality","cq",1,51)}{numeric("Max kb/s","maxrate",0,200000)}</Stack>
            <TextField select label="Audio" value={options.audio} onChange={e => change("audio",e.target.value)}>
              <MenuItem value="copy">Copy streams</MenuItem><MenuItem value="aac">Encode AAC</MenuItem>
            </TextField>
            <FormControlLabel control={<Switch checked={options.preserve} onChange={e => change("preserve",e.target.checked)} />} label="Preserve HDR / color tags" />
            <Divider /><Typography fontWeight={700} variant="body2">Preview clip</Typography>
            <Stack direction="row" spacing={1}>{numeric("Start (s)","start",0,86400)}{numeric("Length (s)","length",1,120)}</Stack>
            <Typography variant="caption" color="text.secondary">AV1 requires a compatible GPU. HDR metadata support depends on the source and encoder.</Typography>
          </Stack>
        </Paper>
      </Box>
      <Paper square elevation={0} sx={{ position: "sticky", bottom: 0, px: 3, py: 1.5, borderTop: "1px solid", borderColor: "divider", bgcolor: colors.header }}>
        <Stack direction="row" spacing={1} alignItems="center">
          <Box sx={{ flex: 1, minWidth: 120 }}><Typography variant="body2" fontWeight={650} noWrap>{active ? name(active.source) : telemetry}</Typography>
            <LinearProgress variant="determinate" value={progress} sx={{ mt: 0.7, height: 6, borderRadius: 5 }} /></Box>
          {busy && <><Button startIcon={<PauseIcon />} onClick={togglePause}>{paused ? "Resume" : "Pause queue"}</Button>
            <Button color="error" startIcon={<StopIcon />} onClick={() => void cancel()}>Cancel</Button></>}
          <Button variant="contained" size="large" startIcon={<PlayArrowIcon />} disabled={busy || !jobs.length} onClick={() => start(false)}>Export queue</Button>
        </Stack>
      </Paper>
    </Box>
    <Dialog open={about} onClose={() => setAbout(false)} fullWidth maxWidth="sm">
      <DialogTitle>About VSR Studio</DialogTitle>
      <DialogContent>
        <Stack spacing={2}>
          <Box sx={{ display: "flex", alignItems: "center", gap: 1.5 }}>
            <Box sx={{ width: 44, height: 44, display: "grid", placeItems: "center", bgcolor: colors.drop, color: "primary.main", borderRadius: 2 }}><MovieIcon /></Box>
            <Box><Typography fontWeight={750}>VSR Studio</Typography>
              <Typography variant="caption" color="text.secondary">Rust edition · Version 2.1.0</Typography></Box>
          </Box>
          <Typography variant="body2">A local desktop workspace for upscaling DRM-free videos with NVIDIA RTX Video Super Resolution and rigaya’s NVEncC.</Typography>
          <Divider />
          <Typography variant="body2"><strong>Included</strong><br />Batch exports, preview clips, frame comparison, command copying and verified NVEncC downloads.</Typography>
          <Typography variant="body2"><strong>Requirements</strong><br />Windows x64, a compatible NVIDIA RTX GPU and driver, NVEncC, and Microsoft Edge WebView2 Runtime. FFmpeg and ffprobe are optional.</Typography>
          <Typography variant="body2" color="text.secondary">Video processing stays on this computer. The optional NVEncC download contacts GitHub. Encoding speed depends on the GPU and encoder settings.</Typography>
          <Typography variant="caption" color="text.secondary">Built with Rust, Tauri, React and Material UI. Includes 7-Zip under its published license.</Typography>
        </Stack>
      </DialogContent>
      <DialogActions><Button onClick={() => setAbout(false)}>Close</Button></DialogActions>
    </Dialog>
    <Dialog open={settings} onClose={() => { if (download === null) setSettings(false); }} fullWidth maxWidth="sm">
      <DialogTitle>Local tool settings</DialogTitle><DialogContent>
        <Stack spacing={2} sx={{ pt: 1 }}>
          {(["nvencc","ffmpeg","ffprobe"] as const).map(k => <Stack key={k} direction="row" spacing={1}>
            <TextField label={k === "nvencc" ? "NVEncC executable" : k} value={draft[k]} onChange={e => setDraft(d => ({ ...d, [k]: e.target.value }))} />
            <Button onClick={() => void browseTool(k)}>Browse</Button></Stack>)}
          <Stack direction="row" spacing={1}><Button variant="outlined" startIcon={<DownloadIcon />} disabled={checking || download !== null} onClick={() => void findRelease()}>Download official NVEncC</Button>
            <Button disabled={checking || download !== null} onClick={() => void check()}>Run checks</Button></Stack>
          {checking && <CircularProgress size={22} />}
          {download !== null && <><LinearProgress variant={download < 0 ? "indeterminate" : "determinate"} value={Math.max(0,download)} />
            <Button onClick={() => void invoke("cancel_download")}>Cancel download</Button></>}
          {report && <Box component="pre" sx={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", maxHeight: 240, overflow: "auto", fontSize: 12 }}>{report}</Box>}
        </Stack>
      </DialogContent><DialogActions><Button disabled={download !== null} onClick={() => setSettings(false)}>Close</Button>
        <Button variant="contained" disabled={download !== null} onClick={() => void saveTools()}>Save paths</Button></DialogActions>
    </Dialog>
    <Dialog open={!!release} onClose={() => setRelease(null)}><DialogTitle>Download NVEncC {release?.tag}?</DialogTitle>
      <DialogContent>Download the official x64 archive ({Math.round((release?.size || 0)/1048576)} MiB) from GitHub and verify its SHA-256 checksum.</DialogContent>
      <DialogActions><Button onClick={() => setRelease(null)}>Cancel</Button><Button variant="contained" onClick={() => void doDownload()}>Download</Button></DialogActions></Dialog>
    <Dialog open={!!edit} onClose={() => setEdit(null)} fullWidth maxWidth="sm"><DialogTitle>Output path</DialogTitle>
      <DialogContent><TextField label="MKV or MP4 path" value={editPath} onChange={e => setEditPath(e.target.value)} sx={{ mt: 1 }} />
        <Button onClick={async () => { const p = await save({ defaultPath: editPath, filters: [{ name: "Video", extensions: ["mkv","mp4"] }] }); if (p) setEditPath(p); }}>Browse</Button></DialogContent>
      <DialogActions><Button onClick={() => setEdit(null)}>Cancel</Button><Button onClick={() => void editOutput()}>Apply</Button></DialogActions></Dialog>
    <Dialog open={frames.length > 0} onClose={() => setFrames([])} fullWidth maxWidth="lg"><DialogTitle>Frame comparison</DialogTitle>
      <DialogContent><Stack direction="row" spacing={2}>{frames.map((f,i) => <Box key={i} sx={{ flex: 1, minWidth: 0 }}>
        <Typography color="text.secondary" variant="body2">{i ? "Output" : "Source"}</Typography><Box component="img" src={f} sx={{ width: "100%", borderRadius: 1 }} /></Box>)}</Stack></DialogContent>
      <DialogActions><Button onClick={() => setFrames([])}>Close</Button></DialogActions></Dialog>
    <Dialog open={!!notice} onClose={() => setNotice("")}><DialogContent><Alert severity="info">{notice}</Alert></DialogContent>
      <DialogActions><Button onClick={() => setNotice("")}>Close</Button></DialogActions></Dialog>
  </ThemeProvider>;
}

createRoot(document.getElementById("root")!).render(<App />);
