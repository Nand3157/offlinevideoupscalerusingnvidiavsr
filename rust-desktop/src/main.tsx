import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  Alert, AppBar, Box, Button, Chip, CircularProgress, Collapse, CssBaseline, Dialog,
  DialogActions, DialogContent, DialogTitle, Divider, FormControlLabel, IconButton,
  Accordion, AccordionDetails, AccordionSummary, LinearProgress, Menu, MenuItem, Paper, Popover, Slider, Stack, Switch, TextField, ThemeProvider,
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
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import FrameCompare from "./FrameCompare";
import PerformancePanel from "./PerformancePanel";
import QualityPanel from "./QualityPanel";
import ToolSetup from "./ToolSetup";
import MergePanel from "./MergePanel";
import type { Options } from "./types";

type Tools = { nvencc: string; ffmpeg: string; ffprobe: string };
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
  strength: 0.7, codec: "hevc", cq: 18, maxrate: 0, audio: "copy", preserve: true,
  preview: false, start: 0, length: 20, aspect: "fit", preset: "P6", rateMode: "quality",
  bitrate: 12000, multipass: "none", aq: true, temporalAq: false, lookahead: 16, gop: 0,
  depth: 10, audioBitrate: 192, subtitles: false, chapters: false,
  deinterlace: "off", denoise: 0, deband: 0, scenes: [] };
const emptyTools: Tools = { nvencc: "", ffmpeg: "", ffprobe: "" };
const name = (p: string) => p.split(/[\\/]/).pop() || p;
const outputFor = (p: string, ext = "mkv") => p.replace(/\.[^.\\/]+$/, "") + "_upscaled." + ext;
const previewFor = (p: string) => p.replace(/\.[^.\\/]+$/, "") + "_preview" + (p.match(/\.[^.\\/]+$/)?.[0] || ".mkv");
const video = (p: string) => /\.(mp4|mkv|mov|webm)$/i.test(p);
const message = (e: unknown) => String(e);
const panel = { border: "1px solid", borderColor: "divider", borderRadius: 3, bgcolor: "background.paper" };

function Setting({ label, help, children }: { label: string; help: string; children: React.ReactNode }) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return <Box>
    <Stack direction="row" alignItems="center" spacing={0.5} sx={{ mb: 0.5 }}>
      <Typography variant="body2" fontWeight={650}>{label}</Typography>
      <IconButton size="small" aria-label={`About ${label}`} onClick={e => setAnchor(e.currentTarget)}><InfoOutlinedIcon sx={{ fontSize: 16 }} /></IconButton>
    </Stack>
    {children}
    <Popover open={!!anchor} anchorEl={anchor} onClose={() => setAnchor(null)}
      anchorOrigin={{ vertical: "bottom", horizontal: "left" }}>
      <Box sx={{ p: 2, maxWidth: 300 }}><Typography fontWeight={700} variant="body2">{label}</Typography>
        <Typography variant="body2" color="text.secondary">{help}</Typography></Box>
    </Popover>
  </Box>;
}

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
  const [container, setContainer] = useState("mkv");
  const containerRef = useRef(container);
  useEffect(() => { containerRef.current = container; }, [container]);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [selected, setSelected] = useState("");
  const [settings, setSettings] = useState(false);
  const [about, setAbout] = useState(false);
  const [performance, setPerformance] = useState(false);
  const [qualityPanel, setQualityPanel] = useState(false);
  const [mergePanel, setMergePanel] = useState(false);
  const [report, setReport] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [paused, setPaused] = useState(false);
  const [progress, setProgress] = useState(0);
  const [telemetry, setTelemetry] = useState("Ready");
  const [logs, setLogs] = useState("");
  const [showLog, setShowLog] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [comparison, setComparison] = useState<{ source: string; output: string; start: number } | null>(null);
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
  const moveJob = (id: string, delta: number) => {
    if (busy) return;
    updateJobs(list => {
      const i = list.findIndex(j => j.id === id);
      const to = i + delta;
      if (i < 0 || to < 0 || to >= list.length) return list;
      const next = [...list]; [next[i], next[to]] = [next[to], next[i]];
      return next;
    });
  };
  useEffect(() => { toolsRef.current = tools; }, [tools]);
  useEffect(() => {
    invoke<Tools>("load_tools").then(t => {
      setTools(t); toolsRef.current = t;
      void invoke<string>("check_tools", { tools: t }).then(setReport).catch(e => setReport(message(e)));
    }).catch(e => setNotice(message(e)));
  }, []);
  const change = <K extends keyof Options>(key: K, value: Options[K]) => setOptions(o => ({ ...o, [key]: value }));
  const qualityProfile = (profile: string) => {
    const profiles: Record<string, Partial<Options>> = {
      natural: { strength: 0.7, cq: 18, preset: "P6", aq: true, lookahead: 16 },
      detail: { strength: 1, cq: 16, preset: "P7", aq: true, lookahead: 24 },
      gentle: { strength: 0.4, cq: 18, preset: "P6", aq: true, lookahead: 16 },
      fast: { strength: 0.7, cq: 21, preset: "P4", aq: false, lookahead: 0 }
    };
    if (profiles[profile]) setOptions(o => ({ ...o, ...profiles[profile], algorithm: "ngx-vsr",
      quality: 4, rateMode: "quality", maxrate: 0, temporalAq: false, denoise: 0, deband: 0 }));
  };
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
        id: crypto.randomUUID(), source, output: outputFor(source, containerRef.current), status: "Queued",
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
      options: { ...options, preview, scenes: options.sceneSource === j.source ? options.scenes : [] } }));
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
        source: selectedJob.source, target: selectedJob.output,
        options: { ...options, scenes: options.sceneSource === selectedJob.source ? options.scenes : [] } });
      await navigator.clipboard.writeText(cmd); setNotice("Command copied.");
    } catch (e) { setNotice(message(e)); }
  };
  const compare = () => {
    if (!selectedJob?.result || !tools.ffmpeg || !tools.ffprobe) {
      setNotice("Select a completed job and configure ffmpeg and ffprobe first."); return;
    }
    setComparison({ source: selectedJob.source, output: selectedJob.result.path, start: selectedJob.result.start });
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
  const doDownloadFfmpeg = async () => {
    setDownload(-1); setReport("");
    try {
      const [ffmpeg, ffprobe] = await invoke<[string,string]>("download_ffmpeg");
      setDraft(d => ({ ...d, ffmpeg, ffprobe }));
      setReport("FFmpeg and ffprobe downloaded. Save paths to use them.");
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
  const applyOptions = (o: Options) => {
    setOptions({ ...initial, ...o });
    setResolution(o.width === 1920 && o.height === 1080 ? "1080p" :
      o.width === 2560 && o.height === 1440 ? "1440p" : o.width === 3840 && o.height === 2160 ? "4K" : "Custom");
  };
  const changeContainer = (ext: string) => {
    setContainer(ext); containerRef.current = ext;
    updateJobs(list => list.map(j => j.status === "Done" ? j : ({ ...j, output: j.output.replace(/\.[^.\\/]+$/, "") + "." + ext,
      status: "Queued", result: undefined, command: undefined })));
  };
  const numeric = (label: string, key: "width" | "height" | "cq" | "maxrate" | "start" | "length" | "bitrate" | "lookahead" | "gop" | "audioBitrate", min: number, max: number) =>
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
          <Button variant="outlined" onClick={() => setPerformance(true)}>Export &amp; performance</Button>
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
          <Paper variant="outlined" sx={{ ...panel, p: 2 }}>
            <Stack direction="row" alignItems="center" justifyContent="space-between" spacing={2}>
              <Box><Typography fontWeight={700}>Combine exports</Typography>
                <Typography variant="body2" color="text.secondary">Reorder the queue and join completed videos in playback order.</Typography></Box>
              <Button variant="outlined" disabled={busy || !jobs.length} onClick={() => setMergePanel(true)}>Arrange &amp; combine</Button>
            </Stack>
          </Paper>
          <Stack direction="row" gap={1} flexWrap="wrap">
            <Button variant="outlined" startIcon={<PlayArrowIcon />} disabled={!selectedJob || busy} onClick={() => start(true)}>Preview clip</Button>
            <Button variant="outlined" startIcon={<CompareIcon />} disabled={!selectedJob?.result} onClick={compare}>Compare frames</Button>
            <Button variant="outlined" disabled={busy} onClick={() => setQualityPanel(true)}>Video quality analysis</Button>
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
            <Setting label="Quick quality profile" help="Natural reduces VSR strength for a gentler look. Detail uses stronger enhancement and higher encoding quality. Profiles disable noise reduction and debanding. Existing scene zones retain their own quality values. Try a short preview first.">
              <TextField select value="" onChange={e => qualityProfile(e.target.value)}>
                <MenuItem value="">Choose a profile</MenuItem>
                <MenuItem value="natural">Natural quality</MenuItem><MenuItem value="detail">Maximum detail</MenuItem>
                <MenuItem value="gentle">Gentle VSR</MenuItem><MenuItem value="fast">Faster preview</MenuItem>
              </TextField>
            </Setting>
            <Setting label="Container" help="Choose MKV or MP4 for new and pending jobs. Changing this updates their output extensions. MKV supports more subtitle and audio formats.">
              <TextField select value={container} disabled={busy} onChange={e => changeContainer(e.target.value)}>
                <MenuItem value="mkv">Matroska (.mkv)</MenuItem><MenuItem value="mp4">MP4 (.mp4)</MenuItem>
              </TextField>
            </Setting>
            <Setting label="Resolution" help="Set the requested output dimensions. Custom lets you enter even pixel dimensions. With aspect preservation, the actual size may be smaller than these bounds.">
              <TextField select value={resolution} onChange={e => setPreset(e.target.value)}>
                {["1080p","1440p","4K","Custom"].map(x => <MenuItem key={x} value={x}>{x}</MenuItem>)}</TextField>
              <Stack direction="row" spacing={1} mt={1}>{numeric("Width","width",2,16384)}{numeric("Height","height",2,16384)}</Stack>
            </Setting>
            <Setting label="Aspect ratio" help="Preserve fits the source inside the requested dimensions without stretching. The resulting dimensions can be smaller. Stretch uses the exact dimensions and may distort the image.">
              <TextField select value={options.aspect} onChange={e => change("aspect", e.target.value)}>
                <MenuItem value="fit">Preserve · fit inside</MenuItem><MenuItem value="stretch">Stretch to dimensions</MenuItem>
              </TextField>
            </Setting>
            <Setting label="Resize filter" help="RTX VSR uses NVIDIA's AI enhancement. Lanczos and NPP linear are standard resizers useful for comparison or troubleshooting.">
              <TextField select value={options.algorithm} onChange={e => change("algorithm",e.target.value)}>
                <MenuItem value="ngx-vsr">RTX VSR</MenuItem><MenuItem value="lanczos">Lanczos</MenuItem><MenuItem value="npp_linear">NPP linear</MenuItem>
              </TextField>
            </Setting>
            {options.algorithm === "ngx-vsr" && <Box>
              <Setting label={`VSR quality · ${options.quality}`} help="Levels 1–4 select the VSR quality model. Higher levels can require more GPU work.">
                <Slider aria-label="VSR quality" min={1} max={4} step={1} marks value={options.quality} onChange={(_, v) => change("quality",v as number)} />
              </Setting>
              <Setting label={`Strength · ${options.strength.toFixed(1)}`} help="Controls the VSR enhancement strength from 0 to 1. Requires a compatible NVIDIA VFX runtime.">
                <Slider aria-label="VSR strength" min={0} max={1} step={0.1} value={options.strength} onChange={(_, v) => change("strength",v as number)} />
              </Setting>
            </Box>}
            <Divider />
            <Setting label="Video codec" help="HEVC is widely supported. AV1 encoding requires a GPU with AV1 NVENC support.">
              <TextField select value={options.codec} onChange={e => setOptions(o => ({ ...o, codec: e.target.value, cq: Math.min(o.cq, e.target.value === "av1" ? 63 : 51) }))}>
                <MenuItem value="hevc">HEVC</MenuItem><MenuItem value="av1">AV1</MenuItem>
              </TextField>
            </Setting>
            <Setting label="Bit depth" help="10-bit provides more precision and is generally preferred for HDR. GPU support depends on the codec and device.">
              <TextField select value={options.depth} onChange={e => change("depth",Number(e.target.value))}>
                <MenuItem value={10}>10-bit</MenuItem><MenuItem value={8}>8-bit</MenuItem>
              </TextField>
            </Setting>
            <Setting label="Rate control" help="Quality VBR targets a quality level. VBR targets an average bitrate. CBR targets a constant bitrate.">
              <TextField select value={options.rateMode} onChange={e => change("rateMode",e.target.value)}>
                <MenuItem value="quality">Quality VBR</MenuItem><MenuItem value="vbr">Bitrate VBR</MenuItem><MenuItem value="cbr">CBR</MenuItem>
              </TextField>
            </Setting>
            {options.rateMode === "quality" ? <Setting label={`VBR quality · ${options.cq}`} help="Lower values generally give higher quality and larger files. Zero lets NVEncC choose automatically.">
              <Slider aria-label="VBR quality" valueLabelDisplay="auto" min={0} max={options.codec === "av1" ? 63 : 51} step={0.5}
                value={options.cq} onChange={(_, v) => change("cq",v as number)} />
              <Stack direction="row" justifyContent="space-between"><Typography variant="caption">Higher quality</Typography><Typography variant="caption">Smaller file</Typography></Stack>
            </Setting> : <Setting label="Target bitrate" help="Average or constant video bitrate in kilobits per second.">
              {numeric("kb/s","bitrate",1,200000)}
            </Setting>}
            {options.rateMode !== "cbr" && <Setting label="Maximum bitrate" help="Cap the video bitrate in kb/s. Zero uses the encoder default.">
              {numeric("kb/s","maxrate",0,200000)}
            </Setting>}
            {!!options.scenes.length && <Alert severity={options.rateMode === "quality" ? "info" : "warning"}>
              {options.scenes.length} scene quality zones for one source. Zones require Quality VBR.
              <Button size="small" onClick={() => setOptions(o => ({ ...o, scenes: [], sceneSource: undefined }))}>Clear zones</Button>
            </Alert>}
            <Setting label="Audio" help="Copy preserves original audio. AAC re-encoding can improve compatibility with MP4.">
              <TextField select value={options.audio} onChange={e => change("audio",e.target.value)}>
                <MenuItem value="copy">Copy streams</MenuItem><MenuItem value="aac">Encode AAC</MenuItem>
              </TextField>
            </Setting>
            {options.audio === "aac" && <Setting label="Audio bitrate" help="AAC bitrate in kb/s for each encoded audio track.">
              {numeric("kb/s","audioBitrate",32,1024)}
            </Setting>}
            <Setting label="HDR and color" help="Copy source color tags and static HDR metadata when supported. This does not convert SDR to HDR.">
              <FormControlLabel control={<Switch checked={options.preserve} onChange={e => change("preserve",e.target.checked)} />} label="Preserve metadata" />
            </Setting>
            <Accordion disableGutters><AccordionSummary expandIcon={<ExpandMoreIcon />}><Typography fontWeight={700}>Video quality filters</Typography></AccordionSummary>
              <AccordionDetails><Stack spacing={2}>
                <Setting label="Deinterlace" help="Automatic mode processes frames flagged as interlaced. Explicit field order processes every frame.">
                  <TextField select value={options.deinterlace || "off"} onChange={e => change("deinterlace",e.target.value)}>
                    <MenuItem value="off">Off</MenuItem><MenuItem value="auto">Automatic field order</MenuItem>
                    <MenuItem value="tff">Top field first</MenuItem><MenuItem value="bff">Bottom field first</MenuItem>
                  </TextField>
                </Setting>
                <Setting label={`Noise reduction · ${options.denoise.toFixed(1)}`} help="HQDN3D reduces spatial and temporal noise. Higher values can remove fine detail and film grain. Zero disables it.">
                  <Slider aria-label="Noise reduction" min={0} max={10} step={0.5} value={options.denoise} onChange={(_,v) => change("denoise",v as number)} />
                </Setting>
                <Setting label={`Debanding · ${options.deband}`} help="Reduces visible color bands using NVEncC's deband filter. Strong settings can soften edges. Zero disables it.">
                  <Slider aria-label="Debanding" min={0} max={31} step={1} value={options.deband} onChange={(_,v) => change("deband",v as number)} />
                </Setting>
                <Button variant="outlined" onClick={() => setQualityPanel(true)}>Scenes and quality metrics</Button>
              </Stack></AccordionDetails>
            </Accordion>
            <Accordion disableGutters><AccordionSummary expandIcon={<ExpandMoreIcon />}><Typography fontWeight={700}>Advanced encoding</Typography></AccordionSummary>
              <AccordionDetails><Stack spacing={2}>
                <Setting label="Encoder preset" help="P1 favors speed. P7 favors quality and can take longer. P4 is the default.">
                  <TextField select value={options.preset} onChange={e => change("preset",e.target.value)}>
                    {["P1","P2","P3","P4","P5","P6","P7"].map(p => <MenuItem key={p} value={p}>{p}</MenuItem>)}
                  </TextField>
                </Setting>
                <Setting label="Multipass" help="Two-pass modes collect additional frame statistics. Full resolution is slower.">
                  <TextField select value={options.multipass} onChange={e => change("multipass",e.target.value)}>
                    <MenuItem value="none">One pass</MenuItem><MenuItem value="2pass-quarter">Two pass · quarter</MenuItem><MenuItem value="2pass-full">Two pass · full</MenuItem>
                  </TextField>
                </Setting>
                <Setting label="Adaptive quantization" help="Spatial AQ adjusts bit allocation within a frame. Temporal AQ adjusts it across frames. Availability depends on the GPU.">
                  <FormControlLabel control={<Switch checked={options.aq} onChange={e => change("aq",e.target.checked)} />} label="Spatial AQ" />
                  <FormControlLabel control={<Switch checked={options.temporalAq} onChange={e => change("temporalAq",e.target.checked)} />} label="Temporal AQ" />
                </Setting>
                <Setting label="Lookahead" help="Number of future frames used for adaptive decisions, from 0 to 32. Zero leaves the encoder default.">
                  {numeric("Frames","lookahead",0,32)}
                </Setting>
                <Setting label="GOP length" help="Maximum group-of-pictures length in frames. Zero leaves the encoder default.">
                  {numeric("Frames","gop",0,10000)}
                </Setting>
                <Setting label="Subtitles" help="Copy supported subtitle tracks. MP4 may reject some subtitle formats; use MKV if needed.">
                  <FormControlLabel control={<Switch checked={options.subtitles} onChange={e => change("subtitles",e.target.checked)} />} label="Copy subtitles" />
                </Setting>
                <Setting label="Chapters" help="Copy source chapters when the output container supports them.">
                  <FormControlLabel control={<Switch checked={options.chapters} onChange={e => change("chapters",e.target.checked)} />} label="Copy chapters" />
                </Setting>
              </Stack></AccordionDetails>
            </Accordion>
            <Setting label="Preview clip" help="Set the start time and duration for a short test export. Seeking may land on a nearby keyframe.">
              <Stack direction="row" spacing={1}>{numeric("Start (s)","start",0,86400)}{numeric("Length (s)","length",1,120)}</Stack>
            </Setting>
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
              <Typography variant="caption" color="text.secondary">Rust edition · Version 2.7.0</Typography></Box>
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
          {(["nvencc","ffmpeg","ffprobe"] as const).map(k => <Setting key={k} label={k === "nvencc" ? "NVEncC executable" : k}
            help={k === "nvencc" ? "Path to NVEncC64.exe. Download the official release or browse to an existing installation." :
              k === "ffmpeg" ? "Path to ffmpeg.exe, used to extract comparison frames." : "Path to ffprobe.exe, used to read video metadata."}>
            <Stack direction="row" spacing={1}>
              <TextField value={draft[k]} onChange={e => setDraft(d => ({ ...d, [k]: e.target.value }))} />
              <Button onClick={() => void browseTool(k)}>Browse</Button>
            </Stack>
          </Setting>)}
          <Stack direction="row" spacing={1}><Button variant="outlined" startIcon={<DownloadIcon />} disabled={checking || download !== null} onClick={() => void findRelease()}>Download official NVEncC</Button>
            <Button disabled={checking || download !== null} onClick={() => void check()}>Run checks</Button></Stack>
          <Button variant="outlined" startIcon={<DownloadIcon />} disabled={checking || download !== null} onClick={() => void doDownloadFfmpeg()}>Download FFmpeg and ffprobe</Button>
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
      <DialogContent><Setting label="Output file" help="Choose a new MKV or MP4 filename. Existing files are never overwritten.">
        <TextField label="MKV or MP4 path" value={editPath} onChange={e => setEditPath(e.target.value)} sx={{ mt: 1 }} /></Setting>
        <Button onClick={async () => { const p = await save({ defaultPath: editPath, filters: [{ name: "Video", extensions: ["mkv","mp4"] }] }); if (p) setEditPath(p); }}>Browse</Button></DialogContent>
      <DialogActions><Button onClick={() => setEdit(null)}>Cancel</Button><Button onClick={() => void editOutput()}>Apply</Button></DialogActions></Dialog>
    {comparison && <FrameCompare {...comparison} ffmpeg={tools.ffmpeg} ffprobe={tools.ffprobe} onClose={() => setComparison(null)} />}
    {qualityPanel && <QualityPanel source={selectedJob?.source || ""} output={selectedJob?.result?.path || ""}
      start={selectedJob?.result?.start || 0} tools={tools} options={options} busy={busy}
      onApply={o => { applyOptions(o); setQualityPanel(false); }} onClose={() => setQualityPanel(false)} />}
    {mergePanel && <MergePanel jobs={jobs} ffmpeg={tools.ffmpeg} ffprobe={tools.ffprobe} busy={busy}
      onMove={moveJob} onClose={() => setMergePanel(false)} />}
    {performance && <PerformancePanel options={options} setOptions={applyOptions} tools={tools}
      source={selectedJob?.source || ""} output={selectedJob?.output || ""} busy={busy}
      onClose={() => setPerformance(false)} onQueue={async (source, output) => {
        await add([source]);
        updateJobs(list => list.map(j => j.source.toLowerCase() === source.toLowerCase()
          ? { ...j, output, status: "Queued", result: undefined, command: undefined } : j));
      }} />}
    <Dialog open={!!notice} onClose={() => setNotice("")}><DialogContent><Alert severity="info">{notice}</Alert></DialogContent>
      <DialogActions><Button onClick={() => setNotice("")}>Close</Button></DialogActions></Dialog>
  </ThemeProvider>;
}

function Root() {
  const [setup, setSetup] = useState<boolean | null>(null);
  useEffect(() => { void invoke<boolean>("is_tool_setup").then(setSetup).catch(() => setSetup(false)); }, []);
  return setup === null ? null : setup ? <ToolSetup /> : <App />;
}
createRoot(document.getElementById("root")!).render(<Root />);
