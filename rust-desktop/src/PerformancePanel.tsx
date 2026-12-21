import React, { useEffect, useMemo, useState } from "react";
import {
  Alert, Box, Button, Card, CardContent, Chip, CircularProgress, Dialog, DialogActions,
  DialogContent, DialogTitle, Divider, LinearProgress, MenuItem, Stack, Tab, Tabs,
  TextField, Typography,
} from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { Options } from "./types";

type Tools = { nvencc: string; ffmpeg: string; ffprobe: string };
type Gpu = { name: string; driver: string; utilization: number | null; memoryUsed: number | null;
  memoryTotal: number | null; temperature: number | null; power: number | null; powerLimit: number | null };
type Preset = { name: string; options: Options };
type History = { id: string; source: string; target: string; options: Options; timestamp: number; status: string };
type Recommendation = { options: Options; reason: string; duration: number; audio_kbps: number };
type Bench = { quality: number; elapsed: number; fps: number | null; realtime: number; bytes: number };
type Progress = { current: number; total: number; quality: number };
type Props = { options: Options; setOptions: (o: Options) => void; tools: Tools; source: string;
  output: string; busy: boolean; onClose: () => void; onQueue: (source: string, output: string) => Promise<void> };
const basename = (p: string) => p.split(/[\\/]/).pop() || p;
const mb = (n: number) => n >= 1024 ? `${(n / 1024).toFixed(2)} GiB` : `${n.toFixed(1)} MiB`;
const retryPath = (p: string) => p.replace(/(\.[^.\\/]+)$/, "_retry$1");
const errorText = (e: unknown) => String(e);

export default function PerformancePanel({ options, setOptions, tools, source, output, busy, onClose, onQueue }: Props) {
  const [tab, setTab] = useState(0);
  const [gpus, setGpus] = useState<Gpu[]>([]);
  const [gpuError, setGpuError] = useState("");
  const [presets, setPresets] = useState<Preset[]>([]);
  const [history, setHistory] = useState<History[]>([]);
  const [presetName, setPresetName] = useState("");
  const [selectedPreset, setSelectedPreset] = useState("");
  const [recommendation, setRecommendation] = useState<Recommendation | null>(null);
  const [probe, setProbe] = useState<{ duration: number; audio: number; audioKbps: number; width: number; height: number; fps: number } | null>(null);
  const [message, setMessage] = useState("");
  const [working, setWorking] = useState(false);
  const [benchmarking, setBenchmarking] = useState(false);
  const [seconds, setSeconds] = useState(10);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [bench, setBench] = useState<Bench[]>([]);
  const [confirmClear, setConfirmClear] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  useEffect(() => {
    void invoke<Preset[]>("load_presets").then(setPresets).catch(e => setMessage(errorText(e)));
    void invoke<History[]>("load_history").then(setHistory).catch(e => setMessage(errorText(e)));
    const cleanup = listen("history-updated", () => {
      void invoke<History[]>("load_history").then(setHistory).catch(e => setMessage(errorText(e)));
    });
    const progressCleanup = listen<Progress>("benchmark-progress", e => setProgress(e.payload));
    return () => { void cleanup.then(f => f()); void progressCleanup.then(f => f()); };
  }, []);
  useEffect(() => {
    if (tab !== 0) return;
    let alive = true, pending = false;
    const poll = () => {
      if (pending) return;
      pending = true;
      void invoke<Gpu[]>("gpu_stats").then(data => { if (alive) { setGpus(data); setGpuError(""); } })
        .catch(e => { if (alive) { setGpus([]); setGpuError(errorText(e)); } }).finally(() => { pending = false; });
    };
    poll(); const timer = window.setInterval(poll, 3000);
    return () => { alive = false; window.clearInterval(timer); };
  }, [tab]);
  useEffect(() => {
    setProbe(null); setRecommendation(null);
    if (!source || !tools.ffprobe) return;
    let alive = true;
    void invoke<any>("probe_video", { exe: tools.ffprobe, source }).then(data => {
      if (!alive) return;
      const video = data.streams?.find((s: any) => s.codec_type === "video");
      const audio = (data.streams || []).filter((s: any) => s.codec_type === "audio");
      const [num, den] = (video?.avg_frame_rate || "30/1").split("/").map(Number);
      setProbe({ duration: Number(data.format?.duration || video?.duration || 0), audio: audio.length,
        audioKbps: audio.reduce((sum: number, s: any) => sum + (Number(s.bit_rate) / 1000 || 192), 0),
        width: Number(video?.width || 0), height: Number(video?.height || 0), fps: num / den > 0 ? num / den : 30 });
    }).catch(e => { if (alive) setMessage("Metadata: " + errorText(e)); });
    return () => { alive = false; };
  }, [source, tools.ffprobe]);
  const estimate = useMemo(() => {
    if (!probe?.duration) return null;
    let w = options.width, h = options.height;
    if (options.aspect === "fit" && probe.width && probe.height) {
      const scale = Math.min(w / probe.width, h / probe.height);
      w = Math.floor(probe.width * scale / 2) * 2; h = Math.floor(probe.height * scale / 2) * 2;
    }
    const fps = probe.fps;
    let video = options.rateMode === "quality"
      ? (w*h*fps*0.07/1000) * (options.codec === "av1" ? 0.8 : 1) * Math.pow(2,(23-options.cq)/6)
      : options.bitrate;
    if (options.rateMode !== "cbr" && options.maxrate > 0) video = Math.min(video,options.maxrate);
    const audio = options.audio === "aac" ? probe.audio * options.audioBitrate : probe.audioKbps;
    return { size: (video + audio) * 1000 * probe.duration / 8 * 1.02 / 1048576, w, h, video };
  }, [probe, options]);
  const runRecommend = async () => {
    if (!source || !tools.ffprobe) { setMessage("Select a video and configure ffprobe first."); return; }
    setWorking(true); setMessage("");
    try { setRecommendation(await invoke<Recommendation>("recommend_settings", { ffprobe: tools.ffprobe, source, options })); }
    catch (e) { setMessage(errorText(e)); } finally { setWorking(false); }
  };
  const savePreset = async () => {
    if (!presetName.trim()) return;
    try {
      const name = presetName.trim();
      if (presets.some(p => p.name.toLowerCase() === name.toLowerCase())) {
        setMessage("That preset already exists. Delete it before saving a replacement."); return;
      }
      setPresets(await invoke<Preset[]>("save_preset", { preset: { name, options } }));
      setSelectedPreset(name); setPresetName(""); setMessage("Preset saved locally.");
    } catch (e) { setMessage(errorText(e)); }
  };
  const deletePreset = async () => {
    if (!selectedPreset) return;
    if (!confirmDelete) { setConfirmDelete(true); return; }
    try { setPresets(await invoke<Preset[]>("delete_preset", { name: selectedPreset })); setSelectedPreset(""); }
    catch (e) { setMessage(errorText(e)); } finally { setConfirmDelete(false); }
  };
  const importPreset = async () => {
    try {
      const path = await open({ filters: [{ name:"VSR preset", extensions:["json"] }], multiple:false });
      if (typeof path === "string") { setPresets(await invoke<Preset[]>("import_preset", { path })); setMessage("Preset imported."); }
    } catch (e) { setMessage(errorText(e)); }
  };
  const exportPreset = async () => {
    const preset = presets.find(p => p.name === selectedPreset);
    if (!preset) return;
    try {
      const path = await save({ defaultPath: preset.name + ".json", filters: [{ name:"VSR preset", extensions:["json"] }] });
      if (path) { await invoke("export_preset", { preset, path }); setMessage("Preset exported."); }
    } catch (e) { setMessage(errorText(e)); }
  };
  const runBench = async () => {
    if (!source || !tools.nvencc) { setMessage("Select a source and configure NVEncC first."); return; }
    setBenchmarking(true); setBench([]); setProgress(null); setMessage("");
    try { setBench(await invoke<Bench[]>("run_benchmark", { exe: tools.nvencc, ffprobe: tools.ffprobe, source, options, seconds })); }
    catch (e) { setMessage(errorText(e)); } finally { setBenchmarking(false); setProgress(null); }
  };
  const restore = async (h: History) => {
    if (busy || benchmarking) return;
    try {
      setOptions({ ...h.options, preview:false });
      await onQueue(h.source, retryPath(h.target));
      onClose();
    } catch (e) { setMessage(errorText(e)); }
  };
  const close = () => { if (!benchmarking) onClose(); };
  return <Dialog open onClose={close} fullWidth maxWidth="md">
    <DialogTitle>Export &amp; performance</DialogTitle>
    <Tabs value={tab} onChange={(_, v) => { setTab(v); setMessage(""); }} variant="scrollable" scrollButtons="auto" sx={{ px: 2 }}>
      <Tab label="Overview" /><Tab label="Presets" /><Tab label="History" /><Tab label="Benchmark" />
    </Tabs><Divider />
    <DialogContent sx={{ minHeight: 350 }}>
      <Stack spacing={2}>
        {message && <Alert severity="info" onClose={() => setMessage("")}>{message}</Alert>}
        {tab === 0 && <>
          <Typography variant="body2" color="text.secondary">{source ? `Selected video · ${basename(source)}` : "Select a queue item for recommendations and size estimates."}</Typography>
          <Card variant="outlined"><CardContent>
            <Stack direction="row" justifyContent="space-between" alignItems="center"><Typography fontWeight={700}>GPU dashboard</Typography><Chip size="small" label="Refreshes every 3s" /></Stack>
            {gpuError && <Alert severity="warning" sx={{ mt: 1 }}>{gpuError}</Alert>}
            {!gpuError && !gpus.length && <CircularProgress size={20} />}
            {gpus.map((g,i) => <Box key={i} sx={{ mt: 2 }}>
              <Typography fontWeight={650}>{g.name}</Typography>
              <Typography variant="caption" color="text.secondary">Driver {g.driver}</Typography>
              <Stack spacing={0.7} sx={{ mt: 1 }}>
                <Typography variant="body2">GPU utilization · {g.utilization ?? "—"}%</Typography>
                {g.utilization !== null && <LinearProgress variant="determinate" value={g.utilization} />}
                <Typography variant="body2">VRAM · {g.memoryUsed ?? "—"} / {g.memoryTotal ?? "—"} MiB</Typography>
                {g.memoryUsed !== null && g.memoryTotal ? <LinearProgress color="secondary" variant="determinate" value={Math.min(100,g.memoryUsed/g.memoryTotal*100)} /> : null}
                <Typography variant="caption" color="text.secondary">Temperature {g.temperature ?? "—"} °C · Power {g.power ?? "—"} / {g.powerLimit ?? "—"} W</Typography>
              </Stack>
            </Box>)}
          </CardContent></Card>
          <Card variant="outlined"><CardContent>
            <Typography fontWeight={700}>Estimated output size</Typography>
            {estimate ? <>
              <Typography variant="h5" color="primary.main">{mb(estimate.size)}</Typography>
              <Typography variant="caption" color="text.secondary">{estimate.w} × {estimate.h} · approximately {Math.round(estimate.video/1000*10)/10} Mb/s video</Typography>
              <Typography variant="body2" sx={{ mt: 1 }}>{options.rateMode === "quality" ? "Quality-mode estimate uses source frame rate and a content heuristic. Actual size can vary substantially." : "Calculated from target bitrate, estimated audio and 2% container overhead."}</Typography>
            </> : <Typography variant="body2" color="text.secondary">Select a video and configure ffprobe to estimate size.</Typography>}
          </CardContent></Card>
          <Card variant="outlined"><CardContent>
            <Typography fontWeight={700}>Recommended settings</Typography>
            <Typography variant="body2" color="text.secondary">Suggest a starting point from the source and available GPU memory.</Typography>
            <Button variant="outlined" disabled={working || !source || !tools.ffprobe} onClick={() => void runRecommend()} sx={{ mt: 1 }}>Analyze source</Button>
            {recommendation && <Box sx={{ mt: 1 }}><Typography variant="body2">{recommendation.reason}</Typography>
              <Button variant="contained" disabled={busy} onClick={() => { setOptions(recommendation.options); setMessage("Recommended settings applied."); }}>Apply recommendation</Button></Box>}
          </CardContent></Card>
        </>}
        {tab === 1 && <>
          <Typography variant="body2" color="text.secondary">Save the current export settings as a reusable local preset.</Typography>
          <Stack direction="row" spacing={1}><TextField label="New preset name" value={presetName} onChange={e => setPresetName(e.target.value)} slotProps={{ htmlInput: { maxLength:80 } }} />
            <Button variant="contained" disabled={!presetName.trim()} onClick={() => void savePreset()}>Save</Button></Stack>
          <TextField select label="Saved presets" value={selectedPreset} onChange={e => { setSelectedPreset(e.target.value); setConfirmDelete(false); }}>
            <MenuItem value="">Select a preset</MenuItem>{presets.map(p => <MenuItem key={p.name} value={p.name}>{p.name}</MenuItem>)}
          </TextField>
          <Stack direction="row" gap={1} flexWrap="wrap">
            <Button variant="contained" disabled={!selectedPreset || busy} onClick={() => {
              const p = presets.find(x => x.name === selectedPreset); if (p) { setOptions(p.options); setMessage("Preset applied."); }
            }}>Apply</Button>
            <Button disabled={!selectedPreset} color="error" onClick={() => void deletePreset()}>{confirmDelete ? "Confirm delete" : "Delete"}</Button>
            <Button onClick={() => void importPreset()}>Import JSON</Button>
            <Button disabled={!selectedPreset} onClick={() => void exportPreset()}>Export JSON</Button>
          </Stack>
        </>}
        {tab === 2 && <>
          <Stack direction="row" justifyContent="space-between" alignItems="center"><Typography variant="body2" color="text.secondary">Last 100 local export attempts.</Typography>
            <Button color="error" disabled={!history.length} onClick={async () => {
              if (!confirmClear) { setConfirmClear(true); return; }
              try { await invoke("clear_history"); setHistory([]); } catch (e) { setMessage(errorText(e)); } finally { setConfirmClear(false); }
            }}>{confirmClear ? "Confirm clear" : "Clear history"}</Button></Stack>
          {!history.length && <Typography color="text.secondary">No exports recorded yet.</Typography>}
          {history.map(h => <Card key={h.id} variant="outlined"><CardContent>
            <Stack direction="row" alignItems="center" gap={1}>
              <Box sx={{ flex:1, minWidth:0 }}><Typography noWrap fontWeight={650} title={h.source}>{basename(h.source)}</Typography>
                <Typography variant="caption" color="text.secondary">{new Date(h.timestamp*1000).toLocaleString()} · {h.options.codec.toUpperCase()} · {h.options.width}×{h.options.height}</Typography></Box>
              <Chip size="small" label={h.status} /><Button disabled={busy || benchmarking} onClick={() => void restore(h)}>Requeue</Button>
            </Stack>
          </CardContent></Card>)}
        </>}
        {tab === 3 && <>
          <Typography variant="body2">Test RTX VSR quality levels 1–4 on the selected video using the current export settings. Temporary clips are removed after the test.</Typography>
          <Typography variant="caption" color="text.secondary">{source ? basename(source) : "Select a video in the queue first."}</Typography>
          <TextField label="Clip duration (seconds)" type="number" value={seconds}
            slotProps={{ htmlInput: { min:5, max:30 } }} onChange={e => setSeconds(Math.max(5,Math.min(30,Number(e.target.value) || 5)))} disabled={benchmarking} />
          {benchmarking ? <>
            <LinearProgress variant={progress ? "determinate" : "indeterminate"} value={progress ? (progress.current-1)/progress.total*100 : 0} />
            <Typography variant="body2">{progress ? `Testing VSR quality ${progress.quality} (${progress.current}/${progress.total})` : "Starting benchmark…"}</Typography>
            <Button color="error" onClick={() => void invoke("cancel_benchmark")}>Cancel benchmark</Button>
          </> : <Button variant="contained" disabled={busy || !source || !tools.nvencc} onClick={() => void runBench()}>Run benchmark</Button>}
          {bench.map(b => <Card variant="outlined" key={b.quality}><CardContent>
            <Typography fontWeight={700}>VSR quality {b.quality}</Typography>
            <Typography variant="body2">{b.elapsed.toFixed(2)}s elapsed · {b.fps === null ? "FPS unavailable" : `${b.fps.toFixed(1)} fps`} · {b.realtime.toFixed(2)}× real time · {mb(b.bytes/1048576)}</Typography>
            <Button disabled={busy} onClick={() => { setOptions({ ...options, algorithm:"ngx-vsr", quality:b.quality }); setMessage("VSR quality applied."); }}>Use this level</Button>
          </CardContent></Card>)}
        </>}
      </Stack>
    </DialogContent>
    <DialogActions><Button disabled={benchmarking} onClick={close}>Close</Button></DialogActions>
  </Dialog>;
}
