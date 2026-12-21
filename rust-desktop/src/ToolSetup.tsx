import React, { useEffect, useState } from "react";
import { Alert, Box, Button, Checkbox, CircularProgress, FormControlLabel, LinearProgress,
  Paper, Stack, ThemeProvider, CssBaseline, createTheme, Typography } from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Tools = { nvencc: string; ffmpeg: string; ffprobe: string };
const theme = createTheme({ palette: { mode: "dark", primary: { main: "#87ddce" } } });
export default function ToolSetup() {
  const [tools, setTools] = useState<Tools>({ nvencc: "", ffmpeg: "", ffprobe: "" });
  const [nv, setNv] = useState(false);
  const [ff, setFf] = useState(false);
  const [stage, setStage] = useState("");
  const [progress, setProgress] = useState(-1);
  const [error, setError] = useState("");
  const [done, setDone] = useState(false);
  useEffect(() => {
    void invoke<Tools>("load_tools").then(t => {
      setTools(t); setNv(!t.nvencc); setFf(!t.ffmpeg || !t.ffprobe);
    }).catch(e => setError(String(e)));
    const listener = listen<number>("download-progress", e => setProgress(e.payload));
    return () => { void listener.then(unlisten => unlisten()); };
  }, []);
  const install = async () => {
    setError(""); setDone(false);
    let current = { ...tools };
    try {
      if (nv) {
        setStage("Downloading NVEncC"); setProgress(-1);
        current.nvencc = await invoke<string>("download_nvencc");
        await invoke("save_tools", { tools: current }); setTools({ ...current }); setNv(false);
      }
      if (ff) {
        setStage("Downloading FFmpeg and ffprobe"); setProgress(-1);
        const [ffmpeg, ffprobe] = await invoke<[string,string]>("download_ffmpeg");
        current = { ...current, ffmpeg, ffprobe };
        await invoke("save_tools", { tools: current }); setTools({ ...current }); setFf(false);
      }
      setDone(true);
    } catch (e) { setError(String(e)); } finally { setStage(""); }
  };
  return <ThemeProvider theme={theme}><CssBaseline />
    <Box sx={{ minHeight: "100vh", display: "grid", placeItems: "center", p: 3 }}>
      <Paper variant="outlined" sx={{ width: "100%", maxWidth: 680, p: 4 }}>
        <Stack spacing={2}>
          <Typography variant="overline" color="primary">VSR Studio setup</Typography>
          <Typography variant="h4" fontWeight={700}>Download local tools</Typography>
          <Typography color="text.secondary">Choose the tools to download now. Existing configured tools are kept unless you select them again. Downloads require internet access.</Typography>
          <FormControlLabel control={<Checkbox checked={nv} disabled={!!stage} onChange={e => setNv(e.target.checked)} />}
            label="NVEncC · NVIDIA video encoder" />
          <Typography variant="caption" sx={{ overflowWrap: "anywhere" }} color="text.secondary">{tools.nvencc || "Not configured"}</Typography>
          <FormControlLabel control={<Checkbox checked={ff} disabled={!!stage} onChange={e => setFf(e.target.checked)} />}
            label="FFmpeg and ffprobe · analysis and comparison" />
          <Typography variant="caption" sx={{ overflowWrap: "anywhere" }} color="text.secondary">{tools.ffmpeg && tools.ffprobe ? tools.ffmpeg : "Not configured"}</Typography>
          <Typography variant="caption" color="text.secondary">NVEncC comes from rigaya’s GitHub releases. FFmpeg Windows Essentials comes from gyan.dev. Tools are installed under Local AppData for the current user.</Typography>
          {stage && <><Typography>{stage}</Typography><LinearProgress variant={progress < 0 ? "indeterminate" : "determinate"} value={Math.max(0,progress)} /></>}
          {error && <Alert severity="warning">{error}</Alert>}
          {done && <Alert severity="success">Selected tools are configured.</Alert>}
          <Stack direction="row" spacing={1} justifyContent="flex-end">
            {stage ? <Button onClick={() => void invoke("cancel_download")}>Cancel download</Button> : <>
              <Button onClick={() => void invoke("finish_tool_setup")}>{done ? "Finish" : "Skip / close"}</Button>
              <Button variant="contained" disabled={!nv && !ff} onClick={() => void install()}>Download selected</Button>
            </>}
          </Stack>
        </Stack>
      </Paper>
    </Box>
  </ThemeProvider>;
}
