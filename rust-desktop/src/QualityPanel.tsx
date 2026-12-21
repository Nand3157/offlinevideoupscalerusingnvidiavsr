import React, { useState } from "react";
import { Alert, Box, Button, CircularProgress, Dialog, DialogActions, DialogContent, DialogTitle,
  Divider, Slider, Stack, TextField, Typography } from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import type { Options } from "./types";

type Zone = Options["scenes"][number];
type Props = { source: string; output: string; start: number; tools: { ffmpeg: string; ffprobe: string };
  options: Options; busy: boolean; onApply: (o: Options) => void; onClose: () => void };
export default function QualityPanel({ source, output, start, tools, options, busy, onApply, onClose }: Props) {
  const [threshold, setThreshold] = useState(10);
  const [zones, setZones] = useState<Zone[]>(options.sceneSource === source ? options.scenes : []);
  const [seconds, setSeconds] = useState(20);
  const [metrics, setMetrics] = useState<{ ssim: string; psnr: string } | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const ready = !!(source && tools.ffmpeg && tools.ffprobe && !busy && !running);
  const scan = async () => {
    setRunning(true); setError("");
    try {
      const result = await invoke<{ duration: number; zones: Zone[] }>("detect_scenes", {
        ...tools, source, threshold, quality: options.cq });
      setZones(result.zones);
    } catch (e) { setError(String(e)); } finally { setRunning(false); }
  };
  const measure = async () => {
    setRunning(true); setError(""); setMetrics(null);
    try {
      setMetrics(await invoke("quality_metrics", { ...tools, source, outputFile: output, start, seconds }));
    } catch (e) { setError(String(e)); } finally { setRunning(false); }
  };
  const update = (index: number, quality: number) => setZones(list => list.map((z, i) => i === index ? { ...z, quality } : z));
  return <Dialog open fullWidth maxWidth="md" onClose={() => { if (!running) onClose(); }}>
    <DialogTitle>Video quality analysis</DialogTitle>
    <DialogContent>
      <Stack spacing={2}>
        <Typography variant="body2" color="text.secondary" sx={{ overflowWrap: "anywhere" }}>
          Selected source: {source || "Select a queued video first"}
        </Typography>
        {!tools.ffmpeg || !tools.ffprobe ? <Alert severity="warning">Configure FFmpeg and ffprobe in Tool settings to run analysis.</Alert> : null}
        {error && <Alert severity="warning">{error}</Alert>}
        <Typography variant="h6">Scene detection</Typography>
        <Typography variant="body2">Scan the selected video for cuts, then set Quality VBR independently for each scene. Zones affect this source only. Preview clips use the global quality.</Typography>
        <Typography variant="body2">Detection threshold · {threshold.toFixed(1)}</Typography>
        <Slider aria-label="Scene detection threshold" min={1} max={40} step={0.5} value={threshold}
          onChange={(_,v) => setThreshold(v as number)} />
        <Stack direction="row" spacing={1} alignItems="center">
          <Button variant="contained" disabled={!ready} onClick={() => void scan()}>Detect scenes</Button>
          <Button disabled={running || !zones.length} onClick={() => setZones([])}>Clear zones</Button>
          {running && <><CircularProgress size={20} /><Button onClick={() => void invoke("cancel_benchmark")}>Cancel analysis</Button></>}
        </Stack>
        {zones.length > 0 && <Box sx={{ maxHeight: 300, overflow: "auto" }}>
          {zones.map((z,i) => <Stack key={i} direction="row" alignItems="center" spacing={2} sx={{ py: 0.5 }}>
            <Typography variant="caption" sx={{ minWidth: 165 }}>Scene {i+1} · {z.start.toFixed(2)}–{z.end.toFixed(2)}s</Typography>
            <Slider aria-label={`Scene ${i+1} quality`} min={0} max={options.codec === "av1" ? 63 : 51} step={0.5}
              value={z.quality} onChange={(_,v) => update(i,v as number)} />
            <Typography variant="body2" sx={{ minWidth: 34 }}>{z.quality}</Typography>
          </Stack>)}
        </Box>}
        <Divider />
        <Typography variant="h6">SSIM and PSNR</Typography>
        <Typography variant="body2">Compare the completed output with a Lanczos-scaled source reference. These scores measure similarity to that reference and cannot establish whether VSR restored real detail. Timing and aspect differences can affect results.</Typography>
        <Stack direction="row" spacing={1} alignItems="center">
          <TextField label="Seconds" type="number" value={seconds} sx={{ width: 110 }} slotProps={{ htmlInput: { min: 1, max: 120 } }}
            onChange={e => setSeconds(Math.max(1,Math.min(120,Math.trunc(Number(e.target.value)) || 1)))} />
          <Button variant="outlined" disabled={!ready || !output} onClick={() => void measure()}>Measure output</Button>
        </Stack>
        {!output && <Typography variant="caption" color="text.secondary">Complete an export or preview first to measure it.</Typography>}
        {metrics && <Alert severity="info">SSIM {metrics.ssim} · PSNR {metrics.psnr} dB</Alert>}
      </Stack>
    </DialogContent>
    <DialogActions>
      <Button disabled={running} onClick={onClose}>Close</Button>
      <Button variant="contained" disabled={running || busy || !source} onClick={() => onApply({
        ...options, rateMode: zones.length ? "quality" : options.rateMode, scenes: zones, sceneSource: zones.length ? source : undefined
      })}>Apply scene settings</Button>
    </DialogActions>
  </Dialog>;
}
